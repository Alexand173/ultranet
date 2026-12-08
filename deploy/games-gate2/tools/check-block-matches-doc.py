#!/usr/bin/env python3
"""Check that the pinned block and V2 §2.1 are the same bytes.

The artefact is the source of truth and the document must not drift from it. Neither side is
repaired by this script: a mismatch is reported and the fix is to change one of the two
deliberately, then re-run everything that depends on the block.

`caddy fmt` is not consulted here. The live file is space-indented by design, and fmt would
rewrite the whole file; the block is pinned tab-indented because that is how V2 §2.1 carries it,
and the tab-to-4-space expansion belongs to the generator, not to this comparison.
"""

from __future__ import annotations

import hashlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BLOCK = ROOT / "artefacts" / "records-block.caddyfile"
V2 = ROOT / "RECORDS-ROUTING-APPROVAL-REQUEST-V2.md"
HEADING = "### 2.1 The block, verbatim"


def fail(message: str) -> None:
    print(f"FAIL: {message}")
    raise SystemExit(2)


def extract_fenced_block(text: str) -> str:
    start = text.find(HEADING)
    if start == -1:
        fail(f"{V2.name} has no '{HEADING}' heading")

    fence_open = text.find("```", start)
    if fence_open == -1:
        fail("no fenced block follows the §2.1 heading")

    fence_open = text.find("\n", fence_open) + 1
    fence_close = text.find("```", fence_open)
    if fence_close == -1:
        fail("the §2.1 fence is not closed")

    return text[fence_open:fence_close]


def main() -> None:
    for path in (BLOCK, V2):
        if not path.exists():
            fail(f"missing {path}")

    documented = extract_fenced_block(V2.read_text(encoding="utf-8"))
    pinned = BLOCK.read_text(encoding="utf-8")

    if documented != pinned:
        doc_hash = hashlib.sha256(documented.encode()).hexdigest()
        pin_hash = hashlib.sha256(pinned.encode()).hexdigest()
        doc_lines = documented.splitlines()
        pin_lines = pinned.splitlines()
        print(f"  document {len(doc_lines)} lines  {doc_hash[:16]}…")
        print(f"  pinned   {len(pin_lines)} lines  {pin_hash[:16]}…")
        for number in range(max(len(doc_lines), len(pin_lines))):
            doc_line = doc_lines[number] if number < len(doc_lines) else "<absent>"
            pin_line = pin_lines[number] if number < len(pin_lines) else "<absent>"
            if doc_line != pin_line:
                print(f"  first difference at line {number + 1}:")
                print(f"    document {doc_line!r}")
                print(f"    pinned   {pin_line!r}")
                break
        fail("the pinned block and V2 §2.1 are not the same bytes")

    print(f"block matches V2 §2.1 byte for byte — {len(pinned.splitlines())} lines, "
          f"{hashlib.sha256(pinned.encode()).hexdigest()[:16]}…")


if __name__ == "__main__":
    main()
