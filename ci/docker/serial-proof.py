"""Opens a serial port with a built `emt`, over a pseudo-terminal.

A linker that binds one libc function wrongly makes a program that builds,
starts and prints its version, and crashes when that function is called. The
serial port's line settings are such calls, and nothing else in the build makes
them.

Usage: python3 ci/docker/serial-proof.py PATH_TO_EMT
"""

import os
import pty
import subprocess
import sys
import threading

master, slave = pty.openpty()
name = os.ttyname(slave)
writer = threading.Timer(0.5, os.write, (master, b"one\nREADY\ntwo"))
writer.start()
run = subprocess.run(
    [sys.argv[1], "serial", "recv", name, "--timeout", "5", "--until", "READY"],
    capture_output=True,
)
writer.join()
if run.returncode != 0 or run.stdout != b"one\nREADY":
    print(f"FAIL serial port: exit {run.returncode}, {run.stdout!r}, {run.stderr!r}")
    sys.exit(1)
print("serial port: opened, read and closed")
