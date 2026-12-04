"""Run against Wrangler on loopback with a disposable synthetic D1 and no live mail."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from datetime import date, timedelta
import ipaddress
import json
from os import environ
import secrets
import threading
import unittest
from urllib.error import HTTPError
from urllib.parse import urlsplit
from urllib.request import HTTPRedirectHandler, ProxyHandler, Request, build_opener


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


def request(method, path, body=None, admin=False):
    headers = {"Accept": "application/json"}
    if body is not None:
        headers["Content-Type"] = "application/json"
        body = json.dumps(body).encode()
    if admin:
        headers["Cf-Access-Jwt-Assertion"] = ADMIN
    req = Request(BASE + path, headers=headers, data=body, method=method)
    http = build_opener(ProxyHandler({}), NoRedirect())
    try:
        response = http.open(req, timeout=12)
    except HTTPError as error:
        response = error
    with response:
        return response.status, response.headers, response.read(2_000_000)


class WorkerContracts(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.marker = "qa-" + secrets.token_hex(7)
        cls.email = cls.marker + "@example.invalid"
        cls.day = (date.today() + timedelta(days=28)).isoformat()
        cls.orders = []

    def place(self, day):
        payload = {
            "kind": "banner", "name": self.marker, "email": self.email,
            "design": "Synthetic QA banner", "needed_by": day, "occasion": "birthday",
            "banner_size": "M", "delivery": "pick_up", "payment": "cash",
            "photo_permission": False, "turnstile_token": TURNSTILE,
        }
        code, headers, body = request("POST", "/api/orders", payload)
        self.assertEqual(code, 201, "synthetic order creation refused")
        self.assertIn("no-store", headers.get("cache-control", ""))
        order = json.loads(body)
        self.assertTrue(order["order_number"].startswith("HH-"))
        self.assertGreaterEqual(len(order["status_token"]), 32)
        self.orders.append(order["order_number"])
        return order

    @classmethod
    def tearDownClass(cls):
        # The entire local database must be discarded after the run regardless.
        if ADMIN:
            for number in cls.orders:
                request("DELETE", "/api/admin/orders/" + number, admin=True)

    def test_public_endpoints_have_expected_shapes(self):
        for path, kind, required in (
            ("/api/config", dict, "turnstile_site_key"),
            ("/api/prices", dict, "banner_cents"),
            ("/api/availability", dict, "unavailable"),
        ):
            with self.subTest(path=path):
                code, headers, body = request("GET", path)
                self.assertEqual(code, 200)
                self.assertTrue(headers.get("content-type", "").startswith("application/json"))
                self.assertEqual(headers.get("x-content-type-options"), "nosniff")
                value = json.loads(body)
                self.assertIsInstance(value, kind)
                self.assertIn(required, value)
        code, _, body = request("GET", "/api/gallery")
        self.assertEqual(code, 200)
        self.assertIsInstance(json.loads(body), (list, type(None)))

    def test_admin_list_and_gallery_write_require_access(self):
        for method, path, payload in (
            ("GET", "/api/admin/orders", None),
            ("PUT", "/api/admin/gallery", []),
        ):
            with self.subTest(path=path):
                code, headers, _ = request(method, path, payload)
                self.assertEqual(code, 403)
                self.assertIn("no-store", headers.get("cache-control", ""))

    def test_order_status_and_link_reissue_keep_pii_out_of_responses(self):
        order = self.place(self.day)
        path = "/api/orders/status"
        code, h, body = request("POST", path, {"token": order["status_token"]})
        self.assertEqual(code, 200)
        self.assertIn("no-store", h.get("cache-control", ""))
        self.assertIn(order["order_number"].encode(), body)
        for private in (self.marker, self.email, order["status_token"]):
            self.assertNotIn(private.encode(), body, "private fixture field reached status response")
        lookup = "/api/orders/lookup"
        body = {"order_number": order["order_number"], "turnstile_token": TURNSTILE}
        missing = request("POST", lookup, dict(body, email="unmatched@example.invalid"))
        found = request("POST", lookup, dict(body, email=self.email))
        self.assertEqual((missing[0], found[0]), (200, 200))
        self.assertEqual(json.loads(missing[2]), json.loads(found[2]))
        self.assertNotIn(order["status_token"].encode(), found[2])

    def test_default_confirmations_do_not_double_book_when_parallel(self):
        if not ADMIN:
            self.skipTest("no approved Access credential for local harness")
        day = (date.today() + timedelta(days=29)).isoformat()
        orders = [self.place(day), self.place(day)]
        barrier = threading.Barrier(2, timeout=10)

        def confirm(order):
            barrier.wait()
            return request(
                "PATCH", "/api/admin/orders/" + order["order_number"],
                {"status": "confirmed", "allow_double_booking": False}, admin=True,
            )[0]

        with ThreadPoolExecutor(max_workers=2) as pool:
            results = sorted(pool.map(confirm, orders))
        self.assertEqual(results, [200, 409], "default confirmation must claim a date exactly once")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--base", required=True)
    p.add_argument("--disposable", action="store_true")
    p.add_argument("--allow-partial", action="store_true", help="development only; not a UAT pass")
    a = p.parse_args()
    u = urlsplit(a.base)
    try:
        local = u.hostname == "localhost" or ipaddress.ip_address(u.hostname or "").is_loopback
    except ValueError:
        local = False
    if not a.disposable or not local or u.scheme != "http" or u.username or u.path not in ("", "/") or u.query or u.fragment:
        p.error("use an explicitly disposable HTTP Worker on loopback; no production or redirect")
    BASE = a.base.rstrip("/")
    TURNSTILE = environ.get("HOKSI_QA_TURNSTILE", "")
    ADMIN = environ.get("HOKSI_QA_ACCESS_ASSERTION", "")
    if not TURNSTILE:
        p.error("set the approved local Turnstile test token (don't print it)")
    r = unittest.TextTestRunner(verbosity=2).run(
        unittest.defaultTestLoader.loadTestsFromTestCase(WorkerContracts)
    )
    raise SystemExit(not r.wasSuccessful() or bool(r.skipped and not a.allow_partial))
