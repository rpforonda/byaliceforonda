"""Browser smoke checks against a built local site; no production submissions."""
import argparse
import ipaddress
from urllib.parse import urlsplit

from playwright.sync_api import sync_playwright


ROUTES = ("/", "/about", "/collaborate", "/book", "/freebies",
          "/freebies/cosmic-dash", "/hoksi-haus", "/hoksi-haus/order-status", "/privacy", "/shop")


def verify(base, browser, width, height):
    ctx = browser.new_context(viewport={"width": width, "height": height})
    # This suite verifies only local application assets. Staging bindings and
    # third-party services must be verified separately with synthetic data.
    blocked_external = set()
    origin = urlsplit(base).netloc

    def route(r):
        u = urlsplit(r.request.url)
        if u.scheme in ("http", "https") and u.netloc != origin:
            blocked_external.add(u.netloc)
            r.abort()
        else:
            r.continue_()

    ctx.route("**/*", route)
    page = ctx.new_page()
    problems = []
    page.on("pageerror", lambda _: problems.append("JavaScript exception"))
    page.on("response", lambda r: problems.append("local 5xx response")
            if urlsplit(r.url).netloc == origin and r.status >= 500 else None)

    try:
        for path in ROUTES:
            problems.clear()
            response = page.goto(base + path, wait_until="domcontentloaded", timeout=15000)
            assert response and response.status == 200, f"{path}: expected HTTP 200"
            page.locator("main").first.wait_for(state="visible")
            assert page.title().strip(), f"{path}: empty title"
            assert page.locator("html").get_attribute("lang"), f"{path}: no language declared"
            page.wait_for_load_state("load")
            if path != "/freebies/cosmic-dash":
                scroll = page.evaluate("document.documentElement.scrollWidth - window.innerWidth")
                assert scroll <= 2, f"{path}: viewport has horizontal page overflow"
            assert not problems, f"{path}: {problems}"
            print(f"PASS {width}x{height} {path}")

        page.goto(base + "/", wait_until="load")
        page.keyboard.press("Tab")
        assert page.evaluate("document.activeElement !== document.body"), "no focusable control"
        # Status page must be usable without a customer link.
        page.goto(base + "/hoksi-haus/order-status", wait_until="load")
        assert page.get_by_role("textbox").count() > 0, "no recovery form control"
        print(f"PASS {width}x{height} initial keyboard focus and link-recovery form")
    finally:
        ctx.close()

    if blocked_external:
        print(f"NOT RUN {width}x{height}: third-party requests blocked ({len(blocked_external)} origins)")


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("--base", required=True)
    a = p.parse_args()
    u = urlsplit(a.base)
    try:
        local = u.hostname == "localhost" or ipaddress.ip_address(u.hostname or "").is_loopback
    except ValueError:
        local = False
    if not local or u.scheme != "http" or u.username or u.path not in ("", "/") or u.query or u.fragment:
        p.error("provide a built site served via HTTP on loopback")
    with sync_playwright() as pw:
        b = pw.chromium.launch()
        try:
            verify(a.base.rstrip("/"), b, 390, 844)
            verify(a.base.rstrip("/"), b, 1440, 900)
        finally:
            b.close()
