"""What every provider's background run shares: the folders, JSON files, child commands, and the tool and event shapes."""
import json
import os
from pathlib import Path
import selectors
import shlex
import signal
import subprocess
import tempfile
import time

SCRIPT = Path(__file__).resolve().parents[1] / 'background.py'
HOME = Path.home()
CONFIG = Path(os.environ.get('VCX_CONFIG_HOME', HOME / 'Library/Application Support/VCX'))
STATE = Path(os.environ.get('VCX_STATE_HOME', HOME / '.local/state/vcx-rust/worker'))
AUTH_TIMEOUT_SECONDS = 10
UNKNOWN_OUTCOME = 'Outcome unknown: do not repeat without checking.'
CHILD = None


class ProviderUnavailable(RuntimeError):
    pass


class ProviderBusy(ProviderUnavailable):
    """Its machine is at work on something VCX never waits for."""


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True, mode=0o700)
    fd, name = tempfile.mkstemp(dir=path.parent)
    try:
        with os.fdopen(fd, 'w') as stream:
            json.dump(value, stream)
        os.replace(name, path)
    finally:
        if os.path.exists(name):
            os.unlink(name)


def read_json(path, default=None):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return {} if default is None else default


def command(args, data=None, env=None, timeout=None, cwd=None, on_line=None):
    global CHILD
    CHILD = subprocess.Popen(args, stdin=subprocess.PIPE if data is not None else subprocess.DEVNULL,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env, cwd=cwd, start_new_session=True)
    try:
        if on_line:
            deadline = time.monotonic() + timeout if timeout is not None else None
            chunks, errors, pending, scanned = [], [], bytearray(), 0
            outgoing = memoryview(data or b'')
            with selectors.DefaultSelector() as selector:
                for pipe in (CHILD.stdout, CHILD.stderr):
                    os.set_blocking(pipe.fileno(), False)
                    selector.register(pipe, selectors.EVENT_READ)
                if CHILD.stdin:
                    if outgoing:
                        os.set_blocking(CHILD.stdin.fileno(), False)
                        selector.register(CHILD.stdin, selectors.EVENT_WRITE)
                    else:
                        CHILD.stdin.close()
                while selector.get_map():
                    remaining = None if deadline is None else deadline - time.monotonic()
                    if remaining is not None and remaining <= 0:
                        raise subprocess.TimeoutExpired(args, timeout, output=b''.join(chunks), stderr=b''.join(errors))
                    for key, _ in selector.select(remaining):
                        pipe = key.fileobj
                        if pipe is CHILD.stdin:
                            try:
                                outgoing = outgoing[os.write(pipe.fileno(), outgoing[:65536]):]
                            except BrokenPipeError:
                                outgoing = outgoing[len(outgoing):]
                            if not outgoing:
                                selector.unregister(pipe)
                                pipe.close()
                            continue
                        value = os.read(pipe.fileno(), 65536)
                        if not value:
                            selector.unregister(pipe)
                            if pipe is CHILD.stdout and pending:
                                on_line(bytes(pending))
                                pending.clear()
                            continue
                        if pipe is CHILD.stderr:
                            errors.append(value)
                            continue
                        chunks.append(value)
                        pending.extend(value)
                        while (index := pending.find(b'\n', scanned)) >= 0:
                            line = bytes(pending[:index + 1])
                            del pending[:index + 1]
                            scanned = 0
                            on_line(line)
                        scanned = len(pending)
            CHILD.wait(timeout=None if deadline is None else max(0, deadline - time.monotonic()))
            return CHILD.returncode, b''.join(chunks), b''.join(errors)
        out, err = CHILD.communicate(data, timeout=timeout)
        return CHILD.returncode, out, err
    except BaseException:
        try:
            # Stop descendants before reaping the leader, while its PID still reserves our process group.
            if CHILD.returncode is None:
                os.killpg(CHILD.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        except PermissionError as error:
            try:
                CHILD.wait(timeout=0.1)
            except subprocess.TimeoutExpired:
                raise error
        CHILD.wait()
        raise
    finally:
        for pipe in (CHILD.stdin, CHILD.stdout, CHILD.stderr):
            if pipe:
                pipe.close()
        CHILD = None


def content_text(content):
    return '\n'.join(p.get('text', '') for p in content if p.get('type') == 'text')


def bypass_allowed(args, prefs):
    return args.dangerously_skip_permissions or (args.permission_mode == 'bypassPermissions' if args.permission_mode else prefs['mode'] == 'bypass')


def tool_denied(payload, restrictions):
    tool = payload.get('tool_name', '')
    for rule in (restrictions or '').split(','):
        if not rule:
            continue
        name = rule.split('(', 1)[0]
        if tool.startswith(name) and '(' not in rule:
            return True
        if tool == 'Bash' and name == 'Bash':
            if not rule.endswith(':*)'):
                return True
            try:
                prefix = shlex.split(rule[5:-3])
                words = shlex.split(payload.get('tool_input', {}).get('command', ''))
                words = [part.strip(';|&()$') for word in words for part in shlex.split(word)]
            except ValueError:
                return True
            # Deny prefixes conservatively across shell wrappers and git options.
            remaining = iter(words)
            if prefix and all(any(Path(word).name == part for word in remaining) for part in prefix):
                return True
    return False


def tool_activity(result):
    rows = list(result.get('_rows', []))
    if rows:
        return rows
    calls, outputs = {}, {}
    for event in result.get('_events', []):
        block = event.get('event', {}).get('content_block', {})
        if block.get('type') == 'tool_use':
            calls[block['id']] = block
        content = event.get('message', {}).get('content', [])
        if not isinstance(content, list):
            continue
        for item in content:
            if item.get('type') == 'tool_use':
                calls[item['id']] = item
            elif item.get('type') == 'tool_result':
                outputs[item['tool_use_id']] = item
    for ident, item in calls.items():
        output = outputs.get(ident)
        rows.append({'kind': 'activity', 'items': [dict(id=ident, type='commandExecution', command=item['name'] + ' ' + json.dumps(item.get('input', {})),
                     aggregatedOutput=json.dumps(output.get('content', '')) if output else UNKNOWN_OUTCOME, status='failed' if not output or output.get('is_error') else 'completed')]})
    return rows


def provider_event(line):
    if not line.startswith(b'{'):
        return None
    value = json.loads(line)
    if value.get('type') == 'error' and isinstance(value.get('message'), str):
        return value
    # Claude Code tells a refused tool call twice: a notice whose message is a string ("type": "system", "subtype":
    # "permission_denied"), then the tool result the model reads. The notice is no chat message: only the result is kept.
    if value.get('type') == 'system' and isinstance(value.get('message'), str):
        return None
    for key in ('item', 'message', 'event', 'error', 'usage'):
        # Claude Code tags an API error message with a string: "error": "rate_limit", "server_error"...
        if key in value and not isinstance(value[key], dict) and not (key == 'error' and isinstance(value[key], str)):
            raise ValueError('The provider returned an invalid ' + key + ' event.')
    content = value.get('message', {}).get('content', [])
    if not isinstance(content, list) or any(not isinstance(item, dict) for item in content):
        raise ValueError('The provider returned invalid message content.')
    block = value.get('event', {}).get('content_block', {})
    if not isinstance(block, dict):
        raise ValueError('The provider returned an invalid content block.')
    for item in [block, *content]:
        fields = ('id', 'name') if item.get('type') == 'tool_use' else ('tool_use_id',) if item.get('type') == 'tool_result' else ()
        if any(not isinstance(item.get(field), str) for field in fields):
            raise ValueError('The provider returned an invalid tool event.')
    item = value.get('item', {})
    if item.get('type') == 'command_execution' and (not isinstance(item.get('id'), str) or not isinstance(item.get('command', ''), str)):
        raise ValueError('The provider returned an invalid command event.')
    if item.get('type') == 'agent_message' and not isinstance(item.get('text'), str):
        raise ValueError('The provider returned an invalid answer event.')
    if value.get('type') == 'thread.started' and not isinstance(value.get('thread_id'), str):
        raise ValueError('The provider returned an invalid thread identifier.')
    if value.get('type') == 'result' and not isinstance(value.get('result', ''), str):
        raise ValueError('The provider returned an invalid result.')
    if isinstance(value.get('error'), dict) and not isinstance(value['error'].get('message', ''), str):
        raise ValueError('The provider returned an invalid error event.')
    return value


def custom_settings(args):
    """--settings, given as JSON or as a file."""
    if not args.settings:
        return {}
    return json.loads(args.settings) if args.settings.lstrip().startswith('{') else read_json(Path(args.settings))
