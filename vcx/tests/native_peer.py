"""A Claude in stream-json that answers each prompt with its own words, for the app's window tests."""
import json
import sys


def send(value):
    print(json.dumps(value), flush=True)


def control(message):
    subtype = message.get('request', {}).get('subtype')
    if subtype == 'set_permission_mode':
        result = {'mode': message['request']['mode']}
    elif subtype == 'apply_flag_settings':
        result = {'settings': message['request']['settings']}
    elif subtype == 'initialize':
        result = {'commands': [{'name': 'fixture-skill', 'description': 'Fixture skill', 'aliases': ['fixture-alias']}],
                  'models': [{'value': 'default', 'resolvedModel': 'fixture-claude-1'}, {'value': 'fixture-claude', 'resolvedModel': 'fixture-claude-1'}],
                  'current_permission_mode': 'bypassPermissions'}
    else:
        result = {'mcpServers': [{'name': 'fixture-mcp', 'status': 'connected'}]}
    send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': message['request_id'], 'response': result}})


def turn(message):
    answer = ''.join(block.get('text', '') for block in message['message']['content'])
    send({'type': 'system', 'subtype': 'init', 'model': 'test-claude'})
    send({'type': 'stream_event', 'event': {'type': 'message_start', 'message': {'id': 'msg-1'}}})
    send({'type': 'stream_event', 'event': {'type': 'content_block_start', 'index': 0, 'content_block': {'type': 'text', 'text': ''}}})
    send({'type': 'stream_event', 'event': {'type': 'content_block_delta', 'index': 0, 'delta': {'type': 'text_delta', 'text': answer}}})
    send({'type': 'assistant', 'message': {'id': 'msg-1', 'content': [{'type': 'text', 'text': answer}]}})
    send({'type': 'result', 'is_error': False, 'result': answer})


for line in sys.stdin:
    message = json.loads(line)
    if message.get('type') == 'control_request':
        control(message)
    elif message.get('type') == 'user':
        turn(message)
