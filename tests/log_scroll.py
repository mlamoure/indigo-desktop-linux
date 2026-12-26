"""X11 smoke test under Xvfb, with xdotool and ImageMagick. Uses synthetic logs only."""
import json
import os
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def run(*args):
    return subprocess.check_output(args, timeout=8)


def check(client):
    rows = [f"12:00:00  Test  Message {n}" for n in range(500)]
    rows[-5] += " wrapped text" * 20

    def send():
        state = dict(online=True, status="Demo", items=[], logs=rows)
        client.sendall(json.dumps(state).encode() + b"\n")
        time.sleep(0.85)

    send()
    window = run("xdotool", "search", "--sync", "--name", "^Indigo Desktop for Linux$").splitlines()[0]
    run("xdotool", "mousemove", "--window", window, "520", "360")

    def visible():
        # Compare just the text, excluding the toolbar, scrollbar and status line.
        time.sleep(0.5)
        return run("import", "-window", window, "-crop", "800x590+230+115", "rgb:-")

    initial = visible()
    rows[-1] = "12:00:00  Test  Latest message"
    send()
    at_bottom = visible()
    assert initial != at_bottom, "The newest line should be visible on open"
    run("xdotool", "click", "--repeat", "7", "4")
    reading = visible()
    assert reading != at_bottom, "Wheel should scroll into history"
    rows[:] = rows[12:] + [f"12:00:01  Longer source  New {i}" for i in range(12)]
    send()
    assert visible() == reading, "Incoming events moved the reader"
    run("xdotool", "click", "--repeat", "12", "5")
    time.sleep(0.5)
    caught_up = visible()
    assert caught_up != at_bottom and caught_up != reading, "Returning to bottom should catch up"
    rows[-1] = "12:00:02  Test  Following again"
    send()
    assert visible() != caught_up, "Follow should resume automatically"
    run("xdotool", "mousemove", "--window", window, "310", "390", "mousedown", "1",
        "sleep", "0.1", "mousemove", "--window", window, "610", "390", "mouseup", "1")
    selected = visible()
    rows[-1] = "12:00:03  Test  After selection"
    send()
    assert visible() == selected, "Refreshing cleared a text selection"


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp, socket.socket(socket.AF_UNIX) as server:
        folder = Path(tmp) / "indigo-desktop"
        folder.mkdir()
        server.bind(str(folder / "demo.sock"))
        server.listen()
        server.settimeout(10)
        app = subprocess.Popen([sys.argv[1], "--demo", "--event-log"],
                               env=dict(os.environ, XDG_RUNTIME_DIR=tmp))
        try:
            with server.accept()[0] as client:
                check(client)
        finally:
            app.terminate()
            app.wait(timeout=5)
