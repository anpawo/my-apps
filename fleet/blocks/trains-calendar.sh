#!/bin/bash
# Daily (LaunchAgent fleet.trains): every upcoming "Train to …" event Gmail made from an SNCF mail
# becomes a red "🚆 Train to …" event of his own, and Gmail's is deleted. Google refuses a new title
# on a Gmail-made event (400), so a copy is the only way to get the icon. The booking text Gmail
# keeps inside its event (confirmation number, departure) is read off the event's page with the
# Firefox Google session and goes into the copy's description, since deleting Gmail's event loses it.
# Two Gmail events for one trip (booking and e-ticket mails) end as one copy holding both texts.
set -u
umask 077
PATH=/opt/homebrew/bin:/usr/bin:/bin
curl -sf -m 5 https://captive.apple.com/hotspot-detect.html 2>/dev/null | grep -q Success || exit 75

TMP=$(mktemp -d /tmp/train-cal.XXXXXX) || exit 1
trap 'rm -rf "$TMP"' EXIT
NOTE='Copied from the event Gmail made, which Google does not let anyone rename.'

gog calendar events primary --readonly --query 'Train to' --max 250 --all-pages -j \
  --from "$(date -u +%Y-%m-%dT%H:%M:%SZ)" --to "$(date -u -v+365d +%Y-%m-%dT%H:%M:%SZ)" > "$TMP/events.json" || exit 1
jq -c '.events[] | select(.eventType == "fromGmail" and (.summary | startswith("Train to")))' "$TMP/events.json" > "$TMP/gmail.jsonl"
[ -s "$TMP/gmail.jsonl" ] || exit 0

P="$HOME/Library/Application Support/Firefox/Profiles/77xcox0v.default-release"
for e in '' -wal -shm; do [ -f "$P/cookies.sqlite$e" ] && cp "$P/cookies.sqlite$e" "$TMP/"; done
sqlite3 -readonly -separator $'\t' "$TMP/cookies.sqlite" "select host, case when substr(host,1,1)='.' then 'TRUE' else 'FALSE' end, path, case isSecure when 1 then 'TRUE' else 'FALSE' end, expiry, name, value from moz_cookies where (host = '.google.com' or host like '%calendar.google.com') and originAttributes = ''" > "$TMP/jar" 2>/dev/null

# the booking text of one Gmail event: the string on its page whose departure is at its start time
details() {
  local eid hm
  eid=$(jq -r '.htmlLink | capture("eid=(?<e>[^&]+)").e' <<< "$1")
  hm=$(jq -r '.start.dateTime[11:16]' <<< "$1")
  curl -sL -m 40 -b "$TMP/jar" -A 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10.15; rv:157.0) Gecko/20100101 Firefox/157.0' \
    "https://calendar.google.com/calendar/u/0/r/eventedit/$eid" -o "$TMP/page.html" 2>/dev/null || return
  HM="$hm" perl -0ne '
    my %seen; my @m = grep { !$seen{$_}++ } /"(SNCF [^"]*?Departure: [^"]*?, \Q$ENV{HM}\E \(local time\)[^"]*)"/g;
    exit unless @m == 1;
    my $t = $m[0] =~ s/\\n/\n/gr;
    $t =~ s/, platform ,/,/g; $t =~ s/ \(local time\)//g;
    $t =~ s/^Arrival: .*, 00:00$//mg; $t =~ s/[ \t]+$//mg; $t =~ s/\n{2,}/\n/g; $t =~ s/^\s+|\s+$//g;
    print $t' "$TMP/page.html"
}

jq -r '.start.dateTime' "$TMP/gmail.jsonl" | sort -u | while read -r start; do
  grep -F "\"dateTime\":\"$start\"" "$TMP/gmail.jsonl" > "$TMP/trip.jsonl"
  first=$(head -1 "$TMP/trip.jsonl")
  text=""
  while read -r ev; do
    d=$(details "$ev")
    link=$(jq -r '.description // "" | capture("(?<u>https://mail\\.google\\.com/\\S+)").u // empty' <<< "$ev")
    [ -z "$link" ] || d="${d:+$d
}Booking mail: $link"
    [ -n "$d" ] || continue
    case "$text" in *"$d"*) ;; *) text="${text:+$text

}$d" ;; esac
  done < "$TMP/trip.jsonl"

  copy=$(jq -r --arg s "$start" '.events[] | select(.eventType != "fromGmail" and .start.dateTime == $s and (.summary | startswith("🚆"))) | .id' "$TMP/events.json" | head -1)
  if [ -n "$copy" ]; then
    old=$(jq -r --arg id "$copy" '.events[] | select(.id == $id) | .description // ""' "$TMP/events.json")
    old=${old%"$NOTE"}
    gog calendar update primary "$copy" --description "$old$text

$NOTE" --send-updates none --no-input -j > "$TMP/out.json" 2>&1 || { echo "$(date '+%F %T') $start update failed: $(head -c 120 "$TMP/out.json")"; continue; }
  else
    gog calendar create primary --summary "🚆 $(jq -r '.summary' <<< "$first")" \
      --from "$start" --to "$(jq -rs 'map(.end.dateTime) | max' "$TMP/trip.jsonl")" --timezone Europe/Paris \
      --location "$(jq -r '.location // ""' <<< "$first")" --description "$text

$NOTE" --event-color 11 \
      --transparency "$(jq -r '.transparency // "opaque"' <<< "$first")" --visibility private \
      --send-updates none --no-input -j > "$TMP/out.json" 2>&1
    copy=$(jq -r '.event.id // empty' "$TMP/out.json" 2>/dev/null)
    [ -n "$copy" ] || { echo "$(date '+%F %T') $start create failed: $(head -c 120 "$TMP/out.json")"; continue; }
  fi
  jq -r '.id' "$TMP/trip.jsonl" | while read -r id; do
    gog calendar delete primary "$id" --send-updates none --force --no-input > /dev/null 2>&1 || echo "$(date '+%F %T') $start delete of a Gmail event failed"
  done
  echo "$(date '+%F %T') $start $(jq -r '.summary' <<< "$first"): $(wc -l < "$TMP/trip.jsonl" | tr -d ' ') Gmail event(s) -> $copy"
done
