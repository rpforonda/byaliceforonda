#!/usr/bin/env python3
"""Offline built-site smoke: python3 -I qa/cosmic_dash_browser_test.py dist.

Requires matching Chrome/Chromium and chromedriver on PATH (or CHROME_BIN and
CHROMEDRIVER). Standard library only. Uses the real hydrated game, real browser
input through Chrome's CDP, and controlled share promises, not a native share
sheet or a physical touch device. No requests to the production site.
"""
import contextlib
import functools
import http.server
import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request

ROUTE = "/freebies/cosmic-dash"
CANVAS = '[aria-label="Crosby\'s Cosmic Dash game"] canvas'
DRIVER_HTTP = urllib.request.build_opener(urllib.request.ProxyHandler({}))


def require(condition, message):
    if not condition:
        raise AssertionError(message)


class BuiltHandler(http.server.SimpleHTTPRequestHandler):
    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        if parsed.path == ROUTE:
            self.path = ROUTE + ".html"
        super().do_GET()

    def log_message(self, *_):
        pass


def wait_for(label, predicate, timeout=15):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        value = predicate()
        if value:
            return value
        time.sleep(0.08)
    raise AssertionError(f"Timed out: {label}")


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Browser:
    def __init__(self, port):
        self.port = port
        self.sid = None

    def request(self, verb, path, data=None):
        payload = None if data is None else json.dumps(data).encode()
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=payload, method=verb, headers={"Content-Type": "application/json"},
        )
        try:
            with DRIVER_HTTP.open(req, timeout=15) as r:
                response = json.load(r)
        except urllib.error.HTTPError as e:
            raise AssertionError(f"WebDriver {verb} {path}: {e.read().decode()[:1000]}") from e
        value = response["value"]
        if isinstance(value, dict) and "error" in value:
            raise AssertionError(f"WebDriver {path}: {value}")
        return value

    def session(self, chrome):
        options = {
            "args": [
                "--headless=new", "--window-size=460,900", "--disable-dev-shm-usage",
                "--disable-background-networking", "--no-first-run",
                "--proxy-server=http://127.0.0.1:9",
                "--proxy-bypass-list=localhost;127.0.0.1",
            ],
        }
        if chrome:
            options["binary"] = chrome
        value = self.request("POST", "/session", {
            "capabilities": {"alwaysMatch": {
                "browserName": "chrome", "pageLoadStrategy": "normal",
                "goog:chromeOptions": options,
            }},
        })
        self.sid = value["sessionId"]
        self.command("POST", "/timeouts", {"script": 10000, "pageLoad": 30000})

    def command(self, method, path, data=None):
        return self.request(method, f"/session/{self.sid}{path}", data)

    def js(self, script, *args):
        return self.command("POST", "/execute/sync", {"script": script, "args": args})

    def cdp(self, command, **params):
        return self.command("POST", "/goog/cdp/execute", {
            "cmd": command, "params": params,
        })

    def nav(self, url):
        self.command("POST", "/url", {"url": url})
        wait_for("canonical built page", lambda: self.js(
            "return location.pathname === arguments[0] && !!document.querySelector(arguments[1]);",
            ROUTE, CANVAS,
        ))
        # Wait for the actual engine canvas to be sized, not just the SSR element.
        # A successful real tap below is the required positive hydration control.
        wait_for("sized engine canvas", lambda: self.js(
            "let c=document.querySelector(arguments[0]); return c.width>300 && c.height>0;",
            CANVAS,
        ))
        self.js("""
          const c = document.querySelector(arguments[0]);
          c.scrollIntoView({block: 'center', inline: 'nearest'});
          window.__dashPointerEvents = [];
          for (const kind of ['pointerdown', 'pointermove', 'pointerup',
                              'pointercancel', 'gotpointercapture', 'lostpointercapture']) {
            c.addEventListener(kind, e => window.__dashPointerEvents.push({
              kind, x:e.clientX, y:e.clientY, pointer:e.pointerType,
              trusted:e.isTrusted, id:e.pointerId
            }), true);
          }
        """, CANVAS)

    def position(self):
        # Upper left of the canvas, away from chooser and crash-screen buttons.
        return self.js("""
          let c=document.querySelector(arguments[0]);
          c.scrollIntoView({block:'center',inline:'nearest'});
          let r=c.getBoundingClientRect();
          let x=Math.round(r.left+r.width*0.14), y=Math.round(r.top+r.height*0.10);
          if(document.elementFromPoint(x,y)!==c ||
             document.elementFromPoint(x,y+40)!==c) throw Error('canvas input point obscured');
          return [x,y];
        """, CANVAS)

    def mode(self):
        return self.js("return getComputedStyle(document.querySelector(arguments[0])).touchAction;", CANVAS)

    def over(self):
        return self.js("""
          const b=document.querySelector('.share-btn');
          return !!b && !!b.parentElement.textContent.includes('You scored');
        """)

    def touch(self, kind, x=None, y=None):
        points = [] if x is None else [{"x": x, "y": y, "id": 1}]
        self.cdp("Input.dispatchTouchEvent", type=kind, touchPoints=points)

    def tap(self):
        x, y = self.position()
        self.touch("touchStart", x, y)
        self.touch("touchEnd")
        wait_for("stationary touch starts hydrated game", lambda: self.mode() == "none", 10)

    def events(self):
        return self.js("return window.__dashPointerEvents.splice(0);")

    def close(self):
        if self.sid is not None:
            self.command("DELETE", "")


def prove_gesture(browser, pointer, kinds):
    events = browser.events()
    seen = [e["kind"] for e in events if e["trusted"] and e["pointer"] == pointer]
    require(all(k in seen for k in kinds), f"missing trusted {pointer} events: {kinds}; got {seen}; all events: {events}")
    return events


def stayed_ready(browser, label):
    # A false negative must not be credited merely because the canvas never hydrated.
    # Keep the observation shorter than a full natural run, and verify no score screen.
    until = time.monotonic() + 0.55
    while time.monotonic() < until:
        require(browser.mode() == "manipulation" and not browser.over(), label)
        time.sleep(0.05)


def click_share(browser):
    # Real browser mouse click, not an invocation of the component handler.
    x, y = browser.js("""
      let b=document.querySelector('.share-btn');
      if(!b) throw Error('no score share button');
      b.scrollIntoView({block:'center'});
      let r=b.getBoundingClientRect();
      let x=Math.round(r.left+r.width/2), y=Math.round(r.top+r.height/2);
      if(!b.contains(document.elementFromPoint(x,y))) throw Error('share button obscured');
      return [x,y];
    """)
    browser.cdp("Input.dispatchMouseEvent", type="mousePressed", x=x, y=y, button="left", clickCount=1)
    browser.cdp("Input.dispatchMouseEvent", type="mouseReleased", x=x, y=y, button="left", clickCount=1)


def positive_touch(browser, url):
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.nav(url)
    browser.tap()
    prove_gesture(browser, "touch", ["pointerdown", "pointerup"])
    print("PASS positive real touch starts hydrated game", flush=True)


def scroll_drag(browser, url):
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.nav(url)
    x, y = browser.position()
    browser.touch("touchStart", x, y)
    browser.touch("touchMove", x, y+40)
    browser.touch("touchMove", x, y)
    browser.touch("touchEnd")
    events = prove_gesture(browser, "touch", ["pointerdown"])
    require(any(e["trusted"] and e["pointer"] == "touch" and
                e["kind"] in ("pointerup", "pointercancel") for e in events),
            "touch drag never ended")
    stayed_ready(browser, "touch drag unexpectedly started")
    browser.tap()
    print("PASS drag/scroll does not start; fresh tap works", flush=True)


def returned_drag(browser, url):
    # Also require a complete trusted away-and-back move/up sequence. A browser
    # may cancel a scroll gesture rather than delivering both touch moves.
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=False)
    browser.nav(url)
    x, y = browser.position()
    browser.cdp("Input.dispatchMouseEvent", type="mousePressed", x=x, y=y, button="left", clickCount=1)
    browser.cdp("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y+40, button="left", buttons=1)
    browser.cdp("Input.dispatchMouseEvent", type="mouseMoved", x=x, y=y, button="left", buttons=1)
    browser.cdp("Input.dispatchMouseEvent", type="mouseReleased", x=x, y=y, button="left", clickCount=1)
    events = prove_gesture(browser, "mouse", ["pointerdown","pointermove","pointerup"])
    moves = [e["y"] for e in events if e["trusted"] and e["pointer"]=="mouse" and e["kind"]=="pointermove"]
    require(len(moves)>=2 and max(moves)>=y+35 and abs(moves[-1]-y)<=2, "missing away-and-back mouse trace")
    stayed_ready(browser, "returned drag unexpectedly started")
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.tap()
    print("PASS complete away/back pointer drag does not start", flush=True)


def cancelled_touch(browser, url):
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.nav(url)
    x, y = browser.position()
    browser.touch("touchStart", x, y)
    browser.touch("touchCancel")
    prove_gesture(browser, "touch", ["pointerdown", "pointercancel"])
    stayed_ready(browser, "cancelled touch unexpectedly started")
    browser.tap()
    print("PASS trusted cancellation does not start; fresh tap works", flush=True)


def capture_loss(browser, url):
    # Use a real mouse pointer instead of touch implicit capture, which Chrome
    # did not report in the earlier CI run. Require the capture to have taken
    # effect before release, not just a pending setPointerCapture request.
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=False)
    browser.nav(url)
    x, y = browser.position()
    browser.cdp("Input.dispatchMouseEvent", type="mousePressed", x=x, y=y,
                button="left", clickCount=1, buttons=1)
    try:
        browser.cdp("Input.dispatchMouseEvent", type="mouseMoved", x=x+2, y=y,
                    button="left", buttons=1)
        wait_for("browser gotpointercapture", lambda: browser.js("""
          return window.__dashPointerEvents.some(e=>
            e.kind==='gotpointercapture' && e.pointer==='mouse' && e.trusted);
        """), 3)
        browser.js("""
          const c=document.querySelector(arguments[0]);
          const event=window.__dashPointerEvents.find(e=>
            e.kind==='gotpointercapture' && e.pointer==='mouse' && e.trusted);
          if(!event || !c.hasPointerCapture(event.id)) throw Error('no active mouse capture');
          c.releasePointerCapture(event.id);
          if(c.hasPointerCapture(event.id)) throw Error('mouse capture did not release');
        """, CANVAS)
        browser.cdp("Input.dispatchMouseEvent", type="mouseMoved", x=x+4, y=y,
                    button="left", buttons=1)
        wait_for("browser lostpointercapture before release", lambda: browser.js("""
          return window.__dashPointerEvents.some(e=>
            e.kind==='lostpointercapture' && e.pointer==='mouse' && e.trusted);
        """), 3)
    finally:
        browser.cdp("Input.dispatchMouseEvent", type="mouseReleased", x=x+4, y=y,
                    button="left", clickCount=1, buttons=0)
    events = prove_gesture(browser, "mouse", [
        "pointerdown", "gotpointercapture", "lostpointercapture", "pointerup"
    ])
    kinds = [e["kind"] for e in events if e["trusted"] and e["pointer"]=="mouse"]
    require(kinds.index("gotpointercapture") < kinds.index("lostpointercapture") <
            kinds.index("pointerup"), f"wrong capture sequence: {events}")
    stayed_ready(browser, "lost capture unexpectedly started")
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.tap()
    print("PASS actual mouse pointer capture loss; fresh touch works", flush=True)


def share_overlap(browser, url):
    browser.cdp("Emulation.setTouchEmulationEnabled", enabled=True, maxTouchPoints=5)
    browser.nav(url)
    browser.tap()
    # Real gameplay: leave the running character alone until an actual collision.
    # All asynchronous share outcomes are controlled locally; no share target,
    # clipboard data, file save or native share sheet leaves the fixture.
    browser.js("""
      window.__dashShares=[]; window.__dashDownloads=[]; window.__dashCopies=[];
      Object.defineProperty(navigator,'share',{configurable:true,value:data=>
        new Promise((resolve,reject)=>window.__dashShares.push({data,resolve,reject}))});
      Object.defineProperty(navigator,'canShare',{configurable:true,value:()=>true});
      Object.defineProperty(navigator,'clipboard',{configurable:true,value:{
        writeText:text=>{window.__dashCopies.push(text);return Promise.resolve();}
      }});
      const click=HTMLAnchorElement.prototype.click;
      HTMLAnchorElement.prototype.click=function(){
        if(this.hasAttribute('download')) {window.__dashDownloads.push(this.download);return;}
        return click.call(this);
      };
    """)
    wait_for("first actual crash and score", browser.over, 45)
    click_share(browser)
    wait_for("first share promise", lambda: browser.js("return __dashShares.length===1;"), 20)
    click_share(browser)
    time.sleep(0.25)
    require(browser.js("return __dashShares.length===1;"), "duplicate same-score share")
    time.sleep(0.55)
    browser.tap()
    wait_for("second actual crash and score", browser.over, 45)
    click_share(browser)
    wait_for("second share while first pending", lambda: browser.js("return __dashShares.length===2;"), 20)
    browser.js("__dashShares[0].reject(new Error('controlled stale failure'));")
    # Flush promise continuations and two animation frames before reading.
    browser.command("POST", "/execute/async", {"script":
        "const done=arguments[arguments.length-1]; setTimeout(()=>requestAnimationFrame(()=>requestAnimationFrame(done)),150);",
        "args": []})
    state = browser.js("""
      const b=document.querySelector('.share-btn');
      return {feedback:b.parentElement.querySelector('[aria-live]').textContent.trim(),
              downloads:__dashDownloads.length,copies:__dashCopies.length,
              shares:__dashShares.length};
    """)
    require(state=={"feedback":"","downloads":0,"copies":0,"shares":2},
            f"old share affected current score: {state}")
    click_share(browser)
    time.sleep(0.25)
    require(browser.js("return __dashShares.length===2;"), "old answer cleared newer share guard")
    browser.js("__dashShares[1].reject(new Error('controlled current failure'));")
    wait_for("current rejection gives its own feedback", lambda: browser.js("""
      let b=document.querySelector('.share-btn');
      return b.parentElement.querySelector('[aria-live]').textContent.trim().length>0 &&
             (__dashDownloads.length+__dashCopies.length)===1;
    """), 10)
    print("PASS stale controlled share rejection and current positive control", flush=True)

def run_smoke(browser, url):
    failures = []
    for check in (positive_touch, scroll_drag, returned_drag, cancelled_touch, capture_loss, share_overlap):
        try:
            check(browser, url)
        except Exception as exc:
            failures.append(f"{check.__name__}: {exc}")
            print(f"FAIL {failures[-1]}", flush=True)
    require(not failures, "\n".join(failures))


def main():
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    dist = Path(sys.argv[1]).resolve(strict=True)
    require((dist / "freebies/cosmic-dash.html").is_file(), "missing exact built route file")
    driver = os.environ.get("CHROMEDRIVER") or shutil.which("chromedriver")
    chrome = os.environ.get("CHROME_BIN") or shutil.which("google-chrome") or shutil.which("chromium")
    require(driver, "chromedriver is required (no install attempted)")
    handler = functools.partial(BuiltHandler, directory=str(dist))
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler) as server:
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        port = free_port()
        child = subprocess.Popen([driver, f"--port={port}", "--allowed-ips=127.0.0.1"],
                                 stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        browser = Browser(port)
        try:
            def ready():
                require(child.poll() is None, "chromedriver exited")
                try:
                    return browser.request("GET", "/status").get("ready") is True
                except (urllib.error.URLError, ConnectionError):
                    return False
            wait_for("local chromedriver", ready, 10)
            browser.session(chrome)
            run_smoke(browser, f"http://127.0.0.1:{server.server_port}{ROUTE}")
        finally:
            with contextlib.suppress(Exception):
                browser.close()
            child.terminate()
            try:
                child.wait(timeout=10)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait(timeout=10)
            server.shutdown()
            thread.join(timeout=5)
    print("Cosmic Dash browser smoke: PASS (browser input + controlled promises only)")


if __name__ == "__main__":
    main()
