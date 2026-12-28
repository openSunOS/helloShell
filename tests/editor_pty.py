"""Interactive editor smoke test. Run after `cargo build --offline`."""

import os
import pty
import select
import subprocess
import time


master, slave = pty.openpty()
process = subprocess.Popen(
    ["target/debug/hellosh"],
    stdin=slave,
    stdout=slave,
    stderr=slave,
    env={**os.environ, "HOME": "/tmp/hellosh-editor-test-home"},
)
os.close(slave)
time.sleep(0.2)
os.write(master, b"\x1b[200~print injected\nprint extra\x1b[201~")
time.sleep(0.1)
os.write(master, b"pri\t safe\r")
time.sleep(0.2)
os.write(master, b"exit\r")

output = bytearray()
while True:
    ready, _, _ = select.select([master], [], [], 0.3)
    if ready:
        try:
            output.extend(os.read(master, 65536))
        except OSError:
            break
    if process.poll() is not None:
        break
process.wait(timeout=3)
os.close(master)

assert b"Multiline paste blocked" in output, output
assert b"safe\r\n" in output, output
assert b"injected\r\n" not in output, output
assert b"extra\r\n" not in output, output
assert process.returncode == 0
print("editor pseudo-terminal test passed")
