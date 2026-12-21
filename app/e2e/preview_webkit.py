"""The browser preview in WebKit, the engine behind Safari.

Starts `npm run preview:ui`, drives WebKitGTK's MiniBrowser through
WebKitWebDriver, and checks that the page opens the sample rocket, runs the
real physics, edits, and gets a motor list through the preview's own server
(from a stand-in for ThrustCurve.org)."""
import http.server, json, os, signal, subprocess, sys, threading, time
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions

APP = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
SHOTS = "/tmp/e2e/shots"
os.makedirs(SHOTS, exist_ok=True)
asked = []


class ThrustCurve(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        asked.append(self.path)
        reply = json.dumps({"results": [{
            "motorId": "test1", "manufacturer": "AeroTech", "manufacturerAbbrev": "AeroTech",
            "designation": "H999TEST", "commonName": "H999", "impulseClass": "H", "diameter": 29,
            "length": 200, "type": "SU", "avgThrustN": 999, "maxThrustN": 1200, "totImpulseNs": 300,
            "burnTimeS": 0.3, "dataFiles": 1, "totalWeightG": 300, "propWeightG": 150,
            "delays": "10", "availability": "regular"}]}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(reply)))
        self.end_headers()
        self.wfile.write(reply)

    def log_message(self, *a):
        pass


site = http.server.ThreadingHTTPServer(("127.0.0.1", 4599), ThrustCurve)
threading.Thread(target=site.serve_forever, daemon=True).start()
env = dict(os.environ, DISPLAY=":98", LIBGL_ALWAYS_SOFTWARE="1", WEBKIT_DISABLE_COMPOSITING_MODE="1",
           NR_THRUSTCURVE="http://127.0.0.1:4599", BROWSER="none")
quiet = dict(stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
procs = [
    subprocess.Popen(["Xvfb", ":98", "-screen", "0", "1440x900x24"], **quiet),
    subprocess.Popen(["npm", "run", "preview:ui"], cwd=APP, env=env, **quiet),
]
time.sleep(4)
procs.append(subprocess.Popen(["WebKitWebDriver", "--port=4447"], env=env, **quiet))
time.sleep(1)
driver = None
failed = []


def check(name, ok, note=""):
    print(("ok    " if ok else "FAILED"), name, note)
    if not ok:
        failed.append(name)


def until(code, seconds):
    end = time.time() + seconds
    while time.time() < end:
        v = driver.execute_script(code)
        if v:
            return v
        time.sleep(0.5)
    return None


def invoke(cmd, args=None):
    return driver.execute_async_script("""
      const [cmd, args, done] = arguments;
      window.__TAURI_INTERNALS__.invoke(cmd, args || {}).then((v) => done([true, v]), (e) => done([false, String(e)]));
    """, cmd, args or {})


try:
    o = ArgOptions()
    o.set_capability("browserName", "MiniBrowser")
    o.set_capability("webkitgtk:browserOptions", {
        "binary": "/usr/lib/x86_64-linux-gnu/webkit2gtk-4.1/MiniBrowser", "args": ["--automation"]})
    driver = webdriver.Remote("http://127.0.0.1:4447", options=o)
    driver.set_window_size(1440, 900)
    driver.set_script_timeout(90)
    t = time.time()
    driver.get("http://localhost:5174/?start=check")
    verdict = until("const v=document.getElementById('verdict');return v&&!v.hidden&&v.innerText", 90)
    check("opens the sample and checks it", bool(verdict), f"{verdict!r} after {time.time() - t:.0f} s")
    print("      engine:", driver.execute_script("return navigator.userAgent"))
    driver.save_screenshot(f"{SHOTS}/preview-webkit.png")
    check("draws in 3D", driver.execute_script(
        "const c=document.querySelector('canvas');return !!c&&c.width>300&&!!(c.getContext('webgl2'))"))
    ok, r = invoke("run_check", {"options": {"sim": 2, "around": 5}, "usePlugins": False})
    check("runs the physics", ok and len(r["report"]["parts"]) > 10, "" if ok else r)
    ok, r = invoke("flight", {"sim": 2})
    check("flies", ok, "" if ok else r)
    ok, r = invoke("search_motors", {"query": "H999", "diameter": None, "online": True})
    found = ok and any(m["designation"] == "H999TEST" for m in r["motors"])
    check("finds motors through the preview's server", found, "" if found else str(r)[:300])
    check("asks only for ThrustCurve's motor API", bool(asked) and all(p.startswith("/api/v1/") for p in asked), str(asked[:1]))
    site.shutdown()
    site.server_close()
    ok, r = invoke("search_motors", {"query": "K1234", "diameter": None, "online": True})
    check("says so when ThrustCurve can't be reached", ok and bool(r["offline"]), str(r["offline"] if ok else r))
finally:
    if driver:
        driver.quit()
    for p in procs:
        os.killpg(p.pid, signal.SIGTERM)
sys.exit(1 if failed else 0)
