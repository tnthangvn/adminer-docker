#!/usr/bin/env python3
import argparse
import functools
import hashlib
import http.server
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
UNIX_FILES = ["adminer-instrument-linux-x86_64", "adminer-instrument-linux-aarch64", "adminer-instrument-macos-aarch64"]
WINDOWS_FILE = "adminer-instrument-windows-x86_64.exe"
SCRIPT = '#!/bin/sh\n[ "$1" = --version ] && echo "adminer-instrument {}"\n'


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_):
        pass


def make_releases(root, binary):
    def release(folder, version, *, sums=None, content=None):
        target = root / folder
        target.mkdir(parents=True)
        lines = []
        for name in [*UNIX_FILES, WINDOWS_FILE]:
            data = content or SCRIPT.format(version).encode()
            if binary and name == WINDOWS_FILE and content is None:
                data = binary.read_bytes() + version.encode()
            (target / name).write_bytes(data)
            lines.append(f"{hashlib.sha256(data).hexdigest()}  {name}\n")
        (target / "SHA256SUMS.txt").write_text("".join(lines) if sums is None else sums, newline="\n")

    release("latest/download", "2.0.0")
    release("download/v1.0.0", "1.0.0")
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
        self.shell(f'mkdir -p "{self.home}"')

    def close(self):
        if self.container:
            subprocess.run(["docker", "rm", "--force", self.container], check=True, stdout=subprocess.DEVNULL)
        else:
            shutil.rmtree(self.home)

    def command(self, script, env, tty=False):
        values = {"HOME": self.home, "PATH": "/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
                  "ADMINER_INSTRUMENT_RELEASES": self.releases, **env}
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

    result = machine.shell(f'cat "{machine.script}" | sh -s -- --version v1.0.0')
    expect(result.returncode == 0, "installs through a pipe", result.stdout)
    is_version("1.0.0")
    machine.run()
    is_version("2.0.0")
    ok("installs a chosen version and upgrades")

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

    is_mac = machine.shell("uname -s").stdout.strip() == "Darwin"
    default = f"{home}/Library/Application Support" if is_mac else f"{home}/.config"
    places = [(f"{default}/adminer-instrument", {}), (f"{home}/own place", {"ADMINER_INSTRUMENT_HOME": f"{home}/own place"})]
    if not is_mac:
        places.append((f"{home}/xdg/adminer-instrument", {"XDG_CONFIG_HOME": f"{home}/xdg"}))
    for place, env in places:
        files = "master.key profiles.enc profiles.enc.unreadable-1 store.lock"
        machine.check(f'mkdir -p "{place}" && cd "{place}" && touch {files} mine', "profiles")
        kept = f'cd "{place}" && ls {files}'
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

    profiles.mkdir(parents=True)
    names = ["master.key", "profiles.enc", "profiles.enc.unreadable-1", "store.lock"]
    for name in [*names, "mine"]:
        (profiles / name).touch()

    def has_profiles():
        expect(all((profiles / name).exists() for name in names), "keeps the profiles")

    run("-Uninstall")
    expect(not folder.exists(), "the app is removed")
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
    parser.add_argument("--binary", type=Path, help="a real Windows build, needed to test install.ps1 on Windows")
    options = parser.parse_args()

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
