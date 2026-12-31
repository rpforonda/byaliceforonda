"""Check immutable headers against built files: python3 -I qa/built_headers_test.py dist."""
from collections import Counter, defaultdict
import hashlib
from pathlib import Path
import re
import sys
import tempfile

YEAR = 31536000
EXPECTED = "public, max-age=31536000, immutable"
BUNDLES = {
    ("app", "css"): 1,
    ("app", "js"): 1,
    ("app_bg", "wasm"): 1,
    ("app-full", "js"): 1,
    ("app-full_bg", "wasm"): 1,
    ("boot", "js"): 2,
}
NAME = re.compile(r"(app|app_bg|app-full|app-full_bg|boot)\.([a-f0-9]+)\.(css|js|wasm)")


def rules(path):
    """Keep every header occurrence; duplicates must not be silently overwritten."""
    result = defaultdict(list)
    route = None
    for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        value = line.strip()
        if not value or value.startswith("#"):
            continue
        if not line[0].isspace():
            route = value
            continue
        if route is None:
            raise ValueError(f"Header without a path at line {n}")
        if value.lower() == "! cache-control":
            result[route].append(None)
        elif ":" in value:
            name, value = value.split(":", 1)
            if name.lower() == "cache-control":
                result[route].append(value.strip())
        else:
            if not value.startswith("! "):
                raise ValueError(f"Unrecognised header at line {n}")
    return result


def check(dist):
    errors = []
    pkg = dist / "pkg"
    if not pkg.is_dir() or pkg.is_symlink():
        return 0, ["Missing or linked pkg directory"]
    actual = set()
    kinds = Counter()
    for file in sorted(pkg.iterdir()):
        route = f"/pkg/{file.name}"
        if not file.is_file() or file.is_symlink():
            errors.append(f"Not a regular built file: {route}")
            continue
        actual.add(route)
        match = NAME.fullmatch(file.name)
        if not match:
            errors.append(f"Unhashed or unexpected built name: {route}")
            continue
        stem, tag, ext = match.groups()
        kinds[(stem, ext)] += 1
        if stem == "boot":
            # Prerender writes a 16-digit Rust DefaultHasher tag; not SHA-256.
            if len(tag) != 16:
                errors.append(f"Invalid boot tag: {route}")
        elif len(tag) != 12 or hashlib.sha256(file.read_bytes()).hexdigest()[:12] != tag:
            errors.append(f"Content hash differs from built name: {route}")
    if kinds != Counter(BUNDLES):
        errors.append(f"Unexpected built bundle counts: {dict(kinds)}")
    header_file = dist / "_headers"
    if not header_file.is_file() or header_file.is_symlink():
        return len(actual), errors + ["Missing or linked _headers"]
    cache = rules(header_file)
    for route in sorted(actual):
        if cache.get(route) != [EXPECTED]:
            errors.append(f"Expected exactly one immutable cache rule for {route}")
    for route, values in cache.items():
        if route in actual:
            continue
        # No other rule may assign a year-long or immutable Cache-Control.
        # This conservatively rejects broad patterns, host-qualified patterns,
        # orphaned exact paths and future long-cache exceptions until reviewed.
        for value in values:
            if value is None:
                continue
            directives = [part.strip().lower() for part in value.split(",")]
            long = False
            for part in directives:
                match = re.fullmatch(r'(?:s-maxage|max-age)\s*=\s*"?([0-9]+)"?', part)
                if match and int(match[1]) >= YEAR:
                    long = True
            if "immutable" in directives or long:
                errors.append(f"Immutable/year-long cache rule is not a built file: {route}")
            elif route.startswith("/pkg") or route in ("/*", "*"):
                errors.append(f"Unexpected overlapping pkg cache rule: {route}")
    return len(actual), errors


def self_test():
    with tempfile.TemporaryDirectory() as tmp:
        dist = Path(tmp)
        pkg = dist / "pkg"
        pkg.mkdir()
        names = []
        for (stem, ext), count in BUNDLES.items():
            for index in range(count):
                body = f"{stem}-{ext}-{index}".encode()
                tag = (f"{index:016x}" if stem == "boot"
                       else hashlib.sha256(body).hexdigest()[:12])
                file = pkg / f"{stem}.{tag}.{ext}"
                file.write_bytes(body)
                names.append(f"/pkg/{file.name}")
        headers = dist / "_headers"
        base = "/*\n  X-Content-Type-Options: nosniff\n/assets/*\n  Cache-Control: public, max-age=604800\n"
        good = base + "".join(f"{name}\n  Cache-Control: {EXPECTED}\n" for name in names)
        headers.write_text(good, encoding="utf-8")
        assert check(dist) == (7, [])
        cases = {
            "missing rule": good.replace(f"{names[0]}\n  Cache-Control: {EXPECTED}\n", "", 1),
            "wildcard": good + f"/pkg/*\n  Cache-Control: {EXPECTED}\n",
            "host-qualified wildcard": good + f"https://example.test/pkg/*\n  Cache-Control: {EXPECTED}\n",
            "orphan": good + f"/pkg/app.000000000000.css\n  Cache-Control: {EXPECTED}\n",
            "duplicate": good + f"{names[0]}\n  Cache-Control: {EXPECTED}\n",
            "wrong directive": good.replace(EXPECTED, "public, max-age=0", 1),
            "global cache": good + "/*\n  Cache-Control: max-age=31536000\n",
            "long without immutable": good + "/pkg/:name\n  cache-control: MAX-AGE=31536000\n",
        }
        for label, bad in cases.items():
            headers.write_text(bad, encoding="utf-8")
            assert check(dist)[1], label
        headers.write_text(good, encoding="utf-8")
        extra = pkg / "app.js"
        extra.write_text("unhashed", encoding="utf-8")
        assert check(dist)[1], "unhashed file"
        extra.unlink()
        target = dist / names[0].lstrip("/")
        original = target.read_bytes()
        target.write_bytes(original + b"changed")
        assert check(dist)[1], "content hash mismatch"
        target.write_bytes(original)
        assert check(dist) == (7, [])
        print(f"OK: positive synthetic fixture and {len(cases) + 2} negative controls")


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "--self-test":
        self_test()
    else:
        dist = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "dist"
        checked, errors = check(dist)
        if errors:
            sys.exit("\n".join(errors))
        print(f"OK: {checked} built files have one exact immutable cache rule")
