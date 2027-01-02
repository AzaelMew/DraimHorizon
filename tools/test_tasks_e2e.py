#!/usr/bin/env python3
import os
import subprocess
import sys
import threading
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))

import mock_tasks_api


def main():
    server = mock_tasks_api.Server(quiet=True)
    mock_tasks_api.every(1, server.board.review)
    mock_tasks_api.every(3, server.board.create)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    env = {**os.environ, "DH_TASKS_E2E_URL": f"http://127.0.0.1:{server.server_address[1]}",
           "DH_TASKS_E2E_CODE": server.pairing}
    try:
        subprocess.run(["cargo", "run", "--locked", "--example", "tasks_smoke", "--quiet"],
                       cwd=ROOT, env=env, check=True)
    finally:
        server.shutdown()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
