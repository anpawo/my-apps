#!/usr/bin/env python3
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import signal
import subprocess
import sys
import time
import uuid

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parent))
from headless import FIRST, PROVIDERS, named, tools
from headless.tools import ProviderBusy, ProviderUnavailable, content_text, provider_event, read_json, tool_activity, tool_denied, write_json

LIMIT_PAUSE_SECONDS = 300
# The exit status of a provider's `ensure_flag` when it is busy, which VCX's worker hands to the next provider.
ENSURE_BUSY = 3
QUOTA = re.compile(r'usage.?limit|rate.?limit|weekly limit|hit your limit|out of credits|credit balance.*(?:low|exhaust)|insufficient.?quota', re.I)
AUTH = re.compile(r'not logged in|authentication (?:failed|required)|unauthorized|invalid (?:api key|authentication)|refresh token.*(?:expired|invalid)|please (?:run.*login|log in|login)', re.I)


def notify_history(path, record_id=None):
    home = Path.home()
    state = home / '.local/state'
    script = home / 'self/my-setup/macos/dream/dream.py'
    if not path.is_relative_to(state / 'vcx-rust/worker') or not script.is_file():
        return
    args = [str(path)] + ([record_id] if record_id else [])
    environment = dict(os.environ)
    environment.pop('CLAUDE_PID', None)
    try:
        logs = state / 'dream'
        logs.mkdir(parents=True, exist_ok=True, mode=0o700)
        with (logs / 'dream.log').open('a') as log:
            subprocess.Popen(['/usr/bin/python3', '-u', '-I', str(script), 'sync-vcx', *args],
                             stdin=subprocess.DEVNULL, stdout=log, stderr=log, env=environment, start_new_session=True)
    except OSError:
        pass  # The scheduled history import retries after a missed notification.


def preferences():
    accounts = [dict(id=provider.account, provider=provider.name) for provider in PROVIDERS if provider.automatic]
    settings = dict(defaultProvider='auto', mode='bypass', limits={}, accounts=accounts)
    for provider in PROVIDERS:
        settings.update(provider.settings)
    return settings | read_json(tools.CONFIG / 'settings.json')


def mark_limit(account, reset=None):
    tools.CONFIG.mkdir(parents=True, exist_ok=True, mode=0o700)
    with (tools.CONFIG / 'settings.lock').open('a') as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        value = read_json(tools.CONFIG / 'settings.json')
        now = time.time()
        limits = value.setdefault('limits', {})
        until = reset if isinstance(reset, (int, float)) and reset > now else now + LIMIT_PAUSE_SECONDS
        limits[account['id']] = max(limits.get(account['id'], 0), until)
        write_json(tools.CONFIG / 'settings.json', value)


def environment(account):
    prefixes = ('FLEET_', *(prefix for provider in PROVIDERS for prefix in provider.environment_prefixes))
    metered = {'VCX_SESSION_FORMAT', *(name for provider in PROVIDERS for name in provider.metered_variables)}
    env = {k: v for k, v in os.environ.items() if not k.startswith(prefixes) and k not in metered}
    env['PATH'] = str(tools.HOME / '.local/bin') + ':/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin'
    return env | named(account['provider']).account_environment(account)


def stop(signum, _):
    raise SystemExit(128 + signum)


def options(argv):
    parser = argparse.ArgumentParser(prog='vcx -p')
    parser.add_argument('-p', '--print', '--headless', action='store_true')
    parser.add_argument('--provider', choices=['auto', *(provider.name for provider in PROVIDERS)])
    for provider in PROVIDERS:
        if provider.shortcut:
            parser.add_argument(provider.shortcut, dest='preferred', action='store_const', const=provider.name)
    parser.add_argument('--cwd', '-C', default=os.getcwd())
    parser.add_argument('--resume', '-r')
    parser.add_argument('--fork-session', action='store_true')
    parser.add_argument('--session-id')
    parser.add_argument('--session-id-format', choices=['native', 'uuid'], default=os.environ.get('VCX_SESSION_FORMAT', 'native'))
    parser.add_argument('--model')
    parser.add_argument('--output-format', choices=['text', 'json', 'stream-json'], default='text')
    parser.add_argument('--input-format', choices=['text', 'stream-json'], default='text')
    parser.add_argument('--system-prompt', default='')
    parser.add_argument('--append-system-prompt', default='')
    parser.add_argument('--append-system-prompt-file')
    parser.add_argument('--json-schema')
    parser.add_argument('--tools')
    parser.add_argument('--allowedTools', '--allowed-tools')
    parser.add_argument('--disallowedTools', '--disallowed-tools')
    parser.add_argument('--setting-sources')
    parser.add_argument('--settings')
    parser.add_argument('--mcp-config', action='append', default=[])
    # An MCP configuration that replaces a provider's native tools, set by the option of a provider that takes one.
    parser.set_defaults(preferred=None, replacement_mcp_config=None)
    for provider in PROVIDERS:
        provider.add_options(parser)
    parser.add_argument('--permission-mode')
    parser.add_argument('--effort')
    parser.add_argument('--max-turns', type=int)
    parser.add_argument('--add-dir', action='append', default=[])
    for name in ['strict-mcp-config', 'disable-slash-commands', 'no-session-persistence',
                 'dangerously-skip-permissions', 'restricted', 'verbose', 'include-partial-messages', 'subscription-only']:
        parser.add_argument('--' + name, action='store_true')
    parser.add_argument('prompt', nargs='*')
    args = parser.parse_args(argv)
    if not Path(args.cwd).is_dir():
        parser.error('Working folder does not exist.')
    if args.max_turns is not None and args.max_turns < 1:
        parser.error('--max-turns must be positive.')
    for provider in PROVIDERS:
        provider.check_options(parser, args)
    if args.json_schema:
        json.loads(args.json_schema)
    if args.append_system_prompt_file:
        args.append_system_prompt += '\n' + (Path(args.cwd) / args.append_system_prompt_file).read_text()
    return args


def candidates(prefs, args, current=None):
    preferred = args.provider or args.preferred or prefs['defaultProvider']
    order = [provider.name for provider in PROVIDERS if provider.automatic]
    if preferred != 'auto':
        order = [preferred] + [p for p in order if p != preferred]
    accounts = prefs['accounts'] + [dict(id=provider.account, provider=provider.name) for provider in PROVIDERS if not provider.automatic]
    result = [a for provider in order if named(provider) for a in accounts if a['provider'] == provider and a.get('enabled', True)]
    if args.subscription_only:
        result = [a for a in result if named(a['provider']).subscription]
    order = {key: index for index, key in enumerate(prefs.get('fallbackOrder', []))}
    result.sort(key=lambda a: (preferred != 'auto' and a['provider'] != preferred, order.get(a['id'], len(order))))
    if current and preferred == 'auto':
        result.sort(key=lambda a: a['id'] != current)
    usage = read_json(tools.STATE / 'usage.json')
    now = time.time()
    return [a for a in result if prefs['limits'].get(a['id'], 0) <= now and not quota_exhausted(a, usage, now)]


def quota_exhausted(account, usage, now):
    windows = usage.get(account['id'], {}).get('rate', {})
    if any((w.get('usedPercent') or 0) >= 100 and (w.get('resetsAt') or 0) > now
           for w in windows.values() if isinstance(w, dict)):
        return True
    return named(account['provider']).limited_elsewhere(account, windows, now)


def require_subscription(account):
    try:
        if named(account['provider']).signed_in(environment(account)):
            return
    except (OSError, ValueError, subprocess.TimeoutExpired):
        pass
    raise ProviderUnavailable('configured subscription sign-in unavailable')


class Runner:
    def __init__(self, args):
        self.args = args
        self.prefs = preferences()
        self.record_id = str(uuid.uuid4()).upper()
        self.record = {'cwd': str(Path(args.cwd).resolve()), 'rows': []}
        if args.resume and not args.resume.startswith('native:'):
            try:
                record_id = str(uuid.UUID(args.resume)).upper()
                key = hashlib.sha256(self.record['cwd'].encode()).hexdigest()[:24]
                if (tools.STATE / 'native' / key / (record_id + '.json')).is_file():
                    args.resume = 'native:' + record_id
            except ValueError:
                pass
        self.backend = args.resume
        self.account = None
        self.lock = None
        self.activity = []
        self.cancelled = None
        if args.resume and args.resume.startswith('native:'):
            record_id = str(uuid.UUID(args.resume[7:])).upper()
            self.record_id = record_id
            self.record = read_json(self.snapshot())
            if not self.record.get('threadId') or self.record.get('cwd') != str(Path(args.cwd).resolve()):
                raise ValueError('The saved VCX conversation was not found in this working folder.')
            self.backend = self.record['threadId']
            self.account = self.record['accountId']
            if args.fork_session:
                self.record_id = str(uuid.uuid4()).upper()
        prefix = next((p.thread_prefix for p in PROVIDERS if p.thread_prefix and (self.backend or '').startswith(p.thread_prefix)), '')
        if prefix:
            self.backend = self.backend[len(prefix):]
        if not args.no_session_persistence:
            path = tools.STATE / 'locks' / (self.record_id + '.lock')
            path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
            self.lock = path.open('a')
            fcntl.flock(self.lock, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def environment(self, account):
        return environment(account)

    def close(self):
        if self.lock:
            self.lock.close()
            self.lock = None

    def stream_event(self, value):
        if self.args.output_format == 'stream-json':
            print(json.dumps(value), flush=True)

    def snapshot(self):
        key = hashlib.sha256(self.record['cwd'].encode()).hexdigest()[:24]
        return tools.STATE / 'native' / key / (self.record_id + '.json')

    def context(self):
        lines = []
        for row in self.record['rows'][-60:]:
            for item in row['items']:
                text = content_text(item.get('content', [])) if row['kind'] == 'user' else item.get('text', item.get('aggregatedOutput', ''))
                lines.append(row['kind'] + ': ' + text)
        return '\n'.join(lines)[-48000:]

    def turn(self, content):
        args = self.args
        failures = []
        asked = [named(name) for name in (args.provider, args.preferred) if named(name)]
        owner = next((provider for provider in asked if provider.native_sessions), FIRST)
        for account in candidates(self.prefs, args, self.account):
            provider = named(account['provider'])
            name = provider.name
            # Restricted file tools have no equivalent in the other command-line engines.
            if (args.restricted and args.tools and set(args.tools.split(',')) - {'WebSearch', 'WebFetch'}
                    and not provider.keeps_restricted_tools(args)):
                failures.append(name + ': this task needs ' + FIRST.label + ' restricted file tools')
                continue
            if not provider.web_tools and args.tools and set(args.tools.split(',')) & {'WebSearch', 'WebFetch'}:
                failures.append(name + ': this task requires web verification')
                continue
            prior = self.context()
            same = not args.no_session_persistence and (self.account == account['id'] or self.account is None and provider is owner)
            resume = self.backend if same else None
            task = list(content)
            self.activity = []
            failed = False
            if not same and (prior or self.backend):
                context = prior or ('The previous agent session is ' + self.backend + '. Read its transcript if needed.')
                task.insert(0, {'type': 'text', 'text': 'Continue the work below. Check existing work first and do not repeat completed actions.\n' + context})
            try:
                if args.subscription_only:
                    require_subscription(account)
                result = provider.run(self, account, task, resume)
            except ProviderUnavailable as error:
                failures.append(name + ': ' + str(error))
                continue
            except FileNotFoundError:
                failures.append(name + ': command not installed')
                if provider.kept_until_limit:
                    break
                continue
            except subprocess.TimeoutExpired:
                failed = True
                result = {'is_error': True, 'result': name + ' timed out; the task was not replayed.', '_rows': self.activity}
            except SystemExit as error:
                self.cancelled = error.code
                failed = True
                result = {'is_error': True, 'result': name + ' was cancelled; the task was not replayed.', '_rows': self.activity}
            except (ValueError, RuntimeError, OSError) as error:
                failed = True
                result = {'is_error': True, 'result': name + ': ' + str(error), '_rows': self.activity}
            if failed and provider.own_session(self.record_id):
                result['session_id'] = provider.own_session(self.record_id)
            activity = tool_activity(result)
            if not failed and result.get('is_error') and AUTH.search(result.get('result', '')) and not activity:
                failures.append(name + ': authentication unavailable')
                if provider.kept_until_limit:
                    break
                continue
            limit = result.pop('_limit', None)
            if not failed and result.get('is_error') and (limit is not None or QUOTA.search(result.get('result', ''))):
                mark_limit(account, limit.get('resetsAt') if limit else None)
                self.prefs = preferences()
                if not activity:
                    if result.get('session_id'):
                        self.backend = result['session_id']
                        self.account = account['id']
                    failures.append(name + ': usage limit reached')
                    print(name + ': usage limit reached, trying the next eligible account.', file=sys.stderr, flush=True)
                    continue
                result['usage_limited_after_tools'] = True
                result['result'] = 'Usage limit reached after task tools ran. Automatic replay was stopped; check the activity before continuing.\n' + result.get('result', '')
            if result.get('is_error') and activity and args.no_session_persistence:
                result['result'] += '\nActivity:\n' + json.dumps(activity)
            self.account = account['id']
            self.backend = result.get('session_id', self.backend)
            self.record.update(accountId=account['id'], threadId=provider.thread_prefix + (self.backend or self.record_id))
            self.record['rows'].append({'kind': 'user', 'items': [dict(id=str(uuid.uuid4()), type='userMessage', content=content, sentAt=time.time())]})
            result.pop('_rows', None)
            self.record['rows'] += activity
            if '_events' not in result:
                events = []
                for row in activity:
                    for item in row['items']:
                        events += [dict(type='assistant', message={'content': [dict(type='tool_use', id=item['id'], name='Bash', input={'command': item['command']})]}),
                                   dict(type='user', message={'content': [dict(type='tool_result', tool_use_id=item['id'], content=item['aggregatedOutput'], is_error=item['status'] != 'completed')]})]
                if events:
                    result['_events'] = events
            self.record['rows'].append({'kind': 'assistant', 'items': [dict(id=str(uuid.uuid4()), type='agentMessage', text=result.get('result', ''), provider=provider.label)]})
            self.record['title'] = self.record.get('title') or content_text(content)[:100]
            self.record.setdefault('draft', [])
            if not args.no_session_persistence:
                self.record.update(provider=name, background=True)
                snapshot = self.snapshot()
                write_json(snapshot, self.record)
                notify_history(snapshot)
                result['session_id'] = self.record_id if args.session_id_format == 'uuid' else 'native:' + self.record_id
            result['provider'] = name
            result.setdefault('type', 'result')
            if args.json_schema and not result.get('is_error') and 'structured_output' not in result:
                try:
                    result['structured_output'] = json.loads(result['result'].strip().removeprefix('```json').removeprefix('```').removesuffix('```'))
                except ValueError:
                    result.update(is_error=True, result='The provider did not return valid structured JSON.')
            return result
        return {'type': 'result', 'is_error': True, 'result': '; '.join(failures) or 'No enabled provider is available.'}

def emit(result, args):
    events = result.pop('_events', [])
    streamed = result.pop('_streamed', False)
    if result.get('is_error'):
        print(result.get('result', 'VCX failed.'), file=sys.stderr, flush=True)
    if args.output_format == 'json':
        print(json.dumps(result), flush=True)
    elif args.output_format == 'stream-json':
        for event in [] if streamed else events:
            if event.get('type') != 'result':
                print(json.dumps(event), flush=True)
        if not any(e.get('type') == 'assistant' and any(p.get('type') == 'text' for p in e.get('message', {}).get('content', [])) for e in events) and not streamed and result.get('result'):
            text = result['result']
            print(json.dumps({'type': 'stream_event', 'event': {'type': 'content_block_delta', 'index': 0, 'delta': {'type': 'text_delta', 'text': text}}}), flush=True)
            print(json.dumps({'type': 'assistant', 'message': {'role': 'assistant', 'content': [{'type': 'text', 'text': text}]}}), flush=True)
        print(json.dumps(dict(result, type='result')), flush=True)
    else:
        print(result.get('result', ''), flush=True)


def ensured(provider):
    try:
        provider.ensure(preferences())
    except ProviderUnavailable as error:
        print(error)
        return ENSURE_BUSY if isinstance(error, ProviderBusy) else 1
    return 0


def main(argv=None):
    signal.signal(signal.SIGTERM, stop)
    signal.signal(signal.SIGINT, stop)
    values = sys.argv[1:] if argv is None else argv
    if len(values) == 2 and values[0] == '--check-denied-tools':
        if tool_denied(json.load(sys.stdin), values[1]):
            print('This tool invocation is denied by the task.', file=sys.stderr)
            return 2
        return 0
    if len(values) == 2 and values[0] == '--check-tools':
        payload = json.load(sys.stdin)
        allowed = set(values[1].split(','))
        tool = payload.get('tool_name', '')
        web = tool in ('web', 'web.run', 'webrun', 'web_search', 'web_search_preview', 'web_fetch', 'mcp__web__run')
        if tool not in allowed and not (web and allowed & {'WebSearch', 'WebFetch'}):
            print('This task does not allow tool ' + tool + '.', file=sys.stderr)
            return 2
        return 0
    for provider in PROVIDERS:
        if (argv or sys.argv[1:]) == [provider.ensure_flag]:
            return ensured(provider)
    args = options(sys.argv[1:] if argv is None else argv)
    os.chdir(args.cwd)
    runner = Runner(args)
    try:
        if args.input_format == 'stream-json':
            status = 0
            for line in sys.stdin:
                value = json.loads(line)
                if value.get('type') != 'user':
                    continue
                content = value['message']['content']
                result = runner.turn([{'type': 'text', 'text': content}] if isinstance(content, str) else content)
                emit(result, args)
                status = int(bool(result.get('is_error')))
                if runner.cancelled:
                    return runner.cancelled
            return status
        text = ' '.join(args.prompt)
        if not sys.stdin.isatty():
            text += ('\n' if text else '') + sys.stdin.read()
        if not text.strip():
            raise ValueError('A background prompt is required.')
        result = runner.turn([{'type': 'text', 'text': text}])
        emit(result, args)
        return runner.cancelled or int(bool(result.get('is_error')))
    finally:
        runner.close()


if __name__ == '__main__':
    try:
        sys.exit(main())
    except (OSError, ValueError, RuntimeError) as error:
        print(json.dumps({'type': 'result', 'is_error': True, 'result': str(error)}), flush=True)
        sys.exit(1)
