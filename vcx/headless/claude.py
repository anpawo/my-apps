import json
import subprocess

from . import tools
from .base import Headless

LEGACY_USAGE = '.local/state/claude-usage.json'
RESTORE_SECONDS = 60
KEYCHAIN_TIMEOUT_SECONDS = 5
TOKEN_SERVICE = 'VCX account token'
VALUE_OPTIONS = ['model', 'system_prompt', 'append_system_prompt', 'json_schema', 'tools', 'allowedTools', 'disallowedTools',
                 'setting_sources', 'settings', 'permission_mode', 'effort', 'session_id']
SWITCHES = ['strict_mcp_config', 'disable_slash_commands', 'no_session_persistence', 'dangerously_skip_permissions', 'restricted', 'fork_session']


class Claude(Headless):
    name = 'claude'
    label = 'Claude'
    account = 'claude-default'
    automatic = True
    shortcut = None
    subscription = True
    native_sessions = True
    thread_prefix = 'claude:'
    kept_until_limit = True
    web_tools = True
    environment_prefixes = ('CLAUDE',)
    metered_variables = ('ANTHROPIC_API_KEY', 'ANTHROPIC_AUTH_TOKEN')
    settings = {}
    ensure_flag = None

    def add_options(self, parser):
        pass

    def check_options(self, parser, args):
        pass

    def keeps_restricted_tools(self, args):
        return True

    def account_environment(self, account):
        env = {'CLAUDE_CONFIG_DIR': account['home']} if account.get('home') else {}
        token = account_token(account)
        if token:
            env['CLAUDE_CODE_OAUTH_TOKEN'] = token
        return env

    def signed_in(self, env):
        code, out, _ = tools.command(['claude', 'auth', 'status', '--json'], env=env, timeout=tools.AUTH_TIMEOUT_SECONDS)
        status = json.loads(out)
        return code == 0 and isinstance(status, dict) and status.get('loggedIn') is True and status.get('authMethod') in ('claude.ai', 'oauth_token')

    def limited_elsewhere(self, account, windows, now):
        if account['id'] != self.account or 'secondary' in windows:
            return False
        legacy = tools.read_json(tools.HOME / LEGACY_USAGE)
        return bool(legacy.get('weeklyLimitReached')) and (legacy.get('weeklyLimitResetAt') or 0) > now

    def ensure(self, prefs):
        pass

    def own_session(self, record_id):
        return None

    def run(self, runner, account, content, resume):
        if resume and not account.get('home'):
            # A closed session's transcript is deleted once chats.sqlite holds it exact: written back before the resume.
            subprocess.run(['/usr/bin/python3', '-I', str(tools.HOME / 'self/my-setup/macos/dream/chats.py'), 'restore', resume],
                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=RESTORE_SECONDS)
        body = json.dumps({'type': 'user', 'message': {'role': 'user', 'content': content}}).encode() + b'\n'
        events = []
        receive = receiver(runner, events)
        code, out, err = tools.command(arguments(runner, resume), body, runner.environment(account), on_line=receive)
        if not events:
            for line in out.splitlines():
                receive(line)
        return outcome(runner, code, err, events)


def account_token(account):
    # An account added with a token keeps it in his keychain under its id (vcx-agents token.rs).
    if not account.get('tokenEnding'):
        return None
    try:
        found = subprocess.run(['/usr/bin/security', 'find-generic-password', '-s', TOKEN_SERVICE, '-a', account['id'], '-w'],
                               capture_output=True, text=True, timeout=KEYCHAIN_TIMEOUT_SECONDS)
    except (OSError, subprocess.TimeoutExpired):
        return None
    return found.stdout.strip() if found.returncode == 0 else None


def arguments(runner, resume):
    args = runner.args
    command = ['claude', '-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose']
    for flag in VALUE_OPTIONS:
        value = getattr(args, flag)
        if value is not None and value != '' or flag in ('tools', 'setting_sources') and value == '':
            command += ['--' + flag.replace('_', '-'), value]
    for flag in SWITCHES:
        if getattr(args, flag):
            command.append('--' + flag.replace('_', '-'))
    # Uncapped unless asked, as claude -p: a 30-turn default cut the watch audit and checker follow-ups.
    if args.max_turns:
        command += ['--max-turns', str(args.max_turns)]
    if not args.permission_mode and not args.dangerously_skip_permissions:
        # Claude Code 2.1.318 refuses bypassPermissions under --restricted; default denies WebFetch in -p, auto allows it.
        bypass = 'auto' if args.restricted else 'bypassPermissions'
        command += ['--permission-mode', bypass if runner.prefs['mode'] == 'bypass' else 'default']
    for path in args.add_dir:
        command += ['--add-dir', path]
    for config in args.mcp_config:
        command += ['--mcp-config', config]
    return command + (['--resume', resume] if resume else [])


def receiver(runner, events):
    def receive(line):
        value = tools.provider_event(line)
        if value is None:
            return
        events.append(value)
        if value.get('session_id'):
            runner.backend = value['session_id']
        content = value.get('message', {}).get('content', [])
        if value.get('event', {}).get('content_block', {}).get('type') == 'tool_use' or isinstance(content, list) and any(item.get('type') in ('tool_use', 'tool_result') for item in content):
            runner.activity = tools.tool_activity({'_events': events})
        if value.get('type') != 'result':
            runner.stream_event(value)
    return receive


def outcome(runner, code, err, events):
    result = next((v for v in reversed(events) if v.get('type') == 'result'), None)
    limit = next((info for event in reversed(events) if event.get('type') == 'rate_limit_event'
                  and isinstance(info := event.get('rate_limit_info'), dict) and info.get('status') == 'rejected'), None)
    if result is None:
        result = {'is_error': True, 'result': err.decode(errors='replace') or 'Claude exited without a result (' + str(code) + ').'}
    result['_events'] = events
    result['_streamed'] = runner.args.output_format == 'stream-json'
    result['is_error'] = code != 0 or result.get('is_error', False)
    if result['is_error'] and limit is not None:
        result['_limit'] = limit
    return result


PROVIDER = Claude()
