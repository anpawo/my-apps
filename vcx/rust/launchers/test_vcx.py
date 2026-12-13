#!/usr/bin/env python3
"""The `vcx` command, run from a scratch home whose VCX Rust.app holds this checkout's debug build: his app, his command
and his state are never touched. `open` is a stub that starts the app windowless, its sessions on the debug worker
talking to a fixture agent. Run after `cargo test --workspace --no-run`: python3 vcx/rust/launchers/test_vcx.py
"""
import json
import os
import shutil
import signal
import socket
import subprocess
import time
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
LAUNCHER = HERE / 'vcx'
BUILT = HERE.parent / 'target/debug'
FIXTURE = HERE.parent / 'fixtures/fake_agent.py'
# fake_agent.py behind UUID threads and rollout files, as the conversation archive takes them.
RECORDS_AGENT = HERE.parent / 'crates/vcx-worker/tests/records_agent.py'
NATIVE_HISTORY_FLAG = 'native-history'
WAIT = 60
POLL = 0.2
SOCKET_WAIT = 90

# Starts what the launcher asked of `open` without LaunchServices: the app binary, windowless, detached, its pid kept.
OPEN_APP = '''#!/bin/sh
root="$(dirname "$(dirname "$0")")"
while [ "$1" != --args ]; do shift; done
shift
nohup "$root/home/Applications/VCX Rust.app/Contents/MacOS/vcx-rust" --windowless "$@" >> "$root/app.log" 2>&1 &
echo $! >> "$root/app.pids"
'''
# Records what the launcher asked of `open`, and starts nothing.
OPEN_RECORD = '''#!/bin/sh
printf '%s\\n' "$@" > "$(dirname "$(dirname "$0")")/open.args"
'''


class Launcher(unittest.TestCase):
    def setUp(self):
        # Unix socket paths are capped near 104 bytes, so the folders sit in /tmp.
        self.root = Path(f'/tmp/vcxl-{os.getpid()}-{self._testMethodName[-8:]}')
        shutil.rmtree(self.root, ignore_errors=True)
        for name in ('stub', 'shared', 'config', 'state', 'work', 'home'):
            (self.root / name).mkdir(parents=True, mode=0o700)
        self.home = self.root / 'home'
        self.bundle = self.home / 'Applications/VCX Rust.app/Contents/MacOS'
        self.bundle.mkdir(parents=True)
        for name in ('vcx-rust', 'vcx-worker'):
            shutil.copy2(BUILT / name, self.bundle / name)
        self.env = {k: v for k, v in os.environ.items() if not k.startswith(('VCX_', 'CLAUDE_CODE_SESSION_ID')) and k not in ('PWD', 'OLDPWD')}
        self.env.update(
            HOME=str(self.home), PATH='/usr/bin:/bin:/usr/sbin:/sbin',
            VCX_CONFIG_HOME=str(self.root / 'shared'), VCX_RUST_CONFIG_HOME=str(self.root / 'config'),
            VCX_RUST_STATE_HOME=str(self.root / 'state'), VCX_RUST_RUNTIME_HOME=str(self.root / 'state/runtime'),
            VCX_STATE_HOME=str(self.root / 'worker-state'), VCX_RUNTIME_HOME=str(self.root / 'worker-runtime'))

    def tearDown(self):
        control = self.root / 'state/control.sock'
        if control.exists():
            ask(control, {'quit': {}})
        for pid in read(self.root / 'app.pids').split():
            try:
                os.kill(int(pid), signal.SIGKILL)
            except ProcessLookupError:
                pass
        # Workers the app started: every process whose command line names this run's own folder.
        subprocess.run(['/usr/bin/pkill', '-9', '-f', str(self.root)], capture_output=True)
        shutil.rmtree(self.root, ignore_errors=True)

    def script(self, path, text):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)
        path.chmod(0o755)
        return path

    def with_open(self, text):
        """The launcher, its `open` swapped for a stub."""
        stub = self.script(self.root / 'stub/open', text)
        return self.script(self.root / 'stub/vcx', LAUNCHER.read_text().replace('/usr/bin/open', str(stub)))

    def vcx(self, *arguments, launcher=LAUNCHER):
        return subprocess.run([str(launcher), *arguments], env=self.env, cwd=self.root, capture_output=True, text=True, timeout=SOCKET_WAIT)

    def agent(self, fixture):
        (self.root / 'command.json').write_text(json.dumps(['/usr/bin/python3', str(fixture)]))
        settings = {'workerArguments': ['--runtime-test', '--runtime-fixture-command', str(self.root / 'command.json')]}
        (self.root / 'config/settings.json').write_text(json.dumps(settings))

    def folder(self, name):
        path = self.root / 'work' / name
        path.mkdir(parents=True, exist_ok=True)
        return path.resolve()

    def wait(self, what, done):
        deadline = time.monotonic() + WAIT
        last = None
        while time.monotonic() < deadline:
            last = what()
            if done(last):
                return last
            time.sleep(POLL)
        self.fail(f'never reached: {last!r}; app log: {read(self.root / "app.log")}')

    def windows(self):
        answer = ask(self.root / 'state/control.sock', {'report': {}})
        return (answer or {}).get('windows', [])

    def test_asks_open_for_the_app_in_the_background_with_a_relative_folder_made_absolute(self):
        launcher = self.with_open(OPEN_RECORD)
        here = os.path.realpath(self.root)

        self.vcx('--cwd', 'work', '--', 'hello there', launcher=launcher)

        self.assertEqual(read(self.root / 'open.args').splitlines(),
                         ['-n', '-g', '-a', str(self.home / 'Applications/VCX Rust.app'), '--args', '--cwd', here, '--cwd', f'{here}/work', '--', 'hello there'])

    def test_asks_open_for_the_app_in_front_when_focus_is_given(self):
        launcher = self.with_open(OPEN_RECORD)

        self.vcx('--focus', launcher=launcher)

        self.assertNotIn('-g', read(self.root / 'open.args').splitlines())

    def test_opens_sessions_in_the_app_and_answers_every_command(self):
        self.agent(FIXTURE)
        launcher = self.with_open(OPEN_APP)
        first, second, moved = self.folder('first'), self.folder('second'), self.folder('moved')

        self.assertIn('No VCX Rust window is open.', self.vcx('--sessions', launcher=launcher).stdout)
        self.assertEqual(self.vcx('--cwd', 'work/first', '--', 'hello', launcher=launcher).returncode, 0)
        self.wait(self.windows, lambda windows: len(windows) == 1 and drew_turns(windows[0], 1))
        self.assertEqual(self.vcx('--cwd', str(second), 'second', launcher=launcher).returncode, 0)
        windows = self.wait(self.windows, lambda windows: len(windows) == 2 and all(drew_turns(w, 1) for w in windows))
        listed = self.wait(lambda: self.vcx('--sessions', launcher=launcher).stdout.splitlines(), lambda lines: len(lines) == 2)
        sent = self.vcx('--send', listed[0].split('\t')[0], 'ping', launcher=launcher)
        moved_to = self.vcx('--set-dir', listed[1].split('\t')[0], str(moved), launcher=launcher)
        version = self.vcx('--version', launcher=launcher)
        refused = self.vcx('--nope', launcher=launcher)

        self.assertEqual({w['cwd'] for w in windows}, {str(first), str(second)})
        self.assertEqual(len(set(read(self.root / 'app.pids').split())), 2, 'the second launch went through open too')
        self.assertRegex(sent.stdout, r'^(Sent to|Queued for) ', sent.stderr)
        self.assertIn('now works in', moved_to.stdout, moved_to.stderr)
        self.assertTrue(version.stdout.startswith('vcx-rust '), version.stdout)
        self.assertNotEqual(refused.returncode, 0)
        self.assertIn('Unknown option: --nope', refused.stderr)

    # A test worker keeps saved conversations only once its runtime home holds the `native-history` flag, and only in
    # its own folder: the account's Codex home and the fixture's history sit under the app's state folder.
    def test_reopens_a_closed_window_from_its_record(self):
        self.agent(RECORDS_AGENT)
        codex = self.root / 'state/home/.codex'
        codex.mkdir(parents=True, mode=0o700)
        (self.root / 'state/runtime').mkdir(mode=0o700)
        (self.root / 'state/runtime' / NATIVE_HISTORY_FLAG).write_text('')
        accounts = {'accounts': [{'id': 'codex-fixture', 'name': 'Fixture', 'provider': 'codex', 'home': str(codex)}]}
        (self.root / 'shared/settings.json').write_text(json.dumps(accounts))
        launcher = self.with_open(OPEN_APP)
        project = self.folder('project')
        self.vcx('--cwd', str(project), '--', 'remember this', launcher=launcher)
        self.wait(self.windows, lambda windows: len(windows) == 1 and drew_turns(windows[0], 1))
        record = self.wait(lambda: saved_record(self.root / 'state/windows.json'), bool)
        name = self.vcx('--sessions', launcher=launcher).stdout.split('\t')[0]
        closed = self.vcx('--close', name, launcher=launcher)
        self.wait(self.windows, lambda windows: windows == [])
        # The window goes at once and its worker archives the record after it: a reopen meanwhile is refused.
        self.wait(lambda: read(self.root / 'state/windows.json'), lambda text: json.loads(text or '[]') == [])

        reopened = self.vcx('--cwd', str(project), '--resume', f'native:{record}', launcher=launcher)

        self.assertIn('Closed', closed.stdout, closed.stderr)
        self.assertEqual(reopened.returncode, 0, reopened.stderr)
        windows = self.wait(self.windows, lambda windows: len(windows) == 1 and drew_turns(windows[0], 1))
        self.assertEqual(windows[0]['cwd'], str(project))
        self.assertEqual(windows[0]['recordID'], record)

    def test_hands_a_background_run_to_the_binary_and_the_terminal_interface_to_its_script(self):
        python = self.home / 'self/my-apps/vcx/.venv/bin/python'
        echo = '#!/bin/sh\nprintf "%s\\n" "$0" "$@"\n'
        self.script(self.bundle / 'vcx-rust', echo)
        self.script(python, echo)

        background = self.vcx('-p', 'hello', '--model', 'opus')
        terminal = self.vcx('--terminal', '--help')

        self.assertEqual(background.stdout.splitlines(), [str(self.bundle / 'vcx-rust'), '-p', 'hello', '--model', 'opus'])
        self.assertEqual(terminal.stdout.splitlines(), [str(python), str(self.home / 'self/my-apps/vcx/terminal.py'), '--help'])


def ask(path, body):
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as stream:
            stream.settimeout(SOCKET_WAIT)
            stream.connect(str(path))
            stream.sendall((json.dumps(body) + '\n').encode())
            line = stream.makefile().readline()
        return json.loads(line) if line else None
    except (OSError, ValueError):
        return None


def drew_turns(window, turns):
    """As tests/app.rs counts them: the fixture reuses item ids, so turns are counted by their prompts."""
    kinds = [row.get('kind') for row in (window.get('page') or {}).get('rows', [])]
    return kinds.count('user') == turns and 'assistant' in kinds and window.get('idle') is True


def saved_record(windows_file):
    try:
        return next((entry['recordID'] for entry in json.loads(windows_file.read_text()) if entry.get('recordID')), None)
    except (OSError, ValueError):
        return None


def read(path):
    return path.read_text() if path.exists() else ''


if __name__ == '__main__':
    unittest.main(verbosity=2)
