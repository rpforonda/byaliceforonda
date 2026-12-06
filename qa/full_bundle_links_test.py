"""Check built HTML: python3 -I qa/full_bundle_links_test.py dist."""
from collections import Counter
from html.parser import HTMLParser
from pathlib import Path
import re
import sys
from urllib.parse import urljoin, urlsplit

ORIGIN = "https://catchupwithalice.com"
ROOT = Path(__file__).resolve().parents[1]
EXPECTED = {
    "hoksi-haus.html": ("/hoksi-haus/order-status", 2),
    "freebies.html": ("/freebies/cosmic-dash", 1),
    "book.html": ("/freebies/cosmic-dash", 1),
}


class Anchors(HTMLParser):
    def __init__(self):
        super().__init__()
        self.links = []

    def handle_starttag(self, tag, attrs):
        if tag == "a":
            self.links.append((self.getpos()[0], dict(attrs)))


def check(dist, source):
    decl = re.search(
        r"pub const FULL_BUNDLE_PATHS\s*:[^=]+=\s*\[(.*?)\];",
        source.read_text(encoding="utf-8"),
        re.S,
    )
    if not decl:
        raise ValueError("Could not read FULL_BUNDLE_PATHS")
    paths = set(re.findall(r'"(/[^"]+)"', decl[1]))
    if not paths or not {target for target, _ in EXPECTED.values()} <= paths:
        raise ValueError("Known full-bundle routes are missing from FULL_BUNDLE_PATHS")

    errors = []
    checked = 0
    for path in paths:
        if not (dist / (path.lstrip("/") + ".html")).is_file():
            errors.append(f"Missing built destination: {path}")

    for page in sorted(dist.rglob("*.html")):
        relative = page.relative_to(dist).as_posix()
        page_url = ORIGIN + "/" + ("" if relative == "index.html" else relative[:-5])
        parser = Anchors()
        parser.feed(page.read_text(encoding="utf-8"))
        parser.close()
        seen = Counter()
        for line, attrs in parser.links:
            href = attrs.get("href")
            if not href:
                continue
            url = urlsplit(urljoin(page_url, href))
            target = url.path.rstrip("/") or "/"
            if (url.scheme, url.netloc) != ("https", "catchupwithalice.com") or target not in paths:
                continue
            # In-page fragment anchors don't cross bundles.
            if href.lstrip().startswith("#"):
                continue
            checked += 1
            seen[target] += 1
            # Use the same token separators and case as the pinned router.
            if "external" not in re.split(r"[ \t]", attrs.get("rel") or ""):
                errors.append(f"{relative}:{line}: link to {target} lacks rel=external")

        if relative in EXPECTED:
            target, minimum = EXPECTED[relative]
            if seen[target] < minimum:
                errors.append(f"{relative}: expected at least {minimum} links to {target}")

    for relative in EXPECTED:
        if not (dist / relative).is_file():
            errors.append(f"Missing built source page: {relative}")
    return checked, errors


if __name__ == "__main__":
    dist = Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "dist"
    checked, errors = check(dist, ROOT / "app/src/lib.rs")
    if errors:
        sys.exit("\n".join(errors))
    print(f"OK: {checked} rendered links to full-bundle routes bypass the router")
