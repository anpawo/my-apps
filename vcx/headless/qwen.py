import itertools
import json
from pathlib import Path
import re
import uuid

from . import tools
from .base import Headless
from .qwen_server import curl_args, ensure_qwen, ollama_answer, openai_body, openai_url, server_error

# A Qwen run has no step cap (the model's context bounds it); the same command giving the same output this often is a loop.
QWEN_REPEAT_STOP = 3
REQUEST_SECONDS = 120
REQUEST_STOP_SECONDS = 125
HOOK_SECONDS = 30
COMMAND_SECONDS = 120
MAX_COMMAND_CHARACTERS = 65536
MAX_OUTPUT_CHARACTERS = 16384
SYSTEM = 'You are Qwen in Vibe Code X. Complete the user request accurately. Check project instructions before changing files.'
TOOL = {'type': 'function', 'function': {'name': 'run_command', 'description': 'Run a shell command in the working folder.',
        'parameters': {'type': 'object', 'properties': {'command': {'type': 'string'}}, 'required': ['command']}}}


class Qwen(Headless):
    name = 'qwen'
    label = 'Qwen'
    account = 'qwen'
    automatic = False
    shortcut = None
    subscription = False
    native_sessions = False
    thread_prefix = ''
    kept_until_limit = False
    web_tools = False
    environment_prefixes = ()
    metered_variables = ()
    settings = dict(qwenURL='http://100.100.151.8:8080/v1/chat/completions', qwenProxy='socks5h://127.0.0.1:1056', qwenModel='qwen3.6-35b-a3b')
    ensure_flag = '--ensure-qwen'

    def add_options(self, parser):
        pass

    def check_options(self, parser, args):
        pass

    def keeps_restricted_tools(self, args):
        return False

    def account_environment(self, account):
        return {}

    def signed_in(self, env):
        return False

    def limited_elsewhere(self, account, windows, now):
        return False

    def ensure(self, prefs):
        ensure_qwen(prefs)

    def own_session(self, record_id):
        return 'qwen:' + record_id

    def run(self, runner, account, content, resume):
        args = runner.args
        if args.mcp_config or args.replacement_mcp_config:
            raise tools.ProviderUnavailable('This task requires an MCP-capable provider.')
        self.ensure(runner.prefs)
        messages = opening(runner, content)
        commands = 'Bash' not in (args.disallowedTools or '').split(',') and (args.tools is None or 'Bash' in args.tools.split(','))
        if commands and (args.permission_mode not in (None, 'bypassPermissions', 'default') or not tools.bypass_allowed(args, runner.prefs)):
            raise ValueError('Qwen requires command approval; no command was run in the background.')
        shell = Shell(runner, account, messages, commands)
        for _ in range(args.max_turns) if args.max_turns else itertools.count():
            answer, failure = ask(runner, messages, commands)
            if failure:
                return {'is_error': True, 'result': failure, '_rows': runner.activity}
            messages.append(answer)
            calls = answer.get('tool_calls', [])
            if not calls:
                text = answer.get('content', '').rsplit('</think>', 1)[-1].strip()
                if '<think>' in text:
                    text = ''
                return {'is_error': not bool(text), 'result': text or 'Qwen returned no final answer.', 'session_id': self.own_session(runner.record_id), '_rows': runner.activity}
            for call in calls:
                if shell.looped(call):
                    return {'is_error': True, 'result': f'Qwen ran the same command {QWEN_REPEAT_STOP} times with the same output; stopped as a loop.', '_rows': runner.activity}
        return {'is_error': True, 'result': 'Qwen reached the tool-step limit; the task was not replayed.', '_rows': runner.activity}


def instructions(args):
    """The project's instruction files and the skills' descriptions, which Qwen's server does not read by itself."""
    paths = [tools.HOME / '.claude/CLAUDE.md']
    for directory in reversed([Path(args.cwd), *Path(args.cwd).parents]):
        paths += [directory / name for name in ('AGENTS.md', 'CLAUDE.md')]
    text = ''.join('\n\nInstructions from ' + str(path) + ':\n' + path.read_text() for path in dict.fromkeys(paths) if path.is_file())
    skills = []
    for root in [tools.HOME / '.agents/skills', tools.HOME / '.claude/skills', Path(args.cwd) / '.agents/skills', Path(args.cwd) / '.claude/skills']:
        skills += list(root.glob('*/SKILL.md'))
    for path in dict.fromkeys(p.resolve() for p in skills):
        metadata = re.match(r'---\s*\n(.*?)\n---', path.read_text(), re.S)
        if metadata:
            text += '\n\nAvailable skill: ' + str(path) + '\n' + metadata[1]
    return text + '\nRead the matching SKILL.md with run_command before performing a task that needs a listed skill.'


def opening(runner, content):
    args = runner.args
    system = '\n\n'.join(filter(None, [args.system_prompt, args.append_system_prompt])) or SYSTEM
    messages = [{'role': 'system', 'content': system + (instructions(args) if args.tools is None else '')}]
    if runner.context():
        messages.append({'role': 'user', 'content': 'Previous conversation:\n' + runner.context()})
    message = {'role': 'user', 'content': tools.content_text(content)}
    images = [p['source']['data'] for p in content if p.get('type') == 'image']
    if images:
        message['images'] = images
    return messages + [message]


def ask(runner, messages, commands):
    """The model's next message, or None and why there is none."""
    prefs, args = runner.prefs, runner.args
    body = dict(model=prefs['qwenModel'], messages=messages, stream=False, think=False, keep_alive='5m')
    if commands:
        body['tools'] = [TOOL]
    if args.json_schema:
        body['format'] = json.loads(args.json_schema)
    if openai_url(prefs['qwenURL']):
        body = openai_body(body)
    cmd = curl_args(prefs, prefs['qwenURL'], REQUEST_SECONDS) + ['-H', 'Content-Type: application/json', '--data-binary', '@-']
    code, out, _ = tools.command(cmd, json.dumps(body).encode(), timeout=REQUEST_STOP_SECONDS)
    if code:
        return None, 'Qwen request failed (' + str(code) + ')' + server_error(out) + '.'
    response = json.loads(out)
    error = response.get('error')
    if error:
        return None, error.get('message', str(error)) if isinstance(error, dict) else error
    return ollama_answer(response), None


class Shell:
    """Runs the commands the model asks for, behind the task's refusals and his permission hooks."""

    def __init__(self, runner, account, messages, enabled):
        self.runner, self.account, self.messages, self.enabled = runner, account, messages, enabled
        self.seen = {}

    def looped(self, call):
        """Answers one tool call; True once the same command gave the same output too often."""
        function = call.get('function', {})
        script = function.get('arguments', {}).get('command', '')
        if not self.enabled or function.get('name') != 'run_command' or not script or '\0' in script or len(script) > MAX_COMMAND_CHARACTERS:
            raise ValueError('Qwen requested a tool that this task does not allow.')
        if tools.tool_denied({'tool_name': 'Bash', 'tool_input': {'command': script}}, self.runner.args.disallowedTools):
            self.answer('The command is denied by this task. Do not retry it.')
            return False
        if not self.allowed(script):
            self.answer('The command was blocked by the permission hook. Do not retry it.')
            return False
        item = dict(id=str(uuid.uuid4()), type='commandExecution', command=script, aggregatedOutput=tools.UNKNOWN_OUTCOME, status='failed')
        self.runner.activity.append({'kind': 'activity', 'items': [item]})
        code, out, err = tools.command(['/bin/zsh', '-lc', script], env=self.runner.environment(self.account), timeout=COMMAND_SECONDS)
        result = 'Exit: ' + str(code) + '\n' + (out + err).decode(errors='replace')[-MAX_OUTPUT_CHARACTERS:]
        self.answer(result)
        item.update(aggregatedOutput=result, status='completed' if code == 0 else 'failed')
        self.seen[script, result] = self.seen.get((script, result), 0) + 1
        return self.seen[script, result] >= QWEN_REPEAT_STOP

    def answer(self, text):
        self.messages.append({'role': 'tool', 'tool_name': 'run_command', 'content': text})

    def allowed(self, script):
        args = self.runner.args
        # His permission hooks, as Codex reads them.
        shared = tools.read_json(tools.HOME / '.codex/hooks.json') if args.setting_sources != '' else {}
        groups = [group for settings in (shared, tools.custom_settings(args)) for group in settings.get('hooks', {}).get('PreToolUse', [])]
        allowed = True
        for hook in [hook for group in groups if re.search(group.get('matcher') or '.*', 'Bash') for hook in group.get('hooks', [])]:
            if hook.get('type') != 'command':
                raise ValueError('Qwen cannot preserve this hook type.')
            payload = json.dumps(dict(tool_name='Bash', tool_input={'command': script}, cwd=self.runner.record['cwd'])).encode()
            status, output, _ = tools.command(['/bin/sh', '-c', hook['command']], payload, self.runner.environment(self.account), timeout=hook.get('timeout', HOOK_SECONDS))
            decision = json.loads(output) if output.strip() else {}
            if status or decision.get('hookSpecificOutput', {}).get('permissionDecision') == 'deny':
                allowed = False
        return allowed


PROVIDER = Qwen()
