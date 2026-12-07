#!/usr/bin/env python3
"""Check social cards in prerendered HTML: python3 -I qa/hoksi_preview_test.py dist."""

from collections import defaultdict
from html.parser import HTMLParser
from pathlib import Path
import struct
import sys
import zlib

ORIGIN = "https://catchupwithalice.com"
HOKSI = "hoksi-haus.html"
STATUS = "hoksi-haus/order-status.html"
DEFAULT = "og-image.jpg"
PREVIEW = "hoksi-haus-og.png"
HOKSI_ALT = "The Hoksi Haus logo"
DEFAULT_ALT = (
    "Crosby the crocodile, Carla the capybara and Tank the turtle "
    "gazing up at a starry night sky"
)


class HeadMeta(HTMLParser):
    def __init__(self):
        super().__init__()
        self.in_head = False
        self.values = defaultdict(list)

    def handle_starttag(self, tag, attrs):
        if tag == "head":
            self.in_head = True
        if self.in_head and tag == "meta":
            attrs = dict(attrs)
            for attribute in ("property", "name"):
                if attribute in attrs:
                    self.values[attribute, attrs[attribute]].append(attrs.get("content"))

    def handle_endtag(self, tag):
        if tag == "head":
            self.in_head = False


def check(dist):
    pages = {p.relative_to(dist).as_posix(): p for p in dist.rglob("*.html")}
    errors = [f"missing {name}" for name in ("index.html", HOKSI, STATUS) if name not in pages]
    for name, path in sorted(pages.items()):
        is_hoksi = name == HOKSI
        image = f"{ORIGIN}/{PREVIEW if is_hoksi else DEFAULT}"
        alt = HOKSI_ALT if is_hoksi else DEFAULT_ALT
        meta = HeadMeta()
        meta.feed(path.read_text(encoding="utf-8"))
        meta.close()
        expected = {
            ("property", "og:image"): image,
            ("property", "og:image:width"): "1200",
            ("property", "og:image:height"): "630",
            ("property", "og:image:alt"): alt,
            ("name", "twitter:card"): "summary_large_image",
            ("name", "twitter:image"): image,
            ("name", "twitter:image:alt"): alt,
        }
        for (attribute, key), value in expected.items():
            actual = meta.values[attribute, key]
            if actual != [value]:
                errors.append(f"{name}: expected one {key} = {value!r}, got {actual!r}")

    jpg = dist / DEFAULT
    if not jpg.is_file() or jpg.stat().st_size == 0:
        errors.append(f"missing or empty {DEFAULT}")
    png = dist / PREVIEW
    if not png.is_file():
        errors.append(f"missing {PREVIEW}")
    else:
        with png.open("rb") as f:
            header = f.read(33)
        if len(header) != 33 or header[:16] != b"\x89PNG\r\n\x1a\n\x00\x00\x00\x0dIHDR":
            errors.append(f"{PREVIEW}: missing valid PNG signature and IHDR")
        else:
            width, height = struct.unpack(">II", header[16:24])
            if (width, height) != (1200, 630):
                errors.append(f"{PREVIEW}: expected 1200x630, got {width}x{height}")
            if zlib.crc32(header[12:29]) != int.from_bytes(header[29:33], "big"):
                errors.append(f"{PREVIEW}: invalid IHDR checksum")
    return len(pages), errors


if __name__ == "__main__":
    dist = Path(sys.argv[1]) if len(sys.argv) > 1 else Path("dist")
    count, errors = check(dist)
    if errors:
        sys.exit("\n".join(errors))
    print(f"OK: social cards for {count} HTML pages and 1200x630 Hoksi Haus PNG")
