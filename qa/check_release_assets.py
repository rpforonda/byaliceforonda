"""Static asset and SQL migration assertions against a pinned test checkout."""
import argparse
from contextlib import closing
from html.parser import HTMLParser
from pathlib import Path
import sqlite3
import unittest


class Scripts(HTMLParser):
    def __init__(self):
        super().__init__()
        self.executables = []

    def handle_starttag(self, tag, attrs):
        if tag != "script":
            return
        values = dict(attrs)
        if not values.get("src") and values.get("type", "").strip().lower() != "application/ld+json":
            self.executables.append(self.getpos()[0])


def read_headers(path):
    routes = {}
    current = None
    for line in path.read_text(encoding="utf-8").splitlines():
        if not line or not line.strip() or line.lstrip().startswith("#"):
            continue
        if not line[0].isspace():
            current = line.strip()
            routes.setdefault(current, {})
        elif ":" in line and current is not None:
            k, v = line.strip().split(":", 1)
            routes[current].setdefault(k.lower(), []).append(v.strip())
    return routes


class SecurityAssets(unittest.TestCase):
    def test_static_policy_blocks_inline_scripts_and_framing(self):
        headers = read_headers(ROOT / "public/_headers")
        values = headers["/*"]["content-security-policy"]
        self.assertEqual(len(values), 1, "unexpected duplicate site policy")
        directives = {}
        for d in values[0].split(";"):
            bits = d.split()
            if not bits:
                continue
            self.assertNotIn(bits[0], directives, "duplicate CSP directive")
            directives[bits[0]] = bits[1:]
        self.assertIn("script-src", directives)
        self.assertNotIn("'unsafe-inline'", directives["script-src"])
        self.assertEqual(directives["frame-ancestors"], ["'none'"])
        self.assertEqual(directives["base-uri"], ["'none'"])

    def test_static_sensitive_routes_disable_referrer(self):
        headers = read_headers(ROOT / "public/_headers")
        for route in ("/admin*", "/hoksi-haus/order-status*"):
            self.assertEqual(headers[route]["referrer-policy"], ["no-referrer"], route)
        self.assertIn("no-store", headers["/admin*"]["cache-control"])

    def test_legacy_expiry_backfill_is_90_days_and_keeps_explicit_expiry(self):
        with closing(sqlite3.connect(":memory:")) as db:
            first = ROOT / "migrations/0001_init.sql"
            db.executescript(first.read_text(encoding="utf-8"))
            order = db.execute(
                """INSERT INTO orders
                (order_number,kind,status,created_at,updated_at,needed_by,occasion,
                 delivery,payment,name_enc,email_enc,phone_enc,address_enc,design_enc,admin_notes_enc,email_hmac)
                 VALUES ('HH-FIXTURE','banner','received','2026-01-01T00:00:00Z',
                        '2026-01-01T00:00:00Z','2026-01-20','birthday','pickup','cash',
                        'fixture_cipher','fixture_cipher','','','','','fixture_hmac')
                 RETURNING id"""
            ).fetchone()[0]
            db.execute("INSERT INTO order_tokens VALUES ('legacy-test-hash',?,'2026-01-01T00:00:00Z')", (order,))
            for p in sorted(first.parent.glob("*.sql")):
                if "0002" <= p.name[:4] <= "0005":
                    db.executescript(p.read_text(encoding="utf-8"))
            db.execute("INSERT INTO order_tokens VALUES ('explicit-test-hash',?,'2026-01-01T00:00:00Z','2026-02-11T00:00:00Z')", (order,))
            p = first.parent / "0006_token_expiry_backfill.sql"
            db.executescript(p.read_text(encoding="utf-8"))
            self.assertEqual(
                dict(db.execute("SELECT token_hash, expires_at FROM order_tokens")),
                {"legacy-test-hash": "2026-04-01T00:00:00Z", "explicit-test-hash": "2026-02-11T00:00:00Z"},
            )

    def test_prerender_has_no_inline_executable_script(self):
        if DIST is None:
            self.skipTest("candidate prerender output not supplied")
        pages = sorted(DIST.rglob("*.html"))
        self.assertGreaterEqual(len(pages), 10, "missing build output or routes")
        for page in pages:
            with self.subTest(page=str(page.relative_to(DIST))):
                parsed = Scripts()
                parsed.feed(page.read_text(encoding="utf-8"))
                self.assertEqual(parsed.executables, [], "unapproved inline script lines")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--root", required=True, type=Path)
    p.add_argument("--dist", type=Path)
    a = p.parse_args()
    ROOT, DIST = a.root, a.dist
    r = unittest.TextTestRunner(verbosity=2).run(
        unittest.defaultTestLoader.loadTestsFromTestCase(SecurityAssets)
    )
    raise SystemExit(not r.wasSuccessful() or bool(r.skipped))
