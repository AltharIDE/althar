#!/usr/bin/env python3
"""Workspaces elsewhere, end to end, in the native app: a workspace on another computer reached over SSH and one paired
over HTTPS, listed, connected, switched between, dropped, reconnected, and cut off as its device is revoked.

The other computer is althar-host serving a profile of its own here (apps/host's build, `bun run build` there), reached
through a stand-in OpenSSH that runs the remote command on this computer (ALTHAR_SSH_TOOLS, as the end-to-end specs give
a server of their own), and over its own HTTPS listener with a certificate made for the run. The app is a release build
with the tests' hooks (`cargo build --release -p althar-native --features test-hooks`), driven through its socket, on a
display of its own (Xvfb) and a session bus of its own with an unlocked gnome-keyring, which seals the paired device's key.

    python3 apps/native/conformance/elsewhere/elsewhere.py

Needs node, openssl, Xvfb, dbus-run-session, gnome-keyring-daemon and a Vulkan driver (Mesa's lavapipe will do). It
says each step and what the app answered, fails at the first that isn't as it should be, and stops what it started.
"""

import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, '..', '..', '..', '..'))
HOST = os.path.join(REPO, 'apps', 'host', 'dist', 'althar-host.js')
TARGET = os.environ.get('CARGO_TARGET_DIR', os.path.join(REPO, 'apps', 'native', 'target'))
APP = os.path.join(TARGET, 'release', 'althar-native')
PORT = 6769

started = []


def run(*command, **options):
    ran = subprocess.run(command, capture_output=True, text=True, **options)
    if ran.returncode != 0:
        raise SystemExit(f'{command[:4]} failed ({ran.returncode}): {ran.stderr.strip()[-600:]}')
    return ran.stdout


def host(*arguments):
    return run('node', '--no-warnings', HOST, *arguments)


def serve(profile, log):
    process = subprocess.Popen(['node', '--no-warnings', HOST, 'serve', '--profile', profile],
                               stdout=open(log, 'w'), stderr=subprocess.STDOUT, start_new_session=True)
    started.append(process)
    for _ in range(120):
        if 'Workspace ready' in open(log).read():
            return process
        time.sleep(0.25)
    raise SystemExit('althar-host did not start: see ' + log)


def stop(process):
    if process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(10)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)


class Driver:
    def __init__(self, path):
        self.socket = socket.socket(socket.AF_UNIX)
        for _ in range(600):
            try:
                self.socket.connect(path)
                break
            except OSError:
                time.sleep(0.25)
        else:
            raise SystemExit('the app never listened for its driver')
        self.file = self.socket.makefile('rw')

    def say(self, line):
        self.file.write(line + '\n')
        self.file.flush()
        answer = json.loads(self.file.readline())
        shown = line if len(line) < 80 else line[:77] + '…'
        print(f'> {shown}\n  {json.dumps(answer)[:300]}', flush=True)
        if not answer.get('ok'):
            raise SystemExit(f'{line} failed: {answer.get("error")}')
        return answer

    def standing(self, id):
        saved = {one['id']: one for one in self.say('workspaces')['saved']}
        return (saved[id]['standing'] or 'None').split(' ')[0]

    def showing(self, workspace, seconds=5):
        """Waits for the window on show to be the workspace's: an opening shows on the window's next turn."""
        for _ in range(seconds * 20):
            if self.say('state')['workspace'] == workspace:
                return
            time.sleep(0.05)
        raise SystemExit(f'{workspace} never showed')

    def until(self, id, standing, seconds=30):
        for _ in range(seconds * 4):
            if self.standing(id) == standing:
                return
            time.sleep(0.25)
        raise SystemExit(f'{id} never stood {standing}')


def main():
    for program in ['node', 'openssl', 'Xvfb', 'dbus-run-session', 'gnome-keyring-daemon']:
        if shutil.which(program) is None:
            raise SystemExit(f'{program} is needed')
    for built in [HOST, APP]:
        if not os.path.exists(built):
            raise SystemExit(f'{built} is not built')
    root = tempfile.mkdtemp(prefix='althar-elsewhere-')
    try:
        remote = os.path.join(root, 'remote')
        os.makedirs(remote, mode=0o700)
        host('init', '--profile', remote)
        tls = os.path.join(root, 'tls')
        os.makedirs(tls, mode=0o700)
        run('openssl', 'req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:prime256v1', '-nodes',
            '-days', '2', '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1',
            '-keyout', os.path.join(tls, 'key.pem'), '-out', os.path.join(tls, 'cert.pem'))
        for made in ['key.pem', 'cert.pem']:
            os.chmod(os.path.join(tls, made), 0o600)
        host('configure-network', '--profile', remote, '--origin', f'https://127.0.0.1:{PORT}',
             '--tls-certificate', os.path.join(tls, 'cert.pem'), '--tls-key', os.path.join(tls, 'key.pem'))
        serving = serve(remote, os.path.join(root, 'serve.log'))

        tools = os.path.join(root, 'tools')
        os.makedirs(tools)
        with open(os.path.join(tools, 'ssh'), 'w') as ssh:
            ssh.write('#!/bin/sh\n# A stand-in for OpenSSH: runs its last argument, the remote command, here.\n'
                      'for last; do :; done\nexec sh -c "$last"\n')
        launcher = os.path.join(root, 'launcher')
        with open(launcher, 'w') as script:
            script.write(f'#!/bin/sh\nexec node --no-warnings {HOST} "$@"\n')
        for script in [os.path.join(tools, 'ssh'), launcher]:
            os.chmod(script, 0o755)

        home = os.path.join(root, 'home')
        profile = os.path.join(root, 'profile')
        os.makedirs(home)
        os.makedirs(profile, mode=0o700)
        driver_path = os.path.join(root, 'driver.sock')
        display = ':' + str(90 + os.getpid() % 9)
        xvfb = subprocess.Popen(['Xvfb', display, '-screen', '0', '1400x900x24'], stdout=subprocess.DEVNULL,
                                stderr=subprocess.DEVNULL, start_new_session=True)
        started.append(xvfb)
        inside = os.path.join(root, 'inside.sh')
        with open(inside, 'w') as script:
            script.write('#!/bin/sh\n'
                         f'eval "$(echo -n run | gnome-keyring-daemon --unlock --components=secrets)"\n'
                         f'exec {APP}\n')
        os.chmod(inside, 0o755)
        environment = {**os.environ, 'HOME': home, 'DISPLAY': display, 'XDG_SESSION_TYPE': 'x11',
                       'ALTHAR_PROFILE': profile, 'ALTHAR_DRIVER': 'socket:' + driver_path,
                       'ALTHAR_SSH_TOOLS': tools}
        app = subprocess.Popen(['dbus-run-session', '--', inside], env=environment, cwd=root,
                               stdout=open(os.path.join(root, 'app.log'), 'w'), stderr=subprocess.STDOUT,
                               start_new_session=True)
        started.append(app)
        driver = Driver(driver_path)

        driver.say('ready')
        assert driver.say('workspaces')['saved'] == [], 'nothing is saved at first'

        # Over SSH: checked, saved and opened in the window's place.
        check = driver.say(f'check fixture {launcher} {remote}')['check']
        driver.say(f'connect {check} Kestrel')
        kestrel = driver.say('workspaces')['shown']
        driver.until(kestrel, 'Connected')
        driver.say('switch local')
        driver.showing('here')
        driver.say(f'switch {kestrel}')
        driver.showing(kestrel)

        # Over HTTPS: paired by a code its host made.
        code = next(line for line in host('pair', '--profile', remote).splitlines()
                    if line.startswith('althar-pairing1.'))
        driver.say(f'pair {code} Paired')
        paired = driver.say('workspaces')['shown']
        driver.until(paired, 'Connected')
        assert kestrel in driver.say('workspaces')['opened'], 'when each was last opened is kept'

        # Forgotten, its key with it, and put back with Undo.
        driver.say(f'forget {paired}')
        assert paired not in [one['id'] for one in driver.say('workspaces')['saved']], 'forgotten'
        driver.say(f'restore {paired}')
        assert paired in [one['id'] for one in driver.say('workspaces')['saved']], 'put back'

        # The host goes: both drop, saying why, and come back only as the person asks.
        stop(serving)
        driver.until(kestrel, 'Disconnected')
        driver.until(paired, 'Disconnected')
        serving = serve(remote, os.path.join(root, 'serve.log'))
        time.sleep(1)
        assert driver.standing(paired) == 'Disconnected', 'a workspace elsewhere is not reconnected by itself'
        driver.say('reconnect')
        driver.until(paired, 'Connected')
        driver.say(f'switch {kestrel}')
        driver.showing(kestrel)
        driver.say('reconnect')
        driver.until(kestrel, 'Connected')

        # The paired device revoked: its connection closes at once, and reconnecting is refused.
        devices = json.loads(host('devices', '--profile', remote, '--json'))['clients']
        device = next(one['deviceId'] for one in devices if one['revokedAt'] is None)
        host('revoke-device', '--profile', remote, '--device-id', device)
        driver.until(paired, 'Disconnected')
        driver.say(f'switch {paired}')
        driver.showing(paired)
        driver.say('reconnect')
        time.sleep(3)
        assert driver.standing(paired) == 'Disconnected', 'a revoked device stays out'
        print('workspaces elsewhere: as they should be')
    finally:
        for process in reversed(started):
            stop(process)
        shutil.rmtree(root, ignore_errors=True)


if __name__ == '__main__':
    sys.exit(main())
