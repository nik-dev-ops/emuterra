#!/usr/bin/env python3
"""No plain-text secret sink in the source tree.

Usage: python ci/check-no-plaintext-sink.py
"""

from __future__ import annotations

import sys
from pathlib import Path

SINK_VARIABLE = b"EMUTERRA_IPC_AUDIT_FILE"
PTY_TRACE_VARIABLE = b"EMUTERRA_TEST_PTY_TRACE"

def main(argv: list[str]) -> int:
    if not argv or len(argv) > 2 or (len(argv) == 2 and argv[1] not in ("--present", "--trace-present")):
        print("usage: check-no-plaintext-sink.py <binary> [--present|--trace-present]", file=sys.stderr)
        return 2
    binary = Path(argv[0])
    if not binary.is_file():
        print(f"the binary is not there: {binary}", file=sys.stderr)
        return 2
    data = binary.read_bytes()
    mode = argv[1] if len(argv) == 2 else ""
    if mode == "--present":
        if SINK_VARIABLE not in data:
            print(f"{binary.name} does not carry the proof-only IPC audit", file=sys.stderr)
            return 1
        print(f"{binary.name} carries the proof-only IPC audit")
        return 0
    if mode == "--trace-present":
        if PTY_TRACE_VARIABLE not in data:
            print(f"{binary.name} does not carry the proof-only PTY trace", file=sys.stderr)
            return 1
        print(f"{binary.name} carries the proof-only PTY trace")
        return 0
    unexpected = [name.decode() for name in (SINK_VARIABLE, PTY_TRACE_VARIABLE) if name in data]
    if unexpected:
        print(f"{binary.name} carries proof-only sink(s): {', '.join(unexpected)}", file=sys.stderr)
        return 1
    print(f"{binary.name} carries neither proof-only sink")
    return 0

if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
