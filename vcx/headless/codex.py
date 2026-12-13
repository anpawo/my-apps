import base64
import json
from pathlib import Path
import re
import shlex
import tempfile
import uuid

from . import tools
from .base import Headless

WEB_TOOLS = {'WebSearch', 'WebFetch'}
# A model named for Claude is left out: Codex then runs its own default.
FOREIGN_MODELS = ('haiku', 'sonnet', 'opus')
FOREIGN_MODEL_PREFIX = 'claude-'
SEALED = ['-c', 'features.view_image=false',
          '-c', 'features.code_mode=false', '-c', 'features.multi_agent=false', '-c', 'features.multi_agent_v2=false',
          '-c', 'features.plugins=false', '-c', 'features.apps=false', '-c', 'features.hooks=false',
          '-c', 'features.codex_hooks=false', '-c', 'features.skip_host_skill_discovery=true']


class Codex(Headless):
    name = 'codex'
    label = 'Codex'
    account = 'codex-default'
    automatic = True
    shortcut = '--codex'
    subscription = True
    native_sessions = True
    thread_prefix = ''
    kept_until_limit = False
    web_tools = True
    environment_prefixes = ('CODEX',)
    metered_variables = ('OPENAI_API_KEY', 'CODEX_API_KEY')
    settings = {}
    ensure_flag = None

    def add_options(self, parser):
        parser.add_argument('--codex-mcp-config', dest='replacement_mcp_config', metavar='CODEX_MCP_CONFIG',
                            help='Use these explicit MCP tools in place of native tools on Codex.')

    def check_options(self, parser, args):
        if args.replacement_mcp_config and (not args.strict_mcp_config or args.tools is None or args.mcp_config):
            parser.error('--codex-mcp-config requires --tools and --strict-mcp-config, and replaces --mcp-config on Codex.')

    def keeps_restricted_tools(self, args):
        return bool(args.replacement_mcp_config)

    def account_environment(self, account):
        return {'CODEX_HOME': account['home']} if account.get('home') else {}

    def signed_in(self, env):
        code, out, err = tools.command(['codex', 'login', 'status'], env=env, timeout=tools.AUTH_TIMEOUT_SECONDS)
        return code == 0 and b'logged in using chatgpt' in (out + err).lower()

    def limited_elsewhere(self, account, windows, now):
        return False

    def ensure(self, prefs):
        pass

    def own_session(self, record_id):
        return None

    def run(self, runner, account, content, resume):
        args = runner.args
        sealed = args.tools is not None
        hooks = guarded_hooks(args)
        local_tools = set((args.tools or '').split(',')) - {''} - WEB_TOOLS if not args.replacement_mcp_config else set()
        if sealed and local_tools - {'Bash'}:
            return {'is_error': True, 'result': 'Codex cannot preserve this explicit local-tool allowlist.'}
        if args.permission_mode and args.permission_mode not in ('bypassPermissions', 'default'):
            raise ValueError('Codex cannot preserve this permission mode in a background task.')
        shell = (not sealed or 'Bash' in local_tools) and 'Bash' not in (args.disallowedTools or '').split(',')
        cmd = ['codex', 'exec'] + (['fork' if args.fork_session else 'resume', resume] if resume else [])
        cmd += ['--json', '--skip-git-repo-check'] + (['--ephemeral'] if args.no_session_persistence else [])
        cmd += sandbox_arguments(args, runner.prefs, shell) + refused_servers(args, account) + server_arguments(args)
        if hooks:
            cmd += ['--dangerously-bypass-hook-trust', '-c', 'features.hooks=true', '-c', 'features.codex_hooks=true']
            for event, groups in hooks.items():
                cmd += ['-c', 'hooks.' + event + '=' + toml(groups)]
        if args.model and args.model not in FOREIGN_MODELS and not args.model.startswith(FOREIGN_MODEL_PREFIX):
            cmd += ['--model', args.model]
        if args.effort:
            cmd += ['-c', 'model_reasoning_effort=' + json.dumps(args.effort)]
        for path in [] if sealed else args.add_dir:
            cmd += ['--add-dir', path]
        stream = Stream(runner)
        with tempfile.TemporaryDirectory(prefix='vcx-input-') as directory:
            cmd += input_arguments(args, content, Path(directory))
            code, out, err = tools.command(cmd + ['-'], tools.content_text(content).encode(), runner.environment(account),
                                           cwd=directory if sealed else None, on_line=stream.receive)
        if not stream.received:
            for line in out.splitlines():
                stream.receive(line)
        return outcome(runner, stream, code, err, resume)


def toml(value):
    if isinstance(value, dict):
        return '{' + ','.join(json.dumps(k) + '=' + toml(v) for k, v in value.items()) + '}'
    if isinstance(value, list):
        return '[' + ','.join(map(toml, value)) + ']'
    return json.dumps(value)


def guarded_hooks(args):
    """The task's hooks, behind the guards that hold its refused and allowed tools."""
    hooks = dict(tools.custom_settings(args).get('hooks', {}))
    guards = [('--check-denied-tools', args.disallowedTools)] if args.disallowedTools else []
    if args.tools is not None and not args.replacement_mcp_config:
        guards.append(('--check-tools', args.tools))
    for flag, names in guards:
        guard = shlex.join(['/usr/bin/python3', str(tools.SCRIPT), flag, names])
        hooks['PreToolUse'] = [{'matcher': '.*', 'hooks': [{'type': 'command', 'command': guard}]}] + hooks.get('PreToolUse', [])
    return hooks


def sandbox_arguments(args, prefs, shell):
    bypass = tools.bypass_allowed(args, prefs)
    if args.tools is not None:
        web = not args.replacement_mcp_config and args.tools and 'Web' in args.tools
        return ['--ignore-user-config', '--ignore-rules', '-c', 'approval_policy="never"',
                '-c', 'sandbox_mode=' + json.dumps('danger-full-access' if shell and bypass else 'read-only'), '-c', 'project_doc_max_bytes=0',
                '-c', 'features.shell_tool=' + json.dumps(shell), *SEALED, '-c', 'web_search="' + ('live' if web else 'disabled') + '"']
    flags = ['--dangerously-bypass-approvals-and-sandbox'] if bypass else ['--sandbox', 'read-only', '-c', 'approval_policy="never"']
    return flags + ([] if shell else ['-c', 'features.shell_tool=false'])


def refused_servers(args, account):
    """Turns off the MCP servers of his own configuration a strict or refusing task must not reach."""
    flags = []
    if args.tools is None and (args.strict_mcp_config or args.disallowedTools):
        if args.strict_mcp_config:
            flags += ['-c', 'mcp_servers={}']
        files = [Path(account.get('home', tools.HOME / '.codex')) / 'config.toml']
        files += [p / '.codex/config.toml' for p in [Path(args.cwd), *Path(args.cwd).parents]]
        for path in files:
            try:
                text = path.read_text()
            except OSError:
                continue
            for name in re.findall(r'^\[mcp_servers\.([A-Za-z0-9_-]+)\]', text, re.M):
                if args.strict_mcp_config or any('mcp__' + name in tool for tool in args.disallowedTools.split(',')):
                    flags += ['-c', 'mcp_servers.' + name + '.enabled=false']
    return flags + (['-c', 'features.apps=false', '-c', 'features.plugins=false'] if args.disallowedTools else [])


def server_arguments(args):
    flags = []
    for config in [args.replacement_mcp_config] if args.replacement_mcp_config else args.mcp_config:
        if args.tools is not None and not args.replacement_mcp_config:
            raise ValueError('An explicit MCP configuration cannot be added to a sealed tool allowlist.')
        value = json.loads(config) if config.lstrip().startswith('{') else json.loads((Path(args.cwd) / config).read_text())
        servers = {name: server_entry(server, args.replacement_mcp_config) for name, server in value.get('mcpServers', {}).items()}
        flags += ['-c', 'mcp_servers=' + toml(servers)]
    return flags


def server_entry(server, replaces_native_tools):
    if server.get('type', 'stdio') not in ('stdio', 'http'):
        raise tools.ProviderUnavailable('This MCP transport requires Claude.')
    if 'command' in server:
        entry = {key: server[key] for key in ('command', 'args', 'env') if key in server}
    elif 'url' in server:
        entry = {'url': server['url'], 'http_headers': server.get('headers', {})}
    else:
        raise ValueError('An MCP server needs a command or URL.')
    entry['enabled'] = not server.get('disabled', False)
    if replaces_native_tools:
        entry.update(required=True, default_tools_approval_mode='approve')
    return entry


def input_arguments(args, content, directory):
    flags = []
    for i, piece in enumerate(content):
        if piece.get('type') == 'image':
            image = directory / (str(i) + '.png')
            image.write_bytes(base64.b64decode(piece['source']['data'], validate=True))
            flags += ['--image', str(image)]
    if args.json_schema:
        schema = directory / 'schema.json'
        schema.write_text(args.json_schema)
        flags += ['--output-schema', str(schema)]
    system = '\n\n'.join(filter(None, [args.system_prompt, args.append_system_prompt]))
    return flags + (['-c', 'developer_instructions=' + json.dumps(system)] if system else [])


class Stream:
    """Reads Codex's events into the run's activity and tells them again in the shape `vcx -p` streams."""

    def __init__(self, runner):
        self.runner = runner
        self.received, self.emitted = [], []
        self.started, self.activity = set(), {}

    def receive(self, line):
        event = tools.provider_event(line)
        if event is None:
            return
        self.received.append(event)
        if event.get('type') == 'thread.started':
            self.runner.backend = event.get('thread_id') or self.runner.backend
        if event.get('type') in ('item.started', 'item.completed'):
            item, complete = event.get('item', {}), event['type'] == 'item.completed'
            self.keep(item, complete)
            for value in self.told(item, complete):
                self.emitted.append(value)
                self.runner.stream_event(value)

    def keep(self, item, complete):
        if item.get('type') in (None, 'agent_message', 'reasoning', 'error'):
            return
        ident = item.get('id', str(uuid.uuid4()))
        self.activity[ident] = {'kind': 'activity', 'items': [dict(id=ident, type='commandExecution', command=item.get('command', item['type']),
            aggregatedOutput=item.get('aggregated_output', json.dumps(item)) if complete else tools.UNKNOWN_OUTCOME,
            status=item.get('status', 'completed') if complete else 'failed')]}
        self.runner.activity = list(self.activity.values())

    def told(self, item, complete):
        events = []
        if item.get('type') == 'command_execution':
            ident = item['id']
            if ident not in self.started:
                self.started.add(ident)
                events.append(dict(type='assistant', message={'content': [dict(type='tool_use', id=ident, name='Bash', input={'command': item.get('command', '')})]}))
            if complete:
                events.append(dict(type='user', message={'content': [dict(type='tool_result', tool_use_id=ident, content=item.get('aggregated_output', ''), is_error=item.get('status') == 'failed')]}))
        if complete and item.get('type') == 'agent_message':
            events.append(dict(type='assistant', message={'role': 'assistant', 'content': [{'type': 'text', 'text': item['text']}]}))
        return events


def outcome(runner, stream, code, err, resume):
    events = stream.received
    answers = [v['item']['text'] for v in events if v.get('type') == 'item.completed' and v.get('item', {}).get('type') == 'agent_message']
    failures = [v.get('error', {}).get('message', 'Codex turn failed') for v in events if v.get('type') == 'turn.failed']
    if not failures and not answers:
        failures = [v['message'] for v in events if v.get('type') == 'error']
    session = next((v['thread_id'] for v in events if v.get('type') == 'thread.started'), resume)
    text = failures[-1] if failures else answers[-1] if answers else err.decode(errors='replace') or 'Codex returned no answer.'
    usage = next((v.get('usage', {}) for v in reversed(events) if v.get('type') == 'turn.completed'), {})
    cached = usage.get('cached_input_tokens', 0)
    result = {'is_error': code != 0 or bool(failures) or not answers, 'result': text, 'session_id': session, '_rows': runner.activity,
              'usage': {'input_tokens': max(0, usage.get('input_tokens', 0) - cached), 'cache_read_input_tokens': cached, 'output_tokens': usage.get('output_tokens', 0)}}
    if runner.args.output_format == 'stream-json':
        result.update(_events=stream.emitted, _streamed=True)
    return result


PROVIDER = Codex()
