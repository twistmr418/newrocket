import subprocess, time, os, sys, json
from selenium import webdriver
from selenium.webdriver.common.options import ArgOptions
from selenium.webdriver.common.by import By

APP = "/home/user/rocketcooker/target/debug/nr-app"
SHOTS = "/tmp/e2e/shots"; os.makedirs(SHOTS, exist_ok=True)
_driver = None

def start(args=None):
    # A run cut short leaves WebKitWebDriver holding its one session.
    subprocess.run(["pkill", "-f", "WebKitWebDriver --port=4445"], check=False)
    env = dict(os.environ, DISPLAY=":99", WEBKIT_DISABLE_COMPOSITING_MODE="1", LIBGL_ALWAYS_SOFTWARE="1")
    xv = subprocess.Popen(["Xvfb", ":99", "-screen", "0", "1440x900x24"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1)
    td = subprocess.Popen([os.path.expanduser("~/.cargo/bin/tauri-driver")], env=env, stdout=open("/tmp/e2e/td.log","w"), stderr=subprocess.STDOUT)
    time.sleep(2)
    o = ArgOptions()
    o.set_capability("browserName", "wry")
    o.set_capability("tauri:options", {"application": APP, "args": args or []})
    d = webdriver.Remote("http://127.0.0.1:4444", options=o)
    d.set_window_size(1440, 900)
    global _driver
    _driver = d
    return d, [td, xv]

def stop(d, procs):
    try: d.quit()
    except Exception: pass
    for p in procs: p.kill()
    subprocess.run(["pkill", "-f", "WebKitWebDriver --port=4445"], check=False)

def js(d, code, *a):
    return d.execute_script(code, *a)

def shot(d, name):
    d.save_screenshot(f"{SHOTS}/{name}.png")

def toast(d):
    return js(d, "const t=document.getElementById('toast');return t&&!t.hidden?t.textContent:null")

def invoke(d, cmd, args=None):
    # Call the backend like the UI does, returning [ok, value].
    return d.execute_async_script("""
      const [cmd,args,done]=arguments;
      window.__TAURI_INTERNALS__.invoke(cmd,args||{}).then(v=>done([true,v]),e=>done([false,String(e)]));
    """, cmd, args or {})

def hook(d, _unused=None):
    js(d, """window.__errs=[];
      addEventListener('error',e=>__errs.push('error: '+e.message));
      addEventListener('unhandledrejection',e=>__errs.push('rejection: '+String(e.reason)));
      window.__toasts=[];
      new MutationObserver(()=>{const t=document.getElementById('toast');if(!t.hidden&&t.textContent!==__toasts[__toasts.length-1])__toasts.push(t.textContent)}).observe(document.getElementById('toast'),{attributes:true,childList:true,subtree:true,characterData:true});""")

def _dialog_open(env):
    r = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^(Open|Save|Choose|Select).*"], env=env, capture_output=True, text=True)
    return bool(r.stdout.strip())

def _opened(path, secs=60):
    """Wait until the design just picked is the one on screen: without a GPU, drawing it takes a while."""
    stem, ext = os.path.splitext(os.path.basename(path))
    if ext.lower() not in (".ork", ".rkt", ".toml"): return
    t = time.time()
    while time.time() - t < secs:
        if js(_driver, "const f=document.getElementById('fileName');return !!f&&f.textContent.startsWith(arguments[0])&&!!document.querySelector('#partList button')", stem): return
        time.sleep(0.3)
    print(f"   ({stem} did not open within {secs} s)")

def dialog(path, wait=2.5, save=False):
    """Answer a GTK file dialog: paste the path (typing races its autocompletion), retrying until it closes."""
    env = dict(os.environ, DISPLAY=":99")
    time.sleep(wait)
    subprocess.run(["xclip", "-selection", "clipboard"], input=path.encode(), env=env)
    for attempt in range(4):
        w = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^(Open|Save|Choose|Select).*"], env=env, capture_output=True, text=True).stdout.split()
        if not w and attempt > 0: return
        if w: subprocess.run(["xdotool", "windowfocus", w[-1]], env=env, stderr=subprocess.DEVNULL); time.sleep(0.3)
        if not save:
            subprocess.run(["xdotool", "key", "ctrl+l"], env=env); time.sleep(0.8)
        subprocess.run(["xdotool", "key", "ctrl+a"], env=env); time.sleep(0.3)
        subprocess.run(["xdotool", "key", "ctrl+v"], env=env); time.sleep(0.8)
        subprocess.run(["xdotool", "key", "Return"], env=env); time.sleep(1.5)
        if not _dialog_open(env):
            if not save: _opened(path)
            return
    print("   (dialog did not close)")

def xshot(name):
    subprocess.run(["import", "-window", "root", f"{SHOTS}/{name}.png"], env=dict(os.environ, DISPLAY=":99"))

def report(d, label):
    errs = js(d, "return window.__errs")
    calls = []
    ts = js(d, "return window.__toasts.splice(0)")
    print(f"--- {label}: toasts={ts!r}")
    for c in calls: print("   call", c)
    for e in errs: print("   JSERR", e)
    js(d, "window.__errs.length=0")

def click(d, css):
    d.find_element(By.CSS_SELECTOR, css).click()

def select_part(d, name):
    # The list is drawn again whenever a check ends, so find and click the row
    # in one step instead of holding on to rows that may be gone.
    hit = js(d, """const b=[...document.querySelectorAll('#partList button')].find(b=>b.querySelector('.nm').textContent===arguments[0]);
        if(!b) return false; if(b.getAttribute('aria-selected')!=='true') b.click(); return true""", name)
    if not hit: raise Exception("no part "+name)
    time.sleep(1); return True

def choose(d, css, value):
    js(d, "const s=document.querySelector(arguments[0]);s.value=arguments[1];s.dispatchEvent(new Event('change',{bubbles:true}))", css, value)

def wait_idle(d, secs=120):
    t=time.time()
    while time.time()-t<secs:
        if not js(d,"const r=document.getElementById('run');return r.classList.contains('busy')"): return
        time.sleep(1)

def set_input(d, css, value):
    """Type a value into a field and commit it (change event), as a user does."""
    js(d, "const e=document.querySelector(arguments[0]);e.focus();e.value=arguments[1];e.dispatchEvent(new Event('input',{bubbles:true}));e.dispatchEvent(new Event('change',{bubbles:true}))", css, value)
