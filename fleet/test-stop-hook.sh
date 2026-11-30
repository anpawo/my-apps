#!/usr/bin/env bash
# Drives the installed session-state hook against a throwaway HOME and checks the one decision
# in it that is not obvious from reading it: when a press of STOP AGENTS reaches a session and
# when it does not. Run after `fleet --install-hooks`.
set -uo pipefail

HOOK="${1:-$HOME/.claude/fleet/session-state.sh}"
[ -x "$HOOK" ] || { echo "no hook at $HOOK — run: fleet --install-hooks"; exit 1; }

FAKE=$(mktemp -d)
trap 'rm -rf "$FAKE"' EXIT
mkdir -p "$FAKE/.claude/fleet/state"
SID=11111111-2222-3333-4444-555555555555
fail=0

# $1 struggling, $2 how many seconds ago the button was pressed ('' for never).
machine() {
    now=$(date +%s)
    [ -n "$2" ] && stop=",\"stop\":$((now - $2))" || stop=""
    printf '{"struggling":%s,"reason":"every core is busy","hogs":"","at":%s%s}' \
        "$1" "$now" "$stop" > "$FAKE/.claude/fleet/machine.json"
}

run() {
    printf '{"session_id":"%s","hook_event_name":"%s","transcript_path":"/tmp/t.jsonl","message":"%s"}' \
        "$SID" "$1" "${3:-}" | HOME="$FAKE" sh "$HOOK" "$2"
}

# $1 name, $2 the state the hook should have left on disk. Reads the file the panel reads, not
# the hook's stdout: the colour of a session comes from there and nowhere else.
wrote() {
    got=$(sed -n 's/.*"state":"\([^"]*\)".*/\1/p' "$FAKE/.claude/fleet/state/$SID.json")
    if [ "$got" = "$2" ]; then printf '  ok    %s\n' "$1"
    else printf '  FAIL  %s — wanted state %s, got %s\n' "$1" "$2" "$got"; fail=1; fi
}

check() {
    case "$3" in *'"continue":false'*) got=stop ;; *) got=quiet ;; esac
    if [ "$got" = "$2" ]; then printf '  ok    %s\n' "$1"
    else printf '  FAIL  %s — wanted %s, got %s: %s\n' "$1" "$2" "$got" "$3"; fail=1; fi
}

# The regression this file exists for. The press used to be read only while the verdict still
# said the machine was struggling, so a stop pressed during a spike was thrown away the second
# the spike passed — and the button had halted nothing.
machine false 5
check "a recovered machine still honours the press" stop "$(run PreToolUse running)"

rm -f "$FAKE/.claude/fleet/state/$SID.stopped"
machine true 5
check "PreToolUse, so the turn ends before the tool runs" stop  "$(run PreToolUse running)"
check "the same press, already honoured"                  quiet "$(run PreToolUse running)"

rm -f "$FAKE/.claude/fleet/state/$SID.stopped"
check "Notification is not a stopping point"              quiet "$(run Notification awaiting)"

# The other decision worth replaying: Claude Code fires the same event for "I need your
# permission" and for "you have been idle a while", and they mean opposite things. Only the
# text tells them apart, so the panel's blue and its green both hang off this match.
run Notification awaiting "Claude needs your permission to use Bash" >/dev/null
wrote "a permission prompt leaves the session waiting"    awaiting
run Notification awaiting "Claude is waiting for your input" >/dev/null
wrote "an idle nudge leaves the session ready"            ready

# A sub-agent's tool call carries its parent's session id. An async agent or a workflow still
# working must not turn its idle parent back to running.
printf '{"session_id":"%s","agent_id":"a62a2fb6","hook_event_name":"PreToolUse","transcript_path":"/tmp/t.jsonl"}' \
    "$SID" | HOME="$FAKE" sh "$HOOK" running >/dev/null
wrote "a sub-agent's tool call leaves its parent ready"   ready

machine true 400
check "a press older than its window"                     quiet "$(run PreToolUse running)"

machine true ''
check "no press at all"                                   quiet "$(run UserPromptSubmit running)"

# The strain nudge goes only to the session a heavy process works under: the others cannot free
# it, and were told every five minutes of every turn while the machine struggled (30-11).
printf '{"struggling":true,"reason":"every core is busy","hogs":"rustc","dirs":"/w/proj/sub:/tmp/x","at":%s}' \
    "$(date +%s)" > "$FAKE/.claude/fleet/machine.json"
nudged() {
    rm -f "$FAKE/.claude/fleet/state/$SID.nudge"
    printf '{"session_id":"%s","hook_event_name":"PostToolUse","transcript_path":"/tmp/t.jsonl","cwd":"%s"}' \
        "$SID" "$1" | HOME="$FAKE" sh "$HOOK" running
}
nudge() {
    case "$(nudged "$3")" in *'under strain'*) got=nudged ;; *) got=quiet ;; esac
    if [ "$got" = "$2" ]; then printf '  ok    %s\n' "$1"
    else printf '  FAIL  %s — wanted %s, got %s\n' "$1" "$2" "$got"; fail=1; fi
}
nudge "the session a hog works under is nudged"   nudged /w/proj
nudge "a folder that only shares a prefix is not" quiet  /w/pro
nudge "a session with no hog is not"              quiet  /w/other

S="$FAKE/.claude/fleet/state"
rm -f "$FAKE/.claude/fleet/machine.json"
ok() { if eval "$2"; then printf '  ok    %s\n' "$1"; else printf '  FAIL  %s\n' "$1"; fail=1; fi; }

# A relaunch starts a session again in the folder it was launched from. The folder its shell
# stood in is kept at each Stop and said at the start that follows; the end in between drops
# it only when no relaunch is on its way.
at() {
    printf '{"session_id":"%s","hook_event_name":"%s","transcript_path":"/tmp/t.jsonl","cwd":"%s"}' \
        "$SID" "$1" "$3" | HOME="$FAKE" sh "$HOOK" "$2"
}
said() { case "$(at SessionStart start "$1")" in *"$FAKE/proj"*) return 0 ;; esac; return 1; }
mkdir -p "$FAKE/proj" "$FAKE/.claude/fleet/restart"
rm -f "$S/$SID.shell"
at Stop ready "$FAKE/proj" >/dev/null
ok "a Stop keeps the folder the shell stood in"       '[ "$(cat "$S/$SID.cwd")" = "$FAKE/proj" ]'
ok "started again elsewhere: the session is told"     'said "$FAKE"'
ok "started again in that folder: nothing said"       '[ -z "$(at SessionStart start "$FAKE/proj")" ]'
echo "4242 777 /bin/claude" > "$S/$SID.shell"; echo "$SID" > "$FAKE/.claude/fleet/restart/777"
echo "half a sentence" > "$S/$SID.draft"
at SessionEnd end "$FAKE" >/dev/null
ok "the end a relaunch causes keeps the folder"       '[ -f "$S/$SID.cwd" ]'
ok "and the text left unsent in the prompt"           '[ "$(cat "$S/$SID.draft")" = "half a sentence" ]'
echo "4242 777 /bin/claude" > "$S/$SID.shell"; rm -f "$FAKE/.claude/fleet/restart/777"
at SessionEnd end "$FAKE" >/dev/null
ok "any other end drops it"                           '[ ! -f "$S/$SID.cwd" ]'
ok "and the text with it"                             '[ ! -f "$S/$SID.draft" ]'

# Two windows resumed on one conversation share its files: the one closing leaves them to the
# other. The hook's own claude (here this script) has an entry for the conversation too.
mkdir -p "$FAKE/.claude/sessions"
entry() { printf '{"pid":%s,"sessionId":"%s","status":"idle"}' "$1" "$SID" > "$FAKE/.claude/sessions/$1.json"; }
sleep 60 & twin=$!
entry $$; entry "$twin"
run Notification awaiting >/dev/null; echo "a context line" > "$S/$SID.context"
at SessionEnd end "$FAKE" >/dev/null
ok "a twin still open keeps the record"                '[ -f "$S/$SID.json" ]'
ok "and the context line"                              '[ -f "$S/$SID.context" ]'
kill "$twin"; wait "$twin" 2>/dev/null
at SessionEnd end "$FAKE" >/dev/null
ok "the last window to close clears them"              '[ ! -f "$S/$SID.json" ] && [ ! -f "$S/$SID.context" ]'

[ $fail = 0 ] && echo "all good" || echo "FAILED"
exit $fail
