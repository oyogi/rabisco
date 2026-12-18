"""Pack the installed copy of the pinned model. The downloaded bundle stays intact."""

from __future__ import annotations

import hashlib
import json
import mmap
import string
import struct
import sys
from pathlib import Path


def reachable(tokenizer: bytes, rows: int) -> bytearray:
    """Close the set of possible input IDs under every BPE merge, regardless of rank."""
    magic, chars, merges = struct.unpack_from("<8sII", tokenizer)
    start = 16 + (3 + 256) * 4
    pairs = start + chars * 8
    if magic != b"RBTOKENZ" or len(tokenizer) != pairs + merges * 16:
        raise ValueError("invalid tokenizer")
    keep = bytearray(rows)
    # Retain all special tokens and all byte fallbacks, in every language.
    for token in struct.unpack_from("<259I", tokenizer, 16):
        keep[token] = 1
    # canonicalize() lowercases and replaces ASCII punctuation with spaces.
    # Keep every non-ASCII character, including the tokenizer's word boundary.
    excluded = set(string.ascii_uppercase + string.punctuation)
    for code, token in struct.iter_unpack("<II", tokenizer[start:pairs]):
        if chr(code) not in excluded:
            keep[token] = 1
    rules = memoryview(tokenizer)[pairs:]
    while True:
        before = keep.count(1)
        for left, right, _rank, token in struct.iter_unpack("<IIII", rules):
            if keep[left] and keep[right]:
                keep[token] = 1
        if keep.count(1) == before:
            return keep


def aligned(size: int) -> int:
    return (size + 63) // 64 * 64


def pack(table: mmap.mmap, tokenizer: bytes, dest: Path) -> None:
    magic, rows, dim, group = struct.unpack_from("<8sIII", table)
    if magic != b"RBTOKIN6" or not group or group % 4 or dim % group:
        raise ValueError("expected a 6-bit token table")
    scales = dim // group * 2
    width = dim * 3 // 4
    data = aligned(64 + rows * scales)
    if data + rows * width != len(table):
        raise ValueError("invalid token table size")
    keep = reachable(tokenizer, rows)
    offsets = bytearray(b"\xff") * (rows * 4)
    ids = [token for token, used in enumerate(keep) if used]
    with dest.open("wb") as out:
        # Same scale and value layout, followed by the original ID -> row map.
        out.write(struct.pack("<8sIIII40x", b"RBTOK6IX", len(ids), dim, group, rows))
        for row, token in enumerate(ids):
            struct.pack_into("<I", offsets, token * 4, row)
            pos = 64 + token * scales
            out.write(table[pos : pos + scales])
        out.write(bytes(aligned(out.tell()) - out.tell()))
        for token in ids:
            pos = data + token * width
            out.write(table[pos : pos + width])
        out.write(offsets)
    print(f"Packed {len(ids)} of {rows} token rows without requantising")


def main(source: Path, dest: Path) -> None:
    if source.resolve() == dest.resolve():
        raise ValueError("pack into a separate build directory")
    spec = json.loads((source / "model.json").read_bytes())
    dest.mkdir(parents=True, exist_ok=True)
    tokenizer = (source / "tokenizer.bin").read_bytes()
    with (
        (source / "tokens.bin").open("rb") as f,
        mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as table,
    ):
        for name, blob in (("tokenizer.bin", tokenizer), ("tokens.bin", table)):
            if hashlib.sha256(blob).hexdigest() != spec["sha256"][name]:
                raise ValueError(f"checksum mismatch for {name}")
        pack(table, tokenizer, dest / "tokens.bin")
    note = "\nRabisco packaging omits token rows unreachable after text normalisation.\n"
    (dest / "NOTICE").write_text((source / "NOTICE").read_text() + note)
    spec.setdefault("index", spec["id"])
    spec["id"] += "-packed"
    for name in ("tokens.bin", "NOTICE"):
        with (dest / name).open("rb") as f:
            spec["sha256"][name] = hashlib.file_digest(f, "sha256").hexdigest()
    (dest / "model.json").write_text(json.dumps(spec, indent=1))


if __name__ == "__main__":
    main(Path(sys.argv[1]), Path(sys.argv[2]))
