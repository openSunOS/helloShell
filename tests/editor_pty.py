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
output = bytearray()


def read_until(marker: bytes, count: int = 1, timeout: float = 5.0) -> None:
    deadline = time.monotonic() + timeout
    while output.count(marker) < count and time.monotonic() < deadline:
        ready, _, _ = select.select([master], [], [], 0.1)
        if ready:
            output.extend(os.read(master, 65536))
    assert output.count(marker) >= count, output


read_until(b"\x1b[?2004h")
os.write(master, b"\x1b[200~print injected\nprint extra\x1b[201~")
read_until(b"Multiline paste blocked")
os.write(master, b"\x1b[200~print \x1b[31mdanger\x1b[201~")
read_until(b"Paste with control characters blocked")
os.write(master, b"pri\t safe\r")
read_until(b"safe\r\n")
read_until(b"\x1b[?2004h", count=2)
os.write(master, b"exit\r")

deadline = time.monotonic() + 5
while time.monotonic() < deadline:
    ready, _, _ = select.select([master], [], [], 0.3)
    if ready:
        try:
            output.extend(os.read(master, 65536))
        except OSError:
            break
    if process.poll() is not None:
        break
if process.poll() is None:
    process.kill()
process.wait(timeout=3)
os.close(master)

assert b"Multiline paste blocked" in output, output
assert b"Paste with control characters blocked" in output, output
assert b"\x1b[31m" not in output, output
assert b"safe\r\n" in output, output
assert b"injected\r\n" not in output, output
assert b"extra\r\n" not in output, output
assert process.returncode == 0
print("editor pseudo-terminal test passed")
