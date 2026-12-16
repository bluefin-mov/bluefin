#!/usr/bin/env python3
"""Test desktop lifecycle with Ferrofin and a disposable user profile."""

import argparse
import http.client
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
from tempfile import TemporaryDirectory
import time
from urllib.parse import urlsplit
import uuid


def owner_ui(stage):
    """Forward just the GPUI handshake, without libtest's headings."""
    test = os.environ["QA_OWNER_TEST"]
    assert set(k for k in os.environ if k.startswith("BLUEFIN_")) == {
        "BLUEFIN_LOCAL_PROFILE", "BLUEFIN_LOCAL_URL",
    }
    assert not any(k.startswith("FERROFIN_") for k in os.environ)
    key = Path(os.environ["BLUEFIN_LOCAL_PROFILE"]) / "local-owner.key"
    assert key.stat().st_mode & 0o777 == 0o600 and key.stat().st_nlink == 1
    assert key.read_bytes()[32:].decode() not in repr(os.environ)
    with subprocess.Popen(
        [test, "--ignored", "--exact", "local_owner::tests::launcher_owner", "--nocapture"],
        env={**os.environ, "QA_OWNER_STAGE": stage}, stdout=subprocess.PIPE,
    ) as child:
        announced = False
        for line in child.stdout:
            _, marker, value = line.partition(b"BLUEFIN-DEVICE ")
            if marker:
                assert not announced
                print("BLUEFIN-DEVICE", uuid.UUID(value.strip().decode()), flush=True)
                announced = True
        assert announced and child.wait() == 0


def owner_smoke(bundle, base, env, test):
    for first in ("create", "interrupt"):
        home = base / first
        home.mkdir(mode=0o700)
        isolated = {**env, "HOME": str(home), "XDG_DATA_HOME": str(home / "data"),
                    "QA_OWNER_TEST": str(test.resolve()),
                    "LD_LIBRARY_PATH": os.getenv("LD_LIBRARY_PATH", "")}
        profile = (home / "Library/Application Support" if sys.platform == "darwin"
                   else home / "data") / "Bluefin/Ferrofin"
        original = None
        for stage in (first, "reopen"):
            result = subprocess.run([bundle / "bluefin", stage], env=isolated, cwd=home,
                                    capture_output=True, timeout=50)
            if result.returncode:
                sys.stderr.buffer.write(result.stderr)
                raise AssertionError(f"owner {stage} exited {result.returncode}")
            key = (profile / "local-owner.key").read_bytes()
            assert len(key) == 96 and (original is None or original == key)
            original = key
            assert key[32:] not in result.stderr + result.stdout
            assert all(key[32:] not in file.read_bytes() for file in (profile / "log").glob("*.log"))
        assert (home / "owner-id").exists()
        print(f"local owner {first} and reopen passed")


def ui(mode):
    if "QA_OWNER_TEST" in os.environ:
        return owner_ui(mode)
    url = urlsplit(os.environ["BLUEFIN_LOCAL_URL"])
    assert url.geturl() == f"http://127.0.0.1:{url.port}" and url.port
    assert not any(k.startswith("FERROFIN_") for k in os.environ)
    assert [k for k in os.environ if k.startswith("BLUEFIN_")] == ["BLUEFIN_LOCAL_URL"]
    home = Path.home()
    (home / "port").write_text(str(url.port))
    (home / "pid").write_text(str(os.getpid()))
    device = str(uuid.uuid4())
    (home / "device").write_text(device)
    auth = f'MediaBrowser Client="Bluefin Universal", Device="Desktop", DeviceId="{device}", Version="1"'
    token = ""

    def request(path, data=None, status=200, **headers):
        conn = http.client.HTTPConnection("127.0.0.1", url.port, timeout=10)
        options = {"Authorization": auth + token, "Content-Type": "application/json"}
        options.update(headers)
        conn.request("GET" if data is None else "POST", "/" + path,
                     None if data is None else json.dumps(data), options)
        response = conn.getresponse()
        body = response.read()
        conn.close()
        assert response.status == status, (path, response.status, status)
        return json.loads(body) if body and status == 200 else None

    public = "System/Info/Public"
    request(public, status=403)
    if mode == "bad-handshake":
        print("wrong version", flush=True)
        time.sleep(60)
        raise AssertionError("incompatible child survived")
    print("BLUEFIN-DEVICE " + device, flush=True)
    request(public, status=403, Origin="https://other.example")
    request(public, status=403, Host="other.example")
    if mode == "setup":
        request(public, status=403, Authorization="")
        request("Startup/User", status=403, Authorization=auth.replace(device, str(uuid.uuid4())))
        request("Users/AuthenticateByName", {}, status=403, Authorization="")
        info = request(public)
        assert not info["StartupWizardCompleted"]
        (home / "id").write_text(info["Id"])
        request("Startup/User")
        request("Startup/User", {"Name": "test-admin", "Password": "test-pass"}, 204)
    else:
        assert request(public)["Id"] == (home / "id").read_text()

    login = request("Users/AuthenticateByName", {"Username": "test-admin", "Pw": "test-pass"})
    token = f', Token="{login["AccessToken"]}"'
    assert request("Users/Me")["Policy"]["IsAdministrator"]
    if mode == "setup":
        request("Startup/RemoteAccess", {
            "EnableRemoteAccess": False, "EnableAutomaticPortMapping": False,
        }, 204)
        request("Startup/Complete", {}, 204)
        duplicate = subprocess.run([Path(__file__).with_name("bluefin")], capture_output=True, timeout=8)
        assert duplicate.returncode and b"already in use" in duplicate.stderr
        request("System/Restart", {}, 204)
        for _ in range(100):
            try:
                if not request("System/Info")["IsShuttingDown"]:
                    break
            except (OSError, AssertionError, http.client.HTTPException):
                pass
            time.sleep(0.1)
        else:
            raise AssertionError("restart timed out")
    assert request(public)["StartupWizardCompleted"]
    assert request("System/Info")["Id"] == (home / "id").read_text()
    assert isinstance(request("System/Configuration"), dict)
    assert isinstance(request("Library/VirtualFolders"), list)
    (home / mode).touch()
    if mode == "shutdown":
        request("System/Shutdown", {}, 204)
        time.sleep(60)
        raise AssertionError("UI outlived server")


def native_linux(bundle, home, env, gpui):
    """Prove the actual GPUI pipe handshake, listener scope and signal cleanup."""
    shutil.copy2(gpui, bundle / "bluefin-gpui")
    env.update(XDG_RUNTIME_DIR=str(home), LD_LIBRARY_PATH=os.getenv("LD_LIBRARY_PATH", ""))
    log = home / "native.log"
    with log.open("w") as output:
        process = subprocess.Popen([bundle / "bluefin", "--television"], env=env,
                                   cwd=home, stdout=output)
        proc = Path("/proc") / str(process.pid)
        try:
            for _ in range(300):
                assert process.poll() is None, "desktop exited during launch"
                # Ignore every socket outside this one launcher's process.
                owned = set()
                for link in (proc / "fd").iterdir():
                    try:
                        owned.add(os.readlink(link))
                    except FileNotFoundError:
                        pass
                bound = []
                for kind in ("tcp", "tcp6", "udp", "udp6"):
                    table = proc / "net" / kind
                    if not table.exists():
                        continue
                    for row in table.read_text().splitlines()[1:]:
                        fields = row.split()
                        if f"socket:[{fields[9]}]" in owned and (kind.startswith("udp") or fields[3] == "0A"):
                            bound.append((kind, fields[1]))
                if bound:
                    assert len(bound) == 1 and bound[0][0] == "tcp" and bound[0][1].startswith("0100007F:")
                    port = int(bound[0][1].split(":")[1], 16)
                    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=4)
                    try:
                        conn.request("GET", "/System/Info/Public")
                        response = conn.getresponse()
                        if response.status == 200:
                            assert json.loads(response.read())["Id"] == (home / "id").read_text()
                            break
                    except (OSError, http.client.HTTPException):
                        pass
                    finally:
                        conn.close()
                time.sleep(0.1)
            else:
                raise AssertionError("desktop launch timed out")
            pids = {pid for task in (proc / "task").glob("*/children") for pid in task.read_text().split()}
            ui_pid = next(pid for pid in pids if Path(f"/proc/{pid}/exe").resolve() == bundle / "bluefin-gpui")
        finally:
            process.terminate()
            try:
                process.wait(timeout=40)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()
                raise
    assert process.returncode == 0 and not Path(f"/proc/{ui_pid}").exists()
    assert '"reason":"sigterm"' in log.read_text()
    print("native headless GPUI and SIGTERM passed")


def smoke(runtime, gpui, owner_test):
    with TemporaryDirectory(prefix="bluefin-runtime-") as temp:
        base = Path(temp)
        home = base / "home"
        home.mkdir(mode=0o700)
        profile = (home / "Library/Application Support" if sys.platform == "darwin"
                   else home / "data") / "Bluefin/Ferrofin"
        profile.mkdir(parents=True, mode=0o700)
        (profile / "config.toml").write_text('bind_addr="0.0.0.0"\nport=8096\nbase_url="/other"\n')
        bundle = base / "Bluefin"
        subprocess.run([sys.executable, Path(__file__).with_name("package.py"), bundle,
                        "--runtime", runtime, "--gpui", __file__], check=True)
        (bundle / "bluefin-gpui").chmod(0o700)
        env = {
            "PATH": str(Path(sys.executable).parent) + os.pathsep + os.defpath,
            "HOME": str(home), "XDG_DATA_HOME": str(home / "data"),
            "FERROFIN_DATA_DIR": str(base / "forbidden"),
            "FERROFIN_CONFIG_FILE": str(base / "missing.toml"),
            "FERROFIN_ADMIN_PASSWORD": "must-not-be-used",
            "BLUEFIN_LOCAL_URL": "https://other.example",
            "BLUEFIN_LOCAL_PROFILE": str(base / "forbidden"),
            "BLUEFIN_MESH_CONNECT_CONFIG": str(base / "missing.json"),
            "BLUEFIN_IROH_CONFIG": str(base / "missing.json"),
        }
        for mode in ("bad-handshake", "setup", "shutdown"):
            result = subprocess.run([bundle / "bluefin", mode], env=env, cwd=home,
                                    capture_output=True, timeout=50)
            if bool(result.returncode) != (mode == "bad-handshake"):
                sys.stderr.buffer.write(result.stderr)
                raise AssertionError(f"{mode} exited {result.returncode}")
            if mode == "bad-handshake":
                assert b"incompatible Bluefin GPUI" in result.stderr
            else:
                assert (home / mode).exists()
            assert not (base / "forbidden").exists()
            assert (profile / "ferrofin.db").is_file()
            assert not (profile / "local-owner.key").exists()
            device = (home / "device").read_bytes()
            assert device not in result.stdout + result.stderr
            assert not any(device in p.read_bytes() for p in (profile / "log").glob("*.log"))
            assert b"graceful shutdown requested" in result.stdout
            assert b"server discovery listening" not in result.stdout
            with socket.socket() as probe:
                assert probe.connect_ex(("127.0.0.1", int((home / "port").read_text()))) != 0
            try:
                os.kill(int((home / "pid").read_text()), 0)
            except ProcessLookupError:
                pass
            else:
                raise AssertionError("GPUI child was not reaped")
            print(f"{mode} passed")
        if owner_test:
            owner_smoke(bundle, base, env, owner_test)
        if gpui:
            native_linux(bundle, home, env, gpui)


if __name__ == "__main__":
    if Path(__file__).name == "bluefin-gpui":
        ui(sys.argv[1])
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("runtime", type=Path)
        parser.add_argument("--gpui", type=Path, help="also run the real Linux headless GPUI binary")
        parser.add_argument("--owner-test", type=Path, help="also run the GPUI library test executable")
        args = parser.parse_args()
        if os.name != "posix" or (args.gpui and sys.platform != "linux"):
            parser.error("these smoke tests require POSIX and --gpui requires Linux")
        smoke(args.runtime, args.gpui, args.owner_test)
