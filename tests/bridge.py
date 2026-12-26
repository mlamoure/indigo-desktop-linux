"""Exercise the demo broker and bridge without touching the live service."""
import json
import os
import select
import socket
import subprocess
import sys
import tempfile
import unittest


class TestBridge(unittest.TestCase):
    def test_demo(self):
        with tempfile.TemporaryDirectory() as path:
            env = dict(os.environ, XDG_RUNTIME_DIR=path, XDG_CONFIG_HOME=path)
            args = [sys.argv[1], "--demo"]
            broker = subprocess.Popen(args + ["--service"], env=env)
            clients = []
            try:
                for _ in range(2):
                    clients.append(subprocess.Popen(
                        args + ["--bridge"], stdin=subprocess.PIPE,
                        stdout=subprocess.PIPE, env=env, text=True))
                def receive(client):
                    self.assertTrue(select.select([client.stdout], [], [], 10)[0])
                    snap = json.loads(client.stdout.readline())
                    self.assertTrue(snap["online"])
                    self.assertFalse(snap["logs"])
                    self.assertFalse(any(i.get("states") for i in snap["items"]))
                    self.assertTrue(all(i["kind"] == "Device" for i in snap["items"]))
                    return next(i for i in snap["items"] if i["id"] == 101)
                for client in clients:
                    self.assertEqual(receive(client)["brightness"], 65)
                print('{"op":"brightness","id":101,"value":42}',
                      file=clients[0].stdin, flush=True)
                self.assertEqual(receive(clients[1])["brightness"], 42)

                # Use the desktop socket for commands intentionally absent from the bar.
                with socket.socket(socket.AF_UNIX) as desktop:
                    desktop.settimeout(5)
                    desktop.connect(os.path.join(path, "indigo-desktop", "demo.sock"))
                    with desktop.makefile("rb") as updates:
                        def change(device_id, op, **fields):
                            command = dict(op=op, id=device_id, **fields)
                            desktop.sendall((json.dumps(command) + "\n").encode())
                            snapshot = json.loads(updates.readline())
                            return next(i for i in snapshot["items"] if i["id"] == device_id)

                        initial = json.loads(updates.readline())
                        self.assertIn("accent", initial["tags"])
                        color = change(101, "color", red=10, green=20, blue=30)
                        self.assertEqual(color["rgb"], [10, 20, 30])
                        self.assertEqual(color["states"]["greenLevel"], 20)
                        self.assertFalse(change(125, "power", on=False)["power"])
                        self.assertFalse(change(401, "schedule", enabled=False)["enabled"])
                        self.assertTrue(change(401, "schedule", enabled=True)["enabled"])
                        self.assertIn("accent", change(101, "tag", tag="accent", add=True)["tags"])
                        self.assertNotIn("accent", change(101, "tag", tag="accent", add=False)["tags"])
                        self.assertFalse(change(101, "device_enabled", enabled=False)["controllable"])
                        self.assertTrue(change(101, "device_enabled", enabled=True)["controllable"])
            finally:
                for client in clients:
                    client.stdin.close()
                    client.wait(5)
                    client.stdout.close()
                broker.terminate()
                broker.wait(5)


if __name__ == "__main__":
    unittest.main(argv=[sys.argv[0]])
