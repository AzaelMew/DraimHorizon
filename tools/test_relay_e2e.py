#!/usr/bin/env python3
"""Run the actual Rust party clients against a restartable Python relay on loopback."""
from contextlib import ExitStack
import os
from pathlib import Path
import socket
import subprocess
import sys
import tempfile
import time
import urllib.request

ROOT = Path(__file__).resolve().parents[1]


def stop(process):
    if process.poll() is not None:
        return
    process.terminate()
    try:
        process.wait(timeout=5)
    except subprocess.TimeoutExpired:
        process.kill()
        process.wait()


def start_relay(processes, output, port, env):
    command = [sys.executable, "-m", "dhrelay", "--host", "127.0.0.1", "--port", str(port)]
    server = subprocess.Popen(command, cwd=ROOT / "relay", env=env, stdout=output, stderr=output)
    processes.callback(stop, server)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    deadline = time.monotonic() + 10
    while server.poll() is None and time.monotonic() < deadline:
        try:
            with opener.open(f"http://127.0.0.1:{port}/healthz", timeout=1) as response:
                if response.status == 200:
                    return server
        except OSError:
            time.sleep(0.1)
    raise RuntimeError("local relay did not become ready; see target/relay-e2e.log")


def wait_for_marker(path, clients, timeout):
    deadline = time.monotonic() + timeout
    while not path.exists():
        if (status := clients.poll()) is not None:
            raise RuntimeError(f"relay clients exited with {status} before {path.name}")
        if time.monotonic() >= deadline:
            raise TimeoutError(f"relay clients did not reach {path.name}")
        time.sleep(0.05)


def main():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        port = sock.getsockname()[1]
    env = os.environ.copy()
    env["RELAY_ACCESS_TOKEN"] = ""
    env["RELAY_DEEPL_API_KEY"] = ""
    env["DH_RELAY_E2E_URL"] = f"ws://127.0.0.1:{port}/v1/relay"
    log = ROOT / "target/relay-e2e.log"
    log.parent.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory() as control, log.open("w") as output, ExitStack() as processes:
        env["DH_RELAY_RESTART_DIR"] = control
        server = start_relay(processes, output, port, env)
        command = ["cargo", "run", "--locked", "--example", "relay_smoke", "--quiet"]
        clients = subprocess.Popen(command, cwd=ROOT, env=env)
        processes.callback(stop, clients)
        wait_for_marker(Path(control) / "restart", clients, timeout=180)
        stop(server)
        wait_for_marker(Path(control) / "offline", clients, timeout=20)
        start_relay(processes, output, port, env)
        if status := clients.wait(timeout=30):
            raise subprocess.CalledProcessError(status, command)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
