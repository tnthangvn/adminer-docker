#!/usr/bin/env python3
import argparse
import functools
import hashlib
import http.server
import json
import os
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
UNIX_FILES = ["adminer-instrument-linux-x86_64", "adminer-instrument-linux-aarch64", "adminer-instrument-macos-aarch64"]
WINDOWS_FILE = "adminer-instrument-windows-x86_64.exe"
OLD_SCRIPT = '#!/bin/sh\n[ "$1" = --version ] && echo "adminer-instrument {}"\n'
SCRIPT = """#!/bin/sh
case "$*" in
  --version) echo "adminer-instrument {}" ;;
  "quit --help" | "restart --help") ;;
  "" | quit) echo "ran $*" >> "${{RUN_LOG:-/dev/null}}" ;;
  restart) echo "ran $*" >> "${{RUN_LOG:-/dev/null}}"; echo "${{RESTART_SAYS:-Adminer Instrument is not running.}}"; exit "${{RESTART_EXIT:-0}}" ;;
  *) exit 2 ;;
esac
"""
SYSTEMCTL = """#!/bin/sh
echo "systemctl $*" >> "${RUN_LOG:-/dev/null}"
case "$*" in
  *is-active*) [ -n "${SERVICE:-}" ] ;;
  *) [ "${SERVICE:-}" != broken ] ;;
esac
"""
PROFILE_FILES = ["master.key", "profiles.enc", "profiles.enc.unreadable-1", "store.lock", "running.lock", "running"]


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def publish(folder, files, sums=None):
    folder.mkdir(parents=True)
    for name, data in files.items():
        (folder / name).write_bytes(data)
    lines = [f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in files.items()]
    (folder / "SHA256SUMS.txt").write_text("".join(lines) if sums is None else sums, newline="\n")


def make_releases(root, binary):
    def release(folder, version, *, sums=None, content=None):
        files = dict.fromkeys([*UNIX_FILES, WINDOWS_FILE], content or SCRIPT.format(version).encode())
        if binary and content is None:
            files[WINDOWS_FILE] = binary.read_bytes() + version.encode()
        publish(root / folder, files, sums)

    release("latest/download", "2.0.0")
    release("download/v1.0.0", "1.0.0")
    release("download/v0.9.0", "0.9.0", content=OLD_SCRIPT.format("0.9.0").encode())
    wrong = "".join(f"{'0' * 64}  {name}\n" for name in [*UNIX_FILES, WINDOWS_FILE])
    release("download/v3.0.0-wrong-sum", "3.0.0", sums=wrong)
    release("download/v3.0.0-not-listed", "3.0.0", sums=f"{'0' * 64}  another-file\n")
    release("download/v3.0.0-broken", "3.0.0", content=b"#!/bin/sh\nexit 3\n")


def serve(root):
    handler = functools.partial(QuietHandler, directory=str(root))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return f"http://127.0.0.1:{server.server_port}"


def expect(condition, message, output=""):
    if not condition:
        sys.exit(f"FAILED: {message}\n{output}")


def done(label, name):
    print(f"ok  {label}: {name}", flush=True)


class Unix:
    def __init__(self, releases, image=None):
        self.label = image or "host"
        self.image = image
        self.releases = releases
        self.container = None
        if image:
            self.container = subprocess.check_output(
                ["docker", "run", "--detach", "--rm", "--network", "host", "--volume", f"{HERE}:/packaging:ro",
                 "--name", f"ig-test-install-{os.getpid()}", image, "sleep", "900"], text=True).strip()
            subprocess.run(["docker", "exec", self.container, "sh", "-c",
                            "command -v curl || command -v wget || (apt-get update && apt-get install -y curl)"],
                           check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        self.home = "/tmp/home dir" if image else tempfile.mkdtemp(prefix="home dir ")
        self.script = "/packaging/install.sh" if image else str(HERE / "install.sh")
        self.stubs = "/tmp/stubs" if image else tempfile.mkdtemp(prefix="stubs-")
        self.shell(f'mkdir -p "{self.home}" "{self.stubs}"')
        self.shell(f"printf %s {shlex.quote(SYSTEMCTL)} > {self.stubs}/systemctl && chmod +x {self.stubs}/systemctl")
        self.shell(f"printf '#!/bin/sh\\n' > {self.stubs}/xdg-open && chmod +x {self.stubs}/xdg-open")

    def close(self):
        if self.container:
            subprocess.run(["docker", "rm", "--force", self.container], check=True, stdout=subprocess.DEVNULL)
        else:
            shutil.rmtree(self.home)
            shutil.rmtree(self.stubs)

    def command(self, script, env, tty=False):
        values = {"HOME": self.home, "PATH": "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
                  "ADMINER_INSTRUMENT_RELEASES": self.releases, **env}
        values["PATH"] = f"{self.stubs}:{values['PATH']}"
        pairs = [f"{key}={value}" for key, value in values.items()]
        inner = ["env", "-i", *pairs, "sh", "-c", script]
        if self.container:
            return ["docker", "exec", *(["-it"] if tty else []), self.container, *inner]
        return inner

    def shell(self, script, env=None):
        return subprocess.run(self.command(script, env or {}), text=True, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True)

    def run(self, args="", env=None, fails=False):
        result = self.shell(f'sh "{self.script}" {args}', env)
        expect((result.returncode != 0) == fails, f"{self.label}: install.sh {args}", result.stdout)
        return result.stdout

    def answer(self, args, reply, env=None):
        import pty

        pid, terminal = pty.fork()
        if pid == 0:
            command = self.command(f'cat "{self.script}" | sh -s -- {args}', env or {}, tty=True)
            os.execvp(command[0], command)
        output, sent = b"", False
        while True:
            try:
                chunk = os.read(terminal, 1024)
            except OSError:
                break
            if not chunk:
                break
            output += chunk
            if not sent and b"[y/N]" in output:
                os.write(terminal, reply.encode() + b"\n")
                sent = True
        _, status = os.waitpid(pid, 0)
        os.close(terminal)
        expect(status == 0 and sent, f"{self.label}: install.sh {args} asks", output.decode())
        return output.decode()

    def check(self, script, message):
        result = self.shell(script)
        expect(result.returncode == 0, f"{self.label}: {message}", result.stdout)


def menu_command(line):
    text = line.removeprefix("Exec=").replace("\\\\", "\\")
    path, arguments = re.fullmatch(r'"((?:[^"\\`$]|\\.)*)"(.*)', text).groups()
    return [re.sub(r"\\(.)", r"\1", path).replace("%%", "%"), *arguments.split()]


def test_menu(machine, output):
    home, app = machine.home, f"{machine.home}/.local/bin/adminer-instrument"
    ok = functools.partial(done, machine.label)

    def paths(data):
        return f"{data}/applications/adminer-instrument.desktop", f"{data}/icons/hicolor/scalable/apps/adminer-instrument.svg"

    def has_entry(data, app=app):
        entry, icon = paths(data)
        lines = machine.shell(f'cat "{entry}"').stdout.splitlines()
        commands = [menu_command(line) for line in lines if line.startswith("Exec=")]
        expect(commands == [[app], [app, "quit"]], f"{machine.label}: the entry starts and quits the app", str(lines))
        expect("Terminal=false" in lines, f"{machine.label}: no terminal opens", str(lines))
        expect("StartupWMClass=adminer-instrument" in lines, f"{machine.label}: the window gets the icon", str(lines))
        machine.check(f'grep -q "^<svg " "{icon}" && [ "$(ls -A "{data}/applications")" = adminer-instrument.desktop ]',
                      "one entry and its icon")
        return entry

    def has_no_entry(data):
        machine.check(" && ".join(f'[ ! -e "{path}" ]' for path in paths(data)), "no entry and no icon")

    default = f"{home}/.local/share"
    expect("in your applications menu" in output, "tells about the applications menu", output)
    entry = has_entry(default)
    if not machine.container and shutil.which("desktop-file-validate"):
        machine.check(f'desktop-file-validate "{entry}"', "the entry is valid")
    machine.run()
    has_entry(default)
    machine.run("--version 0.9.0")
    has_no_entry(default)
    machine.run()
    has_entry(default)
    ok("adds the app to the applications menu")

    profiles = f"{home}/.config/adminer-instrument"
    machine.check(f'mkdir -p "{profiles}" && printf key > "{profiles}/master.key" && printf list > "{profiles}/profiles.enc"',
                  "profiles of the version before")
    machine.run("--version 1.0.0")
    entry, _ = paths(default)
    machine.check(f"""sed -i '/^StartupWMClass=/d; s/^Name=.*/Name=Old entry/' "{entry}" """, "the entry of the version before")
    machine.run()
    has_entry(default)
    machine.check(f'! grep -q "Old entry" "{entry}"', "the old entry is replaced")
    machine.check(f'[ "$(cat "{profiles}/master.key" "{profiles}/profiles.enc")" = keylist ] && rm -r "{profiles}"',
                  "an upgrade keeps the profiles and their key")
    ok("replaces the entry and keeps the profiles on an upgrade")

    data = {"XDG_DATA_HOME": f"{home}/own data"}
    machine.run(env=data)
    has_entry(f"{home}/own data")
    machine.run("--uninstall", data)
    has_no_entry(f"{home}/own data")
    has_entry(default)
    machine.run(env={"XDG_DATA_HOME": "relative"})
    log = f"{home}/runs"
    machine.run("--uninstall", {"RUN_LOG": log})
    machine.check(f'[ "$(cat "{log}")" = "ran quit" ] && rm "{log}"', "uninstall stops the running app")
    has_no_entry(default)
    ok("removes the app from the applications menu")

    odd = f'{home}/odd $HOME `x` "q" 100%'
    quoted = shlex.quote(odd)
    machine.check(f"mkdir -p {quoted}", "odd home folder")
    result = machine.shell(f'HOME={quoted} sh "{machine.script}"')
    expect(result.returncode == 0, "installs in an odd home folder", result.stdout)
    lines = machine.shell(f"cat {quoted}/.local/share/applications/adminer-instrument.desktop").stdout.splitlines()
    expect(menu_command(next(line for line in lines if line.startswith("Exec="))) == [f"{odd}/.local/bin/adminer-instrument"],
           "escapes the path of the app", str(lines))
    machine.check(f'rm -r {quoted} "{home}/own data"', "odd home folder is removed")

    machine.check(f'rm -r "{default}" && touch "{default}"', "a data folder that cannot be used")
    output = machine.run()
    expect("Could not add the app" in output, "tells that there is no entry", output)
    machine.check(f'"{app}" --version && rm "{default}"', "the app is installed without an entry")
    machine.run()
    has_entry(default)
    ok("installs also when the entry cannot be written")


def test_switch(machine):
    log = f"{machine.home}/runs"
    stop_it = "If the app is running, stop it"

    def install(args="", **env):
        output = machine.run(args, {"RUN_LOG": log, **env})
        runs = machine.shell(f'cat "{log}"; rm "{log}"').stdout.splitlines()
        return output, [line for line in runs if "is-active" not in line]

    is_linux = machine.shell("uname -s").stdout.strip() == "Linux"
    output, runs = install()
    expect(runs == ["ran restart"], f"{machine.label}: asks the running app to restart", str(runs))
    expect("running" not in output and "stop" not in output, "stays quiet when the app was not running", output)
    output, _ = install(RESTART_SAYS="Adminer Instrument 2.0.0 is running now.")
    expect("\nAdminer Instrument 2.0.0 is running now.\n" in output, "tells which version runs now", output)
    output, _ = install(RESTART_SAYS="error: the app did not answer", RESTART_EXIT="1")
    expect("the app did not answer" in output and "Could not switch the running app" in output,
           "installs and tells when the running app was not switched", output)
    output, _ = install("--version 0.9.0")
    expect(stop_it in output, "tells how to switch to a version without restart", output)
    if is_linux:
        for version in ["", "--version 0.9.0"]:
            output, runs = install(version, SERVICE="active")
            expect(runs == ["systemctl --user restart adminer-instrument"], "restarts the service only", str(runs))
            expect("Restarted the service" in output and stop_it not in output, "tells about the service", output)
        output, runs = install(SERVICE="broken")
        expect("Could not restart the service" in output and "Restarted" not in output,
               "tells when the service was not restarted", output)
    machine.run()
    done(machine.label, "switches the running app or its service")


class OldApp:
    def __init__(self, folder):
        import fcntl

        folder.mkdir(parents=True, exist_ok=True)
        self.wishes = []
        self.lock = open(folder / "running.lock", "w")
        fcntl.flock(self.lock, fcntl.LOCK_EX)
        self.listener = socket.create_server(("127.0.0.1", 0))
        (folder / "running").write_text(f"{self.listener.getsockname()[1]} secret")
        self.thread = threading.Thread(target=self.answer, daemon=True)
        self.thread.start()

    def answer(self):
        while "quit" not in self.wishes:
            stream, _ = self.listener.accept()
            with stream:
                self.wishes.append(stream.makefile().readline().split()[1])
        self.listener.close()
        self.lock.close()


def test_restart(binary):
    version = subprocess.check_output([str(binary), "--version"], text=True).split()[1]
    newer = re.sub(r"\d", "9", version)
    ok = functools.partial(done, "real app")

    with tempfile.TemporaryDirectory() as root:
        data = binary.read_bytes()
        for folder, content in [("latest/download", data.replace(version.encode(), newer.encode())),
                                (f"download/v{version}", data)]:
            publish(Path(root) / folder, dict.fromkeys(UNIX_FILES, content))
        machine = Unix(serve(root))
        try:
            run_restart(machine, root, version, newer, ok)
        finally:
            machine.close()


def run_restart(machine, releases, version, newer, ok):
    app = f"{machine.home}/.local/bin/adminer-instrument"
    config = Path(machine.home) / ".config" / "adminer-instrument"
    log = Path(machine.home) / "log"
    started = []

    def start(options, **env):
        with log.open("w") as output:
            process = subprocess.Popen(machine.command(f'exec "{app}" {options}', env), stdin=subprocess.DEVNULL,
                                       stdout=output, stderr=output, start_new_session=True)
        started.append(process)
        wait_for(lambda: "Press Ctrl+C" in log.read_text(), "the app starts", log)
        port, token = re.search(r":(\d+)/#token=(\S+)", log.read_text()).groups()
        return process, int(port), token

    def ask(port, token, path="profiles"):
        request = urllib.request.Request(f"http://127.0.0.1:{port}/api/{path}", headers={"Authorization": f"Bearer {token}"})
        with urllib.request.urlopen(request, timeout=10) as response:
            return response.status

    def running_version():
        port, secret = (config / "running").read_text().split()
        with socket.create_connection(("127.0.0.1", int(port)), timeout=10) as stream:
            stream.sendall(f"{secret} version\n".encode())
            return stream.makefile().read()

    def start_upload(port, token):
        upload = socket.create_connection(("127.0.0.1", port), timeout=10)
        upload.sendall(f"POST /api/profiles HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n"
                       "Content-Type: application/json\r\nContent-Length: 2\r\n\r\n{".encode())
        time.sleep(0.5)

        def finish():
            with upload:
                upload.sendall(b"}")
                expect(upload.recv(100).startswith(b"HTTP/1.1 4"), "the request that was running gets its answer")

        return finish

    def starts():
        return log.read_text().count("Press Ctrl+C")

    def quit_app(process):
        machine.check(f'"{app}" quit', "quit")
        expect(process.wait(10) == 0, "the app stops", log.read_text())

    def installs(args, *texts):
        output = machine.run(args)
        expect(all(text in output for text in texts), f"install.sh {args} tells {texts}", output)
        return output

    older = f"--version {version}"
    try:
        output = installs(older)
        expect("running" not in output and not config.exists(), "nothing is started or told", output)
        machine.check(f'"{app}" restart | grep -qx "Adminer Instrument is not running."', "restart without an app")
        ok("nothing runs, nothing is started")

        process, port, token = start("--port 0 --no-open")
        idle = socket.create_connection(("127.0.0.1", port))
        expect(running_version() == version, "the old version runs")
        installs("", f"Adminer Instrument {newer} is running now.")
        idle.close()
        expect(process.poll() is None and running_version() == newer, "the same process runs the new version")
        expect(ask(port, token) == 200, "the port and the token are the same")
        expect(token not in machine.shell(f"tr '\\0' ' ' < /proc/{process.pid}/cmdline").stdout, "no token in the command line")
        installs(older, f"Adminer Instrument {version} is running now.")
        expect(process.poll() is None and running_version() == version and ask(port, token) == 200,
               "a second switch works, also to an older version")
        quit_app(process)
        ok("switches the running app and keeps its process, port and token")

        secret, given = "a-long-access-password", "t" * 40
        folder = Path(machine.home) / "files"
        folder.mkdir()
        options = f'--no-open --port 0 --listen 127.0.0.2 --host-name db.example.com --sqlite-folder "{folder}"'
        process, port, token = start(options, ADMINER_INSTRUMENT_PASSWORD=secret, ADMINER_INSTRUMENT_TOKEN=given)
        before = Path(f"/proc/{process.pid}/cmdline").read_bytes().split(b"\0")[1:]
        installs("", f"Adminer Instrument {newer} is running now.")
        expect(Path(f"/proc/{process.pid}/cmdline").read_bytes().split(b"\0")[1:] == before, "the options are the same")
        text = log.read_text()
        expect(token == given and text.count(f"http://127.0.0.2:{port}/#token={given}") == 2, "the given token stays", text)
        expect(text.count("Names accepted: db.example.com") == 2 and secret not in text, "the options stay", text)
        body = json.dumps({"password": secret}).encode()
        request = urllib.request.Request(f"http://127.0.0.2:{port}/api/session/password", body,
                                         {"Content-Type": "application/json", "Host": f"db.example.com:{port}"})
        with urllib.request.urlopen(request, timeout=10) as response:
            expect(response.status == 200, "the access password stays")
        quit_app(process)
        ok("keeps the options, the given token and the access password")

        installs(older)
        process, port, token = start("--port 0 --no-open")
        machine.check(f'cp "{app}" "{machine.home}/copy"', "a copy of the old version")
        machine.check(f'cp "{releases}/latest/download/{UNIX_FILES[0]}" "{app}.new" && chmod +x "{app}.new"', "the new file")
        plain = f'"$FILE" | grep -q "already running at http://127.0.0.1:{port}/"'
        machine.check(f'FILE="{app}.new"; {plain}', "a plain start opens the running app")
        expect(running_version() == version and starts() == 1, "a start from another file restarts nothing", log.read_text())
        machine.check(f'mv "{app}.new" "{app}"; FILE="{app}"; {plain}', "a plain start of the replaced file opens the app")
        expect(running_version() == newer and starts() == 2, "the replaced file is used", log.read_text())
        machine.check(f'FILE="{machine.home}/copy"; {plain}', "a copy opens the running app")
        expect(running_version() == newer and starts() == 2, "an older copy restarts nothing", log.read_text())
        expect(process.poll() is None and ask(port, token) == 200, "the same process, port and token")
        quit_app(process)
        installs(older)
        ok("a plain start restarts only an app whose own file was replaced")

        process, port, token = start("--port 0 --no-open")
        finish = start_upload(port, token)
        installs("", "is still working")
        expect(process.poll() is None, "an app that is working is not stopped")
        finish()
        wait_for(lambda: starts() == 2, "the app changes when its work is done", log)
        expect(running_version() == newer and ask(port, token) == 200, "the new version runs on the same port")
        quit_app(process)
        ok("lets the running app finish its work first")

        installs(older)
        for restarts in [0, 1]:
            process, port, token = start("--port 0 --no-open")
            for _ in range(restarts):
                machine.check(f'"{app}" restart', "restart")
            finish = start_upload(port, token)
            process.send_signal(signal.SIGTERM)
            time.sleep(0.5)
            expect(process.poll() is None, "SIGTERM does not cut off a running request", log.read_text())
            finish()
            expect(process.wait(10) == 0 and starts() == 1 + restarts, "SIGTERM stops the app", log.read_text())
        process, port, token = start("--port 0 --no-open")
        finish = start_upload(port, token)
        installs("", "is still working")
        process.send_signal(signal.SIGTERM)
        time.sleep(0.5)
        finish()
        expect(process.wait(10) == 0 and starts() == 1, "SIGTERM cancels a restart that waits", log.read_text())
        ok("SIGTERM finishes running requests, then stops the app")

        old_app = OldApp(config)
        output = installs("", f"Adminer Instrument {newer} is running now", "could not hand over its options", "ssh -L")
        expect(old_app.wishes[-1] == "quit" and running_version() == newer, "the old app is replaced", str(old_app.wishes))
        code = re.search(r"http://127\.0\.0\.1:\d+/#code=\w+", output)
        expect(code, "tells how to open the app", output)
        machine.check(f'"{app}" quit', "quit")
        ok("replaces an app that is too old for restart")
    finally:
        for process in started:
            if process.poll() is None:
                process.kill()


def wait_for(is_true, message, log):
    for _ in range(100):
        if is_true():
            return
        time.sleep(0.1)
    sys.exit(f"FAILED: {message}\n{log.read_text()}")


def test_unix(machine):
    home, app = machine.home, f"{machine.home}/.local/bin/adminer-instrument"
    ok = functools.partial(done, machine.label)

    def is_version(version):
        machine.check(f'[ "$("{app}" --version)" = "adminer-instrument {version}" ]', f"{version} is installed")
        machine.check(f'[ "$(ls -A "{home}/.local/bin")" = adminer-instrument ]', "no temporary file is left")

    output = machine.run()
    is_version("2.0.0")
    expect("is not in your PATH" in output, "tells that the folder is not in PATH", output)
    expect("not in your PATH" not in machine.run(env={"PATH": f"{home}/.local/bin:/usr/bin:/bin:/usr/sbin"}),
           "stays quiet when the folder is in PATH")
    machine.check(f'[ "$(ls -A "{home}")" = .local ]', "no shell startup file is written")
    ok("installs the latest version")

    is_mac = machine.shell("uname -s").stdout.strip() == "Darwin"
    if is_mac:
        machine.check(f'[ ! -e "{home}/.local/share" ]', "no menu entry on macOS")
    else:
        test_menu(machine, output)

    result = machine.shell(f'cat "{machine.script}" | sh -s -- --version v1.0.0')
    expect(result.returncode == 0, "installs through a pipe", result.stdout)
    is_version("1.0.0")
    machine.run()
    is_version("2.0.0")
    ok("installs a chosen version and upgrades")
    test_switch(machine)

    for version, text in [("3.0.0-wrong-sum", "checksum"), ("3.0.0-not-listed", "does not list"),
                          ("3.0.0-broken", "does not run"), ("8.8.8", "could not download"), ("../1", "not a version")]:
        output = machine.run(f"--version {version}", fails=True)
        expect(text in output, f"explains {version}", output)
        is_version("2.0.0")
    for arguments in ["--purge", "--version", "--wrong", "--uninstall --version 1.0.0"]:
        machine.run(arguments, fails=True)
    is_version("2.0.0")
    ok("keeps the installed version when something is wrong")

    def pretend(processor):
        machine.check(f'mkdir -p "{home}/fake" && printf \'#!/bin/sh\\n[ "$1" = -s ] && echo Linux || echo {processor}\\n\''
                      f' > "{home}/fake/uname" && chmod +x "{home}/fake/uname"', "fake uname")
        return {"PATH": f"{home}/fake:/usr/bin:/bin:/usr/sbin"}

    for processor, file in [("x86_64", "linux-x86_64"), ("aarch64", "linux-aarch64"), ("arm64", "linux-aarch64")]:
        output = machine.run(env=pretend(processor))
        expect(f"latest/download/adminer-instrument-{file}\n" in output, f"picks the file for {processor}", output)
    ok("picks the file for the processor")
    output = machine.run(env=pretend("riscv64"), fails=True)
    expect("no build for Linux riscv64" in output, "refuses another machine", output)
    ok("refuses a machine without a build")

    default = f"{home}/Library/Application Support" if is_mac else f"{home}/.config"
    places = [(f"{default}/adminer-instrument", {}), (f"{home}/own place", {"ADMINER_INSTRUMENT_HOME": f"{home}/own place"})]
    if not is_mac:
        places.append((f"{home}/xdg/adminer-instrument", {"XDG_CONFIG_HOME": f"{home}/xdg"}))
    for place, env in places:
        files = " ".join(PROFILE_FILES)
        machine.check(f'mkdir -p "{place}" && cd "{place}" && touch {files} mine', "profiles")
        kept = f'cd "{place}" && ls {files} window/Default/Preferences'
        machine.check(f'mkdir -p "{place}/window/Default" && touch "{place}/window/Default/Preferences"', "window")
        machine.run(env=env)
        machine.run("--uninstall", env)
        machine.check(f'[ ! -e "{app}" ]', "the app is removed")
        machine.check(kept, "uninstall keeps the profiles")
        machine.run("--uninstall --purge", env, fails=True)
        machine.check(kept, "purge without a terminal keeps the profiles")
        for reply in ["", "n"]:
            machine.answer("--uninstall --purge", reply, env)
            machine.check(kept, "purge keeps the profiles unless the answer is yes")
        machine.answer("--uninstall --purge", "y", env)
        machine.check(f'[ "$(ls -A "{place}")" = mine ]', "purge deletes only the files of the app")
        machine.check(f'rm "{place}/mine" && touch "{place}/master.key"', "only the key is left")
        machine.answer("--uninstall --purge", "yes", env)
        machine.check(f'[ ! -e "{place}" ]', "purge deletes the empty folder")
        other = f"{home}/elsewhere"
        machine.check(f'mkdir -p "{place}" "{other}" && touch "{other}/file" "{place}/master.key" && ln -s "{other}" "{place}/window"',
                      "a linked window folder")
        machine.answer("--uninstall --purge", "y", env)
        machine.check(f'[ -L "{place}/window" ] && [ -f "{other}/file" ] && rm -r "{place}" "{other}"',
                      "purge does not follow a link")
    ok("uninstalls, and deletes the profiles only after a yes")


def test_windows(served, releases, shell, binary):
    root = Path(tempfile.mkdtemp(prefix="home dir "))
    env = {**os.environ, "ADMINER_INSTRUMENT_RELEASES": releases, "LOCALAPPDATA": str(root / "local"),
           "APPDATA": str(root / "roaming"), "OS": "Windows_NT", "PROCESSOR_ARCHITECTURE": "AMD64"}
    env.pop("PROCESSOR_ARCHITEW6432", None)
    env.pop("ADMINER_INSTRUMENT_HOME", None)
    folder = root / "local" / "Programs" / "adminer-instrument"
    app = folder / "adminer-instrument.exe"
    profiles = root / "roaming" / "adminer-instrument"
    ok = functools.partial(done, shell)

    def run(args="", reply="", fails=False, **extra):
        command = f"& ([scriptblock]::Create((Get-Content -Raw -LiteralPath '{HERE / 'install.ps1'}'))) {args}"
        result = subprocess.run([shell, "-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", command],
                                env={**env, **extra}, input=reply, text=True,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        expect((result.returncode != 0) == fails, f"install.ps1 {args}", result.stdout)
        return " ".join(result.stdout.split())

    def published(path):
        return hashlib.sha256((served / path / WINDOWS_FILE).read_bytes()).hexdigest()

    def is_installed(path):
        expect(hashlib.sha256(app.read_bytes()).hexdigest() == published(path), f"{path} is installed")
        expect([entry.name for entry in folder.iterdir()] == [app.name], "no temporary file is left",
               str(list(folder.iterdir())))

    output = run()
    is_installed("latest/download")
    expect("is not in your PATH" in output, "tells that the folder is not in PATH", output)
    ok("installs the latest version")

    shortcut = root / "roaming" / "Microsoft" / "Windows" / "Start Menu" / "Programs" / "Adminer Instrument.lnk"
    if os.name == "nt":
        expect("in your Start menu" in output, "tells about the Start menu", output)
        script = "(New-Object -ComObject WScript.Shell).CreateShortcut($env:SHORTCUT).TargetPath"
        target = subprocess.check_output([shell, "-NoProfile", "-Command", script],
                                         env={**env, "SHORTCUT": str(shortcut)}, text=True).strip()
        expect(shortcut.exists() and os.path.samefile(target, app), "the shortcut starts the app", target)
        ok("adds the app to the Start menu")
    run("-Version v1.0.0")
    is_installed("download/v1.0.0")
    run()
    is_installed("latest/download")
    ok("installs a chosen version and upgrades")

    for version, text in [("3.0.0-wrong-sum", "checksum"), ("3.0.0-not-listed", "does not list"),
                          ("3.0.0-broken", None), ("8.8.8", None), ("../1", "not a version")]:
        output = run(f"-Version {version}", fails=True)
        expect(text is None or text in output, f"explains {version}", output)
        is_installed("latest/download")
    run("-Purge", fails=True)
    expect("not Windows x64" in run(fails=True, PROCESSOR_ARCHITECTURE="ARM64"), "refuses another machine")
    is_installed("latest/download")
    ok("keeps the installed version when something is wrong")

    if binary:
        home = {"ADMINER_INSTRUMENT_HOME": str(root / "switched")}
        log = root / "log"

        def starts():
            return re.findall(r"http://127\.0\.0\.1:(\d+)/#token=(\w+)", log.read_text())

        with log.open("w") as output:
            running = subprocess.Popen([str(app), "--port", "0", "--no-open"], stdout=output, env={**env, **home})
        wait_for(starts, "the app starts", log)
        output = run("-Version 1.0.0", **home)
        expect("is running now" in output, "tells which version runs now", output)
        expect(running.wait(10) == 0, "the old process ends")
        expect(len(starts()) == 2 and len(set(starts())) == 1, "the port and the token stay", log.read_text())
        is_installed("download/v1.0.0")
        subprocess.run([str(app), "quit"], env={**env, **home}, check=True)
        expect("is running now" not in run(**home), "stays quiet when the app was not running")
        ok("switches the running app and keeps its port and token")

        with socket.socket() as probe:
            probe.bind(("127.0.0.1", 0))
            port = str(probe.getsockname()[1])
        running = subprocess.Popen([str(app), "--port", port, "--no-open"], stdout=subprocess.DEVNULL,
                                   env={**env, "ADMINER_INSTRUMENT_HOME": str(root / "running")})
        time.sleep(2)
        run("-Version 1.0.0")
        expect(running.poll() is None, "the running app keeps running")
        expect(hashlib.sha256(app.read_bytes()).hexdigest() == published("download/v1.0.0"), "upgrades a running app")
        running.kill()
        running.wait()
        run()
        is_installed("latest/download")
        ok("upgrades while the app is running")

        home = {"ADMINER_INSTRUMENT_HOME": str(root / "running")}
        running = subprocess.Popen([str(app), "--port", port, "--no-open"], stdout=subprocess.DEVNULL, env={**env, **home})
        time.sleep(2)
        run("-Uninstall", **home)
        expect(running.wait(10) == 0 and not app.exists(), "uninstall stops the running app")
        run()
        ok("uninstalls while the app is running")

    profiles.mkdir(parents=True, exist_ok=True)
    names = PROFILE_FILES
    for name in [*names, "mine"]:
        (profiles / name).touch()
    settings = profiles / "window" / "Default" / "Preferences"
    settings.parent.mkdir(parents=True)
    settings.touch()

    def has_profiles():
        expect(all((profiles / name).exists() for name in names) and settings.exists(), "keeps the profiles")

    run("-Uninstall")
    expect(not folder.exists() and not shortcut.exists(), "the app and its shortcut are removed")
    has_profiles()
    for reply in ["\n", "n\n"]:
        run("-Uninstall -Purge", reply)
        has_profiles()
    run("-Uninstall -Purge", "y\n")
    expect([entry.name for entry in profiles.iterdir()] == ["mine"], "purge deletes only the files of the app")
    (profiles / "mine").unlink()
    (profiles / "master.key").touch()
    run("-Uninstall -Purge", "yes\n")
    expect(not profiles.exists(), "purge deletes the empty folder")
    shutil.rmtree(root)
    ok("uninstalls, and deletes the profiles only after a yes")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="Test install.sh and install.ps1 with releases served from this machine")
    parser.add_argument("--image", action="append", default=[], help="test install.sh in this Docker image, repeatable")
    parser.add_argument("--powershell", help="test install.ps1 with this shell: powershell or pwsh")
    parser.add_argument("--binary", type=Path, help="a real build: needed to test install.ps1 on Windows, "
                        "and on Linux it tests that a running app is switched")
    options = parser.parse_args()

    if options.binary and not options.powershell:
        test_restart(options.binary)
    with tempfile.TemporaryDirectory() as releases_root:
        make_releases(Path(releases_root), options.binary)
        url = serve(releases_root)
        if options.powershell:
            test_windows(Path(releases_root), url, options.powershell, options.binary)
        for image in options.image or ([] if options.powershell else [None]):
            machine = Unix(url, image)
            try:
                test_unix(machine)
            finally:
                machine.close()
