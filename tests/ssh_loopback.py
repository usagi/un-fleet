"""Opt-in Linux SSH smoke test. Run as an ordinary user with OpenSSH installed."""
import getpass
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time


def run(*args, cwd=None, expected=0):
    result = subprocess.run(args, cwd=cwd, capture_output=True, text=True, errors="replace", timeout=25)
    if result.returncode != expected:
        raise RuntimeError(f"{args[0]} exited {result.returncode}\n{result.stdout}\n{result.stderr}")
    return result.stdout


def exercise(root, binary, config, remote, windows):
    rules = root / "rules"
    rules.mkdir()
    (rules / "tool.toml").write_text("[tool]\nchannel = 'v2'\n")
    project = remote.relative_to(Path.home()).as_posix()
    inventory = f"""schema=1
root="."
standards="rules"
checks=[["git","rev-parse","--show-toplevel"]]
[[files]]
name="tool.toml"
key="tool.channel"
[[projects]]
name="remote"
ssh="testbox"
path="{project}"
branch="main"
enabled=true
require_lf=true
"""
    (root / "fleet.toml").write_text(inventory)

    def fleet(*args, expected=0):
        return run(binary, "--ssh-config", local_path(config, windows), *args, cwd=root, expected=expected)

    file = remote / "tool.toml"
    old = "[tool]\nchannel = 'v1' # keep\nlocal = true\n"
    file.write_text(old)
    run("git", "init", "-b", "main", cwd=remote)
    (remote / ".gitattributes").write_text("*.toml text eol=crlf\n")
    run("git", "add", "tool.toml", cwd=remote)
    assert "LF issue" in fleet("doctor", expected=1)
    assert "blocked" in fleet("sync", "--apply", expected=1)
    assert file.read_text() == old
    (remote / ".gitattributes").write_text("*.toml text eol=lf\n")
    run("git", "add", ".gitattributes", cwd=remote)
    assert "prerequisites satisfied" in fleet("doctor")
    run("git", "-c", "user.name=Example", "-c", "user.email=test@example.invalid",
        "-c", "commit.gpgSign=false", "-c", "core.hooksPath=/dev/null",
        "commit", "-m", "initial", cwd=remote)
    assert "drift=1" in fleet("status", expected=1)
    assert "ready" in fleet("sync", expected=1)
    assert file.read_text() == old
    run("git", "checkout", "-b", "other", cwd=remote)
    fleet("sync", "--apply", expected=2)
    run("git", "checkout", "main", cwd=remote)
    file.write_text(old + "# in progress\n")
    fleet("sync", "--apply", expected=2)
    assert "in progress" in file.read_text()
    file.write_text(old)
    assert "verified" in fleet("sync", "--apply")
    assert file.read_text() == old.replace("'v1'", '"v2"')
    assert "aligned" in fleet("sync", "--apply")
    assert str(remote) in fleet("check")
    assert "aligned" in fleet("status")
    config.write_text(config.read_text().replace(local_path(root / "known", windows), "none"))
    fleet("status", expected=2)
    print("SSH loopback passed")


def local_path(path, windows):
    if windows:
        return run("wslpath", "-m", path).strip()
    return str(path)


def main():
    if os.getuid() == 0 or not __debug__:
        raise RuntimeError("Run without root or -O")
    binary = Path(sys.argv[1]).resolve(strict=True)
    windows = len(sys.argv) == 3
    client = Path(sys.argv[2]).resolve(strict=True) if windows else binary
    with (tempfile.TemporaryDirectory(dir=Path.home(), prefix="fleet-test-") as work,
          tempfile.TemporaryDirectory(dir=client.parent, prefix="fleet-client-") if windows
          else tempfile.TemporaryDirectory() as local):
        root = Path(local)
        if windows:
            account = run("whoami.exe").strip()
            run("icacls.exe", local_path(root, True), "/inheritance:r", "/grant:r",
                account + ":(OI)(CI)F")
        remote = Path(work) / "demo project"
        remote.mkdir()
        for path in [Path(work) / "host", root / "client"]:
            run("ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", path)
        (Path(work) / "authorized").write_bytes((root / "client.pub").read_bytes())
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        server = root / "sshd_config"
        server.write_text(f"""ListenAddress 127.0.0.1
Port {port}
LogLevel ERROR
HostKey "{work}/host"
PidFile "{root}/pid"
AuthorizedKeysFile "{work}/authorized"
AllowUsers {getpass.getuser()}
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
DisableForwarding yes
SetEnv PATH={binary.parent}:/usr/bin:/bin
""")
        (root / "known").write_text(f"[127.0.0.1]:{port} " + (Path(work) / "host.pub").read_text())
        config = root / "ssh_config"
        config.write_text(f"""Host testbox
  HostName 127.0.0.1
  Port {port}
  User {getpass.getuser()}
  IdentitiesOnly yes
  IdentityAgent none
  IdentityFile "{local_path(root, windows)}/client"
  UserKnownHostsFile "{local_path(root, windows)}/known"
  GlobalKnownHostsFile none
  UpdateHostKeys no
""")
        with subprocess.Popen(["/usr/sbin/sshd", "-D", "-e", "-f", server]) as sshd:
            try:
                for _ in range(100):
                    if sshd.poll() is not None:
                        raise RuntimeError("sshd startup failed")
                    if (root / "pid").exists():
                        break
                    time.sleep(0.03)
                if windows:
                    time.sleep(2)  # WSL localhost forwarding
                exercise(root, client, config, remote, windows)
            finally:
                sshd.terminate()
                sshd.wait(timeout=5)


if __name__ == "__main__":
    main()
