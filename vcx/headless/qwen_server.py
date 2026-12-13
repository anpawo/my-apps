"""The server Qwen runs on: its two request shapes, and the PC that serves it when no research uses its GPU."""
import json
import time
import urllib.parse
import uuid

from . import tools
from .tools import ProviderBusy, ProviderUnavailable, command


def curl_args(prefs, url, seconds):
    parts = urllib.parse.urlsplit(url)
    if parts.scheme not in ('http', 'https') or not parts.hostname or parts.username or parts.password:
        raise ValueError('Invalid Qwen endpoint.')
    args = ['/usr/bin/curl', '--silent', '--show-error', '--fail-with-body', '--max-time', str(seconds)]
    proxy = prefs.get('qwenProxy', '')
    if proxy:
        parsed = urllib.parse.urlsplit(proxy)
        if parsed.scheme not in ('socks5', 'socks5h') or not parsed.hostname or not parsed.port or parsed.username or parsed.password:
            raise ValueError('Invalid Qwen proxy.')
        args += ['--proxy', proxy]
    return args + [url]


def openai_url(url):
    return urllib.parse.urlsplit(url).path.rstrip('/').endswith('/chat/completions')


def openai_body(body):
    """An Ollama chat request in the OpenAI shape llama-server reads; each tool result takes the id of the call it
    answers, in order, as Ollama pairs them by position."""
    ids, messages = [], []
    for message in body['messages']:
        if message.get('tool_calls'):
            calls = [dict(id=call.get('id') or str(uuid.uuid4()), type='function', function=dict(name=call['function'].get('name'), arguments=json.dumps(call['function'].get('arguments', {}))))
                     for call in message['tool_calls']]
            ids += [call['id'] for call in calls]
            messages.append(dict(role='assistant', content=message.get('content') or '', tool_calls=calls))
        elif message['role'] == 'tool':
            messages.append(dict(role='tool', tool_call_id=ids.pop(0) if ids else str(uuid.uuid4()), content=message['content']))
        elif message.get('images'):
            parts = [dict(type='image_url', image_url=dict(url='data:image/png;base64,' + image)) for image in message['images']]
            messages.append(dict(role=message['role'], content=[dict(type='text', text=message['content'])] + parts))
        else:
            messages.append(dict(role=message['role'], content=message['content']))
    request = dict(model=body['model'], messages=messages, stream=False, chat_template_kwargs=dict(enable_thinking=False))
    if 'tools' in body:
        request['tools'] = body['tools']
    if 'format' in body:
        request['response_format'] = dict(type='json_schema', json_schema=dict(name='answer', schema=body['format']))
    return request


def ollama_answer(response):
    """The answer in Ollama's shape, from either API."""
    if 'choices' not in response:
        return response['message']
    message = response['choices'][0]['message']
    answer = dict(role='assistant', content=message.get('content') or '')
    calls = []
    for call in message.get('tool_calls') or []:
        function = call.get('function', {})
        try:
            arguments = json.loads(function.get('arguments') or '{}')
        except ValueError:
            arguments = {}
        calls.append(dict(id=call.get('id'), function=dict(name=function.get('name'), arguments=arguments if isinstance(arguments, dict) else {})))
    if calls:
        answer['tool_calls'] = calls
    return answer


# What a failed request shows of the server's own error: enough for llama-server's template or load error.
SERVER_ERROR_SHOWN = 300


def server_error(body):
    """The server's own error from a failed answer (curl --fail-with-body keeps it), as ': <text>' on one line."""
    try:
        error = json.loads(body).get('error')
    except (ValueError, AttributeError):
        return ''
    text = error.get('message', '') if isinstance(error, dict) else error if isinstance(error, str) else ''
    return ': ' + ' '.join(text.split())[:SERVER_ERROR_SHOWN].rstrip('.') if text.strip() else ''


# The PC: its tailnet address in qwenURL, its ssh host, and the llama-server ports that hold its GPU (Qwen3.6, the
# evolve loop's Gemma, Qwen3.6 heretic); only one model fits its 6 GB, so a server awake there blocks the others.
PC_ADDRESS = '100.100.151.8'
PC_SSH = 'mr-pc'
PC_LLAMA_PORTS = {8080: 'Qwen3.6', 8090: 'Gemma (the evolve loop)', 8091: 'Qwen3.6 heretic'}
PC_CHECK_SECONDS = 15
PC_UNREADABLE = 'VCX could not check that the PC is free'
PC_EXTENSA_PORT = 8087
# extensa serves /health on its accept thread but /metrics on the thread that generates, so while it answers a request
# /health comes back at once and /metrics not within this many seconds (idle, it answers in milliseconds; 09/12).
PC_EXTENSA_METRICS_SECONDS = 2
PC_CHECK = ("ps -eo args | grep -E '[/]srv/bench/|[b]ench[.]sh' | grep -v 'extensa serve' | wc -l; for p in " + ' '.join(map(str, PC_LLAMA_PORTS)) +
            "; do curl -s -m 2 http://127.0.0.1:$p/props | tr -d '\\n'; echo; curl -s -m 2 http://127.0.0.1:$p/slots | tr -d '\\n'; echo; done;"
            " curl -s -m 2 http://127.0.0.1:11434/api/ps | tr -d '\\n'; echo;"
            f" curl -s -m 2 http://127.0.0.1:{PC_EXTENSA_PORT}/health | tr -d '\\n'; echo;"
            f" curl -s -m {PC_EXTENSA_METRICS_SECONDS} http://127.0.0.1:{PC_EXTENSA_PORT}/metrics | tr -d '\\n'; echo")


def llama_state(props, slots):
    """off, asleep, idle or busy (answering, or loading a model onto the GPU), from a llama-server's /props and /slots."""
    try:
        props = json.loads(props) if props.strip() else None
    except ValueError:
        return 'busy'
    if props is None:
        return 'off'
    if 'error' in props:
        return 'busy'
    if props.get('is_sleeping'):
        return 'asleep'
    try:
        working = any(slot.get('is_processing') for slot in json.loads(slots))
    except (ValueError, AttributeError, TypeError):
        working = True
    return 'busy' if working else 'idle'


def pc_busy(prefs, run=command):
    """Why the PC is not fully free for a VCX Qwen request, or None; one it cannot read counts as busy."""
    endpoint = urllib.parse.urlsplit(prefs['qwenURL'])
    if endpoint.hostname != PC_ADDRESS:
        return None
    code, out, _ = run(['/usr/bin/ssh', '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=5', PC_SSH, PC_CHECK], timeout=PC_CHECK_SECONDS)
    lines = out.decode(errors='replace').split('\n')
    if code or len(lines) < 4 + 2 * len(PC_LLAMA_PORTS) or not lines[0].strip().isdigit():
        return PC_UNREADABLE
    if int(lines[0]):
        return 'a benchmark runs on the PC'
    target = endpoint.port if openai_url(prefs['qwenURL']) else None
    for index, (port, name) in enumerate(PC_LLAMA_PORTS.items()):
        state = llama_state(lines[1 + 2 * index], lines[2 + 2 * index])
        if port == target and state == 'busy':
            return name + ' is answering another request'
        if port != target and state in ('idle', 'busy'):
            return name + ' holds the GPU'
    loaded = lines[1 + 2 * len(PC_LLAMA_PORTS)]
    if target and '"name"' in loaded:
        return 'ollama holds a model on the GPU'
    health, metrics = lines[2 + 2 * len(PC_LLAMA_PORTS)], lines[3 + 2 * len(PC_LLAMA_PORTS)]
    if target == PC_EXTENSA_PORT and health.strip() and not metrics.strip():
        return 'Qwen4 is answering another request'
    return None


def ensure_qwen(prefs, run=command, sleep=time.sleep, now=time.monotonic):
    reach_qwen(prefs, run, sleep, now)
    reason = pc_busy(prefs, run)
    if reason:
        raise busy(reason)


def busy(reason):
    return ProviderBusy('Qwen is not used: ' + reason + ', so the PC stays free for research.')


def reach_qwen(prefs, run=command, sleep=time.sleep, now=time.monotonic):
    endpoint = urllib.parse.urlsplit(prefs['qwenURL'])
    # llama-server serves no /api/tags; its /health answers while the model sleeps.
    probe_path = '/health' if openai_url(prefs['qwenURL']) else '/api/tags'
    tags = urllib.parse.urlunsplit(endpoint._replace(path=probe_path, query='', fragment=''))
    probe = curl_args(prefs, tags, 3)
    if run(probe, timeout=5)[0] == 0:
        return
    if endpoint.hostname in ('localhost', '127.0.0.1', '::1'):
        raise ProviderUnavailable('The local Qwen server is unavailable.')
    if endpoint.hostname == PC_ADDRESS:
        # A PC that answers ssh is on: its Qwen server is stopped or cannot load (another model holds the GPU), which
        # waking it would not change.
        reason = pc_busy(prefs, run)
        if reason and reason != PC_UNREADABLE:
            raise busy(reason)
        if reason is None:
            raise ProviderUnavailable('Qwen is unavailable: the PC is on, but its Qwen server is stopped.')
    if not prefs.get('qwenWake', False):
        raise ProviderUnavailable('Qwen is unavailable. Automatic Windows wake is disabled.')
    wake = tools.HOME / '.local/bin/wake-pc'
    if not wake.is_file():
        raise ProviderUnavailable('Qwen is unavailable and the Windows wake helper is missing.')
    code, _, _ = run(['/opt/homebrew/bin/python3', str(wake)], timeout=150)
    if code:
        raise ProviderUnavailable('The Windows wake request failed. Check the Freebox wake setup.')
    deadline = now() + 60
    while now() < deadline:
        if run(probe, timeout=5)[0] == 0:
            return
        sleep(2)
    raise ProviderUnavailable('Windows was sent a wake request, but Qwen did not become ready.')


