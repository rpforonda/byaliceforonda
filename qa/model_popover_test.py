"""Exercise only the confirmation UI, with a local site and synthetic API response."""
import argparse
import ipaddress
from urllib.parse import urlsplit

from playwright.sync_api import expect, sync_playwright


def verify(browser, base, width):
    ctx = browser.new_context(viewport={"width": width, "height": 900}, service_workers="block")
    posts = []
    order = {
        "order_number": "HH-FIXTURE",
        "kind": "print3d",
        "status": "awaiting_feedback",
        "status_label": "Awaiting feedback",
        "created_at": "2026-12-05T08:00:00Z",
        "needed_by": "2027-01-20",
        "banner_size": None,
        "ball_type": None,
        "print_colors": ["red"],
        "rush": False,
        "messages": [],
        "proofs": [{
            "id": 17,
            "created_at": "2026-12-05T08:00:00Z",
            "note": "Synthetic model",
            "state": "pending",
            "content_type": "model/x-hoksi-mesh",
        }],
    }
    origin = urlsplit(base)

    def route(r):
        u = urlsplit(r.request.url)
        if (u.scheme, u.netloc) != (origin.scheme, origin.netloc):
            r.abort()
        elif u.path == "/api/orders/status" and r.request.method == "POST":
            assert r.request.post_data_json == {"token": "synthetic-model-popup"}
            r.fulfill(json=order)
        elif u.path.startswith("/api/"):
            if r.request.method == "POST":
                posts.append(u.path)
            r.fulfill(status=404, json={"error": "No fixture for this request"})
        elif r.request.method not in ("GET", "HEAD"):
            r.abort()
        else:
            r.continue_()

    ctx.route("**/*", route)
    page = ctx.new_page()
    try:
        page.goto(base + "/hoksi-haus/order-status#t=synthetic-model-popup",
                  wait_until="domcontentloaded")
        opener = page.get_by_role("button", name="Approve this model")
        popup = page.locator("#approve-model-17")
        expect(opener).to_be_visible()
        expect(opener).to_have_attribute("popovertarget", "approve-model-17")
        expect(popup).to_have_count(1)
        expect(popup).to_be_hidden()
        opener.click()
        expect(popup).to_be_visible()
        expect(popup).to_have_attribute("role", "alertdialog")
        expect(popup.get_by_role("button", name="approve the model")).to_be_visible()
        expect(page.locator("#sign-form-17")).to_have_count(1)
        expect(page.locator("#sign-form-17")).to_be_hidden()
        assert posts == [], f"opening the popover posted feedback: {posts}"
        popup.get_by_role("button", name="cancel").click()
        expect(popup).to_be_hidden()
        assert posts == [], f"cancel posted feedback: {posts}"
        opener.focus()
        page.keyboard.press("Enter")
        expect(popup).to_be_visible()
        page.keyboard.press("Escape")
        expect(popup).to_be_hidden()
        assert posts == [], f"Escape posted feedback: {posts}"
        print(f"PASS {width}px: model confirmation opens, cancels, and never posts early")
    finally:
        ctx.close()


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--base", required=True)
    args = ap.parse_args()
    u = urlsplit(args.base)
    try:
        loopback = u.hostname == "localhost" or ipaddress.ip_address(u.hostname or "").is_loopback
    except ValueError:
        loopback = False
    if (not loopback or u.scheme != "http" or u.username or u.password
            or u.path not in ("", "/") or u.query or u.fragment):
        ap.error("use a built site served over HTTP on loopback")
    with sync_playwright() as pw:
        browser = pw.chromium.launch()
        try:
            for width in (390, 1440):
                verify(browser, args.base.rstrip("/"), width)
        finally:
            browser.close()
