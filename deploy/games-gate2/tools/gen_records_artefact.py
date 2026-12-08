#!/usr/bin/env python3
"""Generate the Records-routing post-image from the pinned pre-image and the pinned block.

Every assertion is fatal: the script writes nothing if one fails. The post-image is produced
by inserting the block after the `api.ultranetwork.cc {` anchor line, never by hand.

The block is pinned from V2 §2.1 verbatim (tab-indented). The live file is space-indented at
4/8/12/16, with no tabs anywhere, so the block is expanded tab->4 spaces and that expansion is
itself asserted against the file's indentation style.
"""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path

ART = Path(__file__).resolve().parent.parent / "artefacts"
PRE = ART / "Caddyfile.e36983eb"
BLOCK = ART / "records-block.caddyfile"

PRE_SHA = "e36983eb5df9ec45b2d8c7d860945a510946ccacf06e0af78aba4be0bf3fb937"
ANCHOR = "api.ultranetwork.cc {"
EXPECTED_BLOCK_LINES = 22
EXPECTED_POST_LINES = 185
EXPECTED_RECORDS_TOKENS = 2
EXPECTED_8096_TOKENS = 1


def fail(message: str) -> None:
    print(f"FAIL: {message}")
    raise SystemExit(2)


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main() -> None:
    for path in (PRE, BLOCK):
        if not path.exists():
            fail(f"missing input {path}")

    if sha256(PRE) != PRE_SHA:
        fail(f"pre-image hash is {sha256(PRE)}, expected {PRE_SHA}")

    pre_lines = PRE.read_text(encoding="utf-8").splitlines(keepends=True)

    anchors = [i for i, line in enumerate(pre_lines) if line.rstrip("\n") == ANCHOR]
    if len(anchors) != 1:
        fail(f"the anchor occurs {len(anchors)} times, expected exactly 1")
    anchor_index = anchors[0]

    if any("\t" in line for line in pre_lines):
        fail("the pre-image contains a tab; the indentation assumption is wrong")

    raw_block = BLOCK.read_text(encoding="utf-8").splitlines(keepends=True)
    if len(raw_block) != EXPECTED_BLOCK_LINES:
        fail(f"block has {len(raw_block)} lines, expected {EXPECTED_BLOCK_LINES}")

    block = [line.replace("\t", "    ") for line in raw_block]
    if any("\t" in line for line in block):
        fail("the expanded block still contains a tab")

    for number, line in enumerate(block, start=1):
        body = line.rstrip("\n")
        if not body:
            continue
        indent = len(body) - len(body.lstrip(" "))
        if indent % 4 != 0 or indent > 16:
            fail(f"block line {number} has an indent of {indent}, outside the file's 4/8/12/16 style")

    post_lines = pre_lines[: anchor_index + 1] + block + pre_lines[anchor_index + 1 :]
    post_text = "".join(post_lines)

    if len(post_lines) != EXPECTED_POST_LINES:
        fail(f"post-image has {len(post_lines)} lines, expected {EXPECTED_POST_LINES}")

    if post_lines[anchor_index + 1 : anchor_index + 1 + EXPECTED_BLOCK_LINES] != block:
        fail("the block did not land at the anchor")

    if post_lines[: anchor_index + 1] + post_lines[anchor_index + 1 + EXPECTED_BLOCK_LINES :] != pre_lines:
        fail("removing the block does not restore the pre-image byte for byte")

    records_tokens = post_text.count("@records")
    tokens_8096 = post_text.count("8096")
    if records_tokens != EXPECTED_RECORDS_TOKENS:
        fail(f"post-image has {records_tokens} '@records' tokens, expected {EXPECTED_RECORDS_TOKENS}")
    if tokens_8096 != EXPECTED_8096_TOKENS:
        fail(f"post-image has {tokens_8096} '8096' tokens, expected {EXPECTED_8096_TOKENS}")

    # the name carries the hash, so the hash is computed from the bytes before the file is named
    post_sha = hashlib.sha256(post_text.encode("utf-8")).hexdigest()
    post = ART / f"Caddyfile.records.{post_sha[:8]}"
    post.write_text(post_text, encoding="utf-8")
    if sha256(post) != post_sha:
        fail("the written post-image does not hash to the value it is named after")

    manifest = {
        "pre_image": {"file": PRE.name, "sha256": PRE_SHA, "lines": len(pre_lines), "bytes": PRE.stat().st_size},
        "block": {"file": BLOCK.name, "sha256": sha256(BLOCK), "lines": len(raw_block), "bytes": BLOCK.stat().st_size},
        "post_image": {
            "file": post.name,
            "sha256": post_sha,
            "lines": len(post_lines),
            "bytes": post.stat().st_size,
        },
        "diff": {"added": len(post_lines) - len(pre_lines), "removed": 0, "hunks": 1},
        "tokens": {"@records": records_tokens, "8096": tokens_8096},
        "anchor": {"line": anchor_index + 1, "text": ANCHOR},
        "indentation": {"block_source": "tabs (V2 §2.1)", "expanded_to": "4 spaces", "file_style": "4/8/12/16 spaces, no tabs"},
    }
    (ART / "artefact.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")

    print(f"pre-image   {PRE_SHA}")
    print(f"post-image  {post_sha}")
    print(f"lines       {len(pre_lines)} -> {len(post_lines)}  (+{len(post_lines) - len(pre_lines)}/-0)")
    print(f"tokens      @records {records_tokens}  ·  8096 {tokens_8096}")
    print(f"anchor      line {anchor_index + 1}  ({ANCHOR})")
    print(f"written     {post}")
    print(f"manifest    {ART / 'artefact.json'}")


if __name__ == "__main__":
    main()
