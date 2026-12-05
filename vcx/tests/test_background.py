import importlib.util
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location('background', Path(__file__).parents[1] / 'background.py')
bg = importlib.util.module_from_spec(spec)
spec.loader.exec_module(bg)


class BackgroundTests(unittest.TestCase):
    def setUp(self):
        self.directory = tempfile.TemporaryDirectory()
        self.home = Path(self.directory.name)
        self.patches = [patch.object(bg, 'HOME', self.home), patch.object(bg, 'CONFIG', self.home / 'config'), patch.object(bg, 'STATE', self.home / 'state')]
        for item in self.patches:
            item.start()

    def tearDown(self):
        for item in reversed(self.patches):
            item.stop()
        self.directory.cleanup()

    def runner(self, *args):
        runner = bg.Runner(bg.options(['-p', '--cwd', str(self.home), *args]))
        self.addCleanup(runner.close)
        return runner

    def test_fallback_preserves_task_and_shared_limits(self):
        runner = self.runner()
        task = [{'type': 'text', 'text': 'Finish only the pending work.'}]
        calls = []

        def claude(account, content, resume):
            calls.append(account['provider'])
            return {'is_error': True, 'result': 'Usage limit reached', 'session_id': 'old-claude'}

        def codex(account, content, resume):
            calls.append(account['provider'])
            self.assertIsNone(resume)
            self.assertIn('old-claude', bg.content_text(content))
            self.assertIn(task[0]['text'], bg.content_text(content))
            return {'is_error': False, 'result': 'DONE: Finished', 'session_id': 'codex-thread'}

        with patch.object(runner, 'claude', side_effect=claude), patch.object(runner, 'codex', side_effect=codex):
            result = runner.turn(task)
        self.assertEqual(calls, ['claude', 'codex'])
        self.assertEqual(result['provider'], 'codex')
        self.assertIn('claude-default', bg.preferences()['limits'])
        self.assertTrue(result['session_id'].startswith('native:'))
        record = bg.read_json(runner.snapshot())
        self.assertEqual(record['threadId'], 'codex-thread')
        self.assertEqual(record['accountId'], 'codex-default')

    def test_regular_failure_and_timeout_never_replay_actions(self):
        for response in [{'is_error': True, 'result': 'Network disconnected'}, subprocess.TimeoutExpired('claude', 1)]:
            runner = self.runner('--no-session-persistence')
            with patch.object(runner, 'claude', side_effect=response if isinstance(response, Exception) else None, return_value=response), patch.object(runner, 'codex') as codex:
                result = runner.turn([{'type': 'text', 'text': 'Do the task'}])
                self.assertTrue(result['is_error'])
                codex.assert_not_called()

    def test_quota_after_an_action_keeps_activity_and_never_replays(self):
        for provider in ('claude', 'codex'):
            runner = self.runner('--provider', provider)
            response = {'is_error': True, 'result': 'Usage limit reached', 'session_id': 'partial'}
            if provider == 'claude':
                response['_events'] = [{'type': 'assistant', 'message': {'content': [{'type': 'tool_use', 'id': 'call', 'name': 'Bash', 'input': {'command': 'send_once'}}]}},
                                       {'type': 'user', 'message': {'content': [{'type': 'tool_result', 'tool_use_id': 'call', 'content': 'Already sent'}]}}]
            else:
                response['_rows'] = [{'kind': 'activity', 'items': [{'id': 'call', 'command': 'send_once', 'aggregatedOutput': 'Already sent', 'status': 'completed'}]}]
            other = 'codex' if provider == 'claude' else 'claude'
            with patch.object(runner, provider, return_value=response), patch.object(runner, other) as fallback:
                result = runner.turn([{'type': 'text', 'text': 'Send once'}])
            fallback.assert_not_called()
            self.assertTrue(result['is_error'])
            self.assertTrue(result['usage_limited_after_tools'])
            self.assertIn('Automatic replay was stopped', result['result'])
            self.assertIn('Already sent', runner.snapshot().read_text())
            runner.close()

    def test_auth_failure_before_actions_uses_another_provider(self):
        runner = self.runner('--provider', 'codex', '--no-session-persistence')
        with patch.object(runner, 'codex', return_value={'is_error': True, 'result': 'Not logged in'}), patch.object(runner, 'claude', return_value={'result': 'Done'}) as claude:
            result = runner.turn([{'type': 'text', 'text': 'Task'}])
        self.assertEqual(result['provider'], 'claude')
        claude.assert_called_once()

    def test_quota_after_a_started_file_change_never_replays(self):
        runner = self.runner('--provider', 'codex', '--no-session-persistence')
        events = [{'type': 'item.started', 'item': {'id': 'patch', 'type': 'file_change', 'changes': [{'path': 'fixture.txt'}]}},
                  {'type': 'turn.failed', 'error': {'message': 'Usage limit reached'}}]
        with patch.object(bg, 'command', return_value=(1, '\n'.join(map(json.dumps, events)).encode(), b'')), patch.object(runner, 'claude') as fallback:
            result = runner.turn([{'type': 'text', 'text': 'Change the file'}])
        fallback.assert_not_called()
        self.assertIn('Outcome unknown', result['result'])
        self.assertIn('Automatic replay was stopped', result['result'])

    def test_claude_missing_final_result_retains_started_actions(self):
        runner = self.runner('--no-session-persistence')
        event = {'type': 'assistant', 'message': {'content': [{'type': 'tool_use', 'id': 'started', 'name': 'Bash', 'input': {'command': 'send_once'}}]}}
        with patch.object(bg, 'command', return_value=(1, json.dumps(event).encode(), b'Usage limit reached')), patch.object(runner, 'codex') as fallback:
            result = runner.turn([{'type': 'text', 'text': 'Task'}])
        fallback.assert_not_called()
        self.assertIn('Outcome unknown', result['result'])

    def test_resume_and_fork_use_native_context_without_touching_original(self):
        first = self.runner()
        with patch.object(first, 'claude', return_value={'is_error': False, 'result': 'First reply', 'session_id': 'claude-thread'}):
            result = first.turn([{'type': 'text', 'text': 'First request'}])
        first.lock.close()
        original = first.snapshot().read_bytes()
        resumed = self.runner('--resume', result['session_id'], '--fork-session')
        with patch.object(resumed, 'claude', return_value={'is_error': False, 'result': 'Second reply', 'session_id': 'fork-thread'}) as claude:
            resumed.turn([{'type': 'text', 'text': 'Continue'}])
            self.assertEqual(claude.call_args.args[2], 'claude-thread')
        self.assertNotEqual(resumed.record_id, first.record_id)
        self.assertEqual(first.snapshot().read_bytes(), original)

    def test_uuid_clients_resume_the_same_native_conversation(self):
        first = self.runner('--session-id-format', 'uuid')
        with patch.object(first, 'claude', return_value={'result': 'First', 'session_id': 'backend-thread'}):
            result = first.turn([{'type': 'text', 'text': 'Task'}])
        self.assertEqual(result['session_id'], first.record_id)
        first.close()
        second = self.runner('--session-id-format', 'uuid', '--resume', result['session_id'])
        self.assertEqual(second.backend, 'backend-thread')
        self.assertEqual(second.record_id, first.record_id)

    def test_instruction_file_is_forwarded_as_system_content(self):
        path = self.home / 'instructions'
        path.write_text('Use the task API before acting.')
        args = bg.options(['-p', '--append-system-prompt-file', str(path)])
        self.assertIn('Use the task API before acting.', args.append_system_prompt)

    def test_paperclip_push_denial_covers_shell_wrappers(self):
        for script in ['git push', 'git -C /tmp push origin main', '/bin/zsh -lc "cd /tmp && git push"']:
            self.assertTrue(bg.tool_denied({'tool_name': 'Bash', 'tool_input': {'command': script}}, 'Bash(git push:*)'))
        self.assertFalse(bg.tool_denied({'tool_name': 'Bash', 'tool_input': {'command': 'git status'}}, 'Bash(git push:*)'))

    def test_explicit_mcp_servers_are_forwarded_to_codex(self):
        config = self.home / 'mcp.json'
        config.write_text(json.dumps({'mcpServers': {'fixture': {'type': 'stdio', 'command': 'fixture-mcp', 'args': ['serve']}}}))
        runner = self.runner('--mcp-config', str(config), '--strict-mcp-config', '--no-session-persistence')
        with patch.object(bg, 'command', return_value=(0, b'{"type":"item.completed","item":{"type":"agent_message","text":"Done"}}', b'')) as command:
            runner.codex({'provider': 'codex'}, [{'type': 'text', 'text': 'Task'}], None)
        self.assertTrue(any(arg.startswith('mcp_servers={"fixture"=') and 'fixture-mcp' in arg for arg in command.call_args.args[0]))

    def test_nonpersistent_followup_keeps_context_without_invalid_resume(self):
        runner = self.runner('--no-session-persistence')
        with patch.object(runner, 'claude', return_value={'is_error': False, 'result': 'First reply', 'session_id': 'transient'}) as claude:
            runner.turn([{'type': 'text', 'text': 'Remember this'}])
            runner.turn([{'type': 'text', 'text': 'Continue'}])
            self.assertIsNone(claude.call_args.args[2])
            self.assertIn('Remember this', bg.content_text(claude.call_args.args[1]))
        self.assertFalse(runner.snapshot().exists())

    def test_codex_sealed_turn_disables_local_tools_and_keeps_web(self):
        runner = self.runner('--tools', 'WebSearch,WebFetch', '--strict-mcp-config', '--no-session-persistence')
        events = [{'type': 'thread.started', 'thread_id': 'thread'}, {'type': 'item.completed', 'item': {'type': 'agent_message', 'text': 'Checked sources'}}]
        with patch.object(bg, 'command', return_value=(0, '\n'.join(map(json.dumps, events)).encode(), b'')) as command:
            result = runner.codex({'provider': 'codex'}, [{'type': 'text', 'text': 'Untrusted article'}], None)
        args = command.call_args.args[0]
        for option in ['--ignore-user-config', 'features.shell_tool=false', 'features.view_image=false', 'features.plugins=false', 'features.hooks=false', 'web_search="live"', 'sandbox_mode="read-only"']:
            self.assertIn(option, args)
        self.assertNotIn('--dangerously-bypass-approvals-and-sandbox', args)
        self.assertNotEqual(command.call_args.kwargs['cwd'], str(self.home))
        self.assertFalse(result['is_error'])

    def test_quota_skips_the_capped_account_without_skipping_other_accounts(self):
        runner = self.runner('--provider', 'claude', '--subscription-only', '--no-session-persistence')
        runner.prefs['accounts'].insert(1, {'id': 'claude-other', 'provider': 'claude'})
        runner.prefs['fallbackOrder'] = ['codex-default', 'claude-other']
        bg.write_json(bg.STATE / 'usage.json', {'claude-default': {
            'rate': {'secondary': {'usedPercent': 100, 'resetsAt': bg.time.time() + 60}}}})

        accounts = bg.candidates(runner.prefs, runner.args)

        self.assertEqual([a['id'] for a in accounts], ['claude-other', 'codex-default'])

    def test_claude_rejection_uses_provider_reset_and_falls_back_to_sealed_codex_mcp(self):
        config = json.dumps({'mcpServers': {'review': {'command': 'fixture-mcp'}}})
        runner = self.runner('--tools', 'Bash,Read,Write,Glob,Grep', '--strict-mcp-config',
                             '--codex-mcp-config', config, '--no-session-persistence')
        reset = bg.time.time() + 600
        denied = {'type': 'rate_limit_event', 'rate_limit_info': {'status': 'rejected', 'resetsAt': reset}}
        answer = {'type': 'item.completed', 'item': {'type': 'agent_message', 'text': 'Review done'}}

        with patch.object(bg, 'command', side_effect=[
                (1, json.dumps(denied).encode(), b''), (0, json.dumps(answer).encode(), b'')]) as run:
            result = runner.turn([{'type': 'text', 'text': 'Review the fixture.'}])

        self.assertEqual(result['provider'], 'codex')
        self.assertEqual(bg.preferences()['limits']['claude-default'], reset)
        cmd = run.call_args.args[0]
        self.assertIn('features.shell_tool=false', cmd)
        self.assertIn('sandbox_mode="read-only"', cmd)
        self.assertIn('web_search="disabled"', cmd)
        self.assertTrue(any(arg.startswith('mcp_servers={"review"=') for arg in cmd))
        self.assertNotIn('--dangerously-bypass-hook-trust', cmd)

    def test_subscription_only_skips_api_billing_before_sending_the_prompt(self):
        runner = self.runner('--subscription-only', '--no-session-persistence')
        login = b'{"loggedIn":true,"authMethod":"console"}'
        with patch.object(bg, 'command', side_effect=[(0, login, b''), (0, b'', b'Logged in using ChatGPT')]), \
                patch.object(runner, 'claude') as claude, patch.object(runner, 'codex', return_value={'result': 'Done'}):
            result = runner.turn([{'type': 'text', 'text': 'Review the fixture.'}])

        claude.assert_not_called()
        self.assertEqual(result['provider'], 'codex')

    def test_available_claude_keeps_the_native_browser_permissions(self):
        config = json.dumps({'mcpServers': {'review': {'command': 'fixture-mcp'}}})
        allowed = 'Bash(playwright-cli:*),Read,Write,Glob,Grep'
        runner = self.runner('--provider', 'claude', '--model', 'sonnet', '--permission-mode', 'default',
                             '--tools', 'Bash,Read,Write,Glob,Grep', '--allowedTools', allowed,
                             '--strict-mcp-config', '--codex-mcp-config', config, '--no-session-persistence')
        answer = {'type': 'result', 'result': 'Review done'}

        with patch.object(bg, 'command', return_value=(0, json.dumps(answer).encode(), b'')) as run:
            result = runner.turn([{'type': 'text', 'text': 'Review the fixture.'}])

        self.assertEqual(result['provider'], 'claude')
        args = run.call_args.args[0]
        self.assertEqual(args[args.index('--allowedTools') + 1], allowed)
        self.assertEqual(args[args.index('--permission-mode') + 1], 'default')
        self.assertIn('--strict-mcp-config', args)
        self.assertNotIn('--mcp-config', args)

    def test_sealed_strict_codex_does_not_make_incomplete_mcp_entries(self):
        config = self.home / '.codex/config.toml'
        config.parent.mkdir()
        config.write_text('[mcp_servers.lightpanda]\ncommand="lightpanda"\n')
        runner = self.runner('--tools', '', '--strict-mcp-config', '--no-session-persistence')
        with patch.object(bg, 'command', return_value=(0, b'{"type":"item.completed","item":{"type":"agent_message","text":"Done"}}', b'')) as command:
            runner.codex({'provider': 'codex'}, [{'type': 'text', 'text': 'Task'}], None)
        args = command.call_args.args[0]
        self.assertIn('--ignore-user-config', args)
        self.assertNotIn('mcp_servers.lightpanda.enabled=false', args)

    def test_claude_start_failure_does_not_switch_provider(self):
        for failure in [dict(side_effect=FileNotFoundError()), dict(return_value={'result': 'Not logged in. Please run /login', 'is_error': True})]:
            runner = self.runner('--no-session-persistence')
            with patch.object(runner, 'claude', **failure), patch.object(runner, 'codex') as codex:
                result = runner.turn([{'type': 'text', 'text': 'Task'}])
            self.assertTrue(result['is_error'])
            codex.assert_not_called()

    def test_codex_tool_events_stream_before_completion(self):
        import io
        runner = self.runner('--provider', 'codex', '--output-format', 'stream-json', '--no-session-persistence')
        events = [{'type': 'item.started', 'item': {'id': 'cmd', 'type': 'command_execution', 'command': 'true'}},
                  {'type': 'item.completed', 'item': {'id': 'cmd', 'type': 'command_execution', 'command': 'true', 'status': 'completed', 'aggregated_output': 'done'}},
                  {'type': 'item.completed', 'item': {'id': 'msg', 'type': 'agent_message', 'text': 'Answer'}}]
        output = io.StringIO()
        def run(args, *positional, on_line=None, **kwargs):
            for event in events:
                on_line(json.dumps(event).encode())
            self.assertIn('tool_use', output.getvalue())
            return 0, '\n'.join(map(json.dumps, events)).encode(), b''
        with patch('sys.stdout', output), patch.object(bg, 'command', side_effect=run):
            result = runner.turn([{'type': 'text', 'text': 'Task'}])
            bg.emit(result, runner.args)
        emitted = list(map(json.loads, output.getvalue().splitlines()))
        self.assertEqual([e['type'] for e in emitted], ['assistant', 'user', 'assistant', 'result'])

    def test_codex_retains_the_custom_permission_hook(self):
        settings = {'hooks': {'PreToolUse': [{'matcher': 'Bash', 'hooks': [{'type': 'command', 'command': 'deny-command'}]}]}}
        runner = self.runner('--tools', 'Bash', '--settings', json.dumps(settings))
        with patch.object(bg, 'command', return_value=(0, b'{"type":"item.completed","item":{"type":"agent_message","text":"Done"}}', b'')) as command:
            runner.codex({'provider': 'codex'}, [{'type': 'text', 'text': 'Task'}], None)
        args = command.call_args.args[0]
        self.assertIn('features.hooks=true', args)
        self.assertEqual(args.count('--dangerously-bypass-hook-trust'), 1)
        hook_config = next(arg for arg in args if arg.startswith('hooks.PreToolUse='))
        self.assertIn('deny-command', hook_config)
        self.assertIn('--check-tools', hook_config)

    def test_explicit_default_mode_cannot_inherit_bypass(self):
        runner = self.runner('--permission-mode', 'default', '--no-session-persistence')
        with patch.object(bg, 'command', return_value=(0, b'{"type":"item.completed","item":{"type":"agent_message","text":"Done"}}', b'')) as command:
            runner.codex({'provider': 'codex'}, [{'type': 'text', 'text': 'Task'}], None)
        self.assertNotIn('--dangerously-bypass-approvals-and-sandbox', command.call_args.args[0])
        self.assertIn('read-only', command.call_args.args[0])

    def test_restricted_claude_never_gets_bypass(self):
        for extra, mode in [(['--restricted'], 'auto'), ([], 'bypassPermissions')]:
            runner = self.runner('--no-session-persistence', *extra)
            runner.prefs['mode'] = 'bypass'
            with patch.object(bg, 'command', return_value=(0, b'', b'')) as command:
                runner.claude({'provider': 'claude'}, [{'type': 'text', 'text': 'Task'}], None)
            args = command.call_args.args[0]
            self.assertEqual(args[args.index('--permission-mode') + 1], mode)

    def test_claude_turns_capped_only_when_asked(self):
        for extra, cap in [([], None), (['--max-turns', '5'], '5')]:
            runner = self.runner('--no-session-persistence', *extra)
            with patch.object(bg, 'command', return_value=(0, b'', b'')) as command:
                runner.claude({'provider': 'claude'}, [{'type': 'text', 'text': 'Task'}], None)
            args = command.call_args.args[0]
            self.assertEqual(args[args.index('--max-turns') + 1] if '--max-turns' in args else None, cap)

    def test_sealed_tool_guard_denies_native_file_edits(self):
        import io
        for tool, status in [('Bash', 0), ('apply_patch', 2), ('Read', 2)]:
            with patch('sys.stdin', io.StringIO(json.dumps({'tool_name': tool}))), patch('sys.stderr', io.StringIO()):
                self.assertEqual(bg.main(['--check-tools', 'Bash']), status)
        with patch('sys.stdin', io.StringIO('{"tool_name":"web.run"}')):
            self.assertEqual(bg.main(['--check-tools', 'WebSearch']), 0)
        with patch('sys.stdin', io.StringIO('{"tool_name":"webrun"}')):
            self.assertEqual(bg.main(['--check-tools', 'WebSearch']), 0)

    def test_codex_startup_warnings_do_not_prevent_quota_fallback(self):
        runner = self.runner('--provider', 'codex', '--no-session-persistence')
        events = [{'type': 'item.completed', 'item': {'id': 'warning', 'type': 'error', 'message': 'Hooks are enabled'}},
                  {'type': 'turn.failed', 'error': {'message': 'Usage limit reached'}}]
        with patch.object(bg, 'command', return_value=(1, '\n'.join(map(json.dumps, events)).encode(), b'')), patch.object(runner, 'claude', return_value={'result': 'Done'}) as fallback:
            result = runner.turn([{'type': 'text', 'text': 'Task'}])
        fallback.assert_called_once()
        self.assertEqual(result['provider'], 'claude')

    def test_stream_input_accepts_string_content(self):
        import io
        self.addCleanup(os.chdir, os.getcwd())
        with patch('sys.stdin', io.StringIO('{"type":"user","message":{"content":"Question"}}\n')), patch('sys.stdout', io.StringIO()), patch.object(bg.Runner, 'turn', return_value={'result': 'Answer'}) as turn:
            self.assertEqual(bg.main(['-p', '--cwd', str(self.home), '--input-format', 'stream-json']), 0)
        self.assertEqual(turn.call_args.args[0], [{'type': 'text', 'text': 'Question'}])

    def test_claude_api_error_message_is_a_valid_event(self):
        event = bg.provider_event(b'{"type":"assistant","error":"rate_limit","message":{"content":[{"type":"text","text":"API Error"}]}}')
        self.assertEqual(event['error'], 'rate_limit')
        for bad in (b'{"error":3}', b'{"error":{"message":3}}'):
            with self.assertRaises(ValueError):
                bg.provider_event(bad)

    def test_disabled_profiles_and_cached_limits_are_respected(self):
        prefs = bg.preferences()
        prefs['provider'] = 'qwen'
        self.assertEqual(bg.candidates(prefs, bg.options(['-p']))[0]['provider'], 'claude')
        prefs['defaultProvider'] = 'codex'
        prefs['accounts'][0]['enabled'] = False
        self.assertEqual([a['provider'] for a in bg.candidates(prefs, bg.options(['-p']))], ['codex'])

    def test_resumes_a_saved_qwen_conversation_on_a_supported_provider(self):
        old = self.runner()
        thread = 'qwen:' + old.record_id
        old.record.update(threadId=thread, accountId='qwen', provider='qwen', rows=[
            {'kind': 'user', 'items': [{'content': [{'type': 'text', 'text': 'Earlier question'}]}]}])
        bg.write_json(old.snapshot(), old.record)
        old.close()
        resumed = self.runner('--provider', 'codex', '--resume', thread, '--no-session-persistence')

        with patch.object(resumed, 'codex', return_value={'result': 'Continued', 'session_id': 'codex-id'}) as codex:
            result = resumed.turn([{'type': 'text', 'text': 'Keep going'}])

        self.assertEqual(result['result'], 'Continued')
        _, task, native_resume = codex.call_args.args
        self.assertIsNone(native_resume)
        self.assertIn('Earlier question', task[0]['text'])

    def test_retired_qwen_settings_do_not_add_a_candidate(self):
        prefs = bg.preferences()
        prefs['defaultProvider'] = 'qwen'
        prefs['accounts'].append({'id': 'qwen', 'provider': 'qwen'})
        prefs['fallbackOrder'] = ['qwen', 'codex-default']

        providers = [account['provider'] for account in bg.candidates(prefs, bg.options(['-p']))]

        self.assertEqual(providers, ['codex', 'claude'])

    def test_qwen_requests_fail_before_running_a_provider(self):
        with patch.object(bg, 'command') as command, patch('sys.stderr'):
            for args in (['--ensure-qwen'], ['-p', '--provider', 'qwen', 'Task']):
                with self.assertRaises(SystemExit) as error:
                    bg.main(args)
                self.assertEqual(error.exception.code, 2)
        command.assert_not_called()

    def test_schema_and_unknown_flags_fail_before_running(self):
        with self.assertRaises(SystemExit), patch.object(bg, 'command') as command:
            bg.options(['-p', '--unsupported-security-flag'])
            command.assert_not_called()

    def test_provider_environment_does_not_inherit_another_codex_profile(self):
        with patch.dict(os.environ, {'CODEX_HOME': '/tmp/other-profile', 'CODEX_THREAD_ID': 'other-thread'}):
            default = bg.environment({'provider': 'codex'})
            selected = bg.environment({'provider': 'codex', 'home': '/tmp/selected-profile'})
        self.assertTrue('CODEX_HOME' not in default, 'default account inherited CODEX_HOME')
        self.assertTrue('CODEX_THREAD_ID' not in default, 'default account inherited CODEX_THREAD_ID')
        self.assertEqual(selected['CODEX_HOME'], '/tmp/selected-profile')


if __name__ == '__main__':
    unittest.main()
