import sys, glob; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
ex = sorted(glob.glob("/home/user/rocketcooker/validation/openrocket/examples/*.ork"))
try:
    time.sleep(5); hook(d)
    for i, f in enumerate(ex[int(os.environ.get("FROM","0")):int(os.environ.get("TO","99"))]):
        js(d, "document.getElementById('toast').hidden=true")
        t00=time.time(); click(d, "#open"); dialog(f); time.sleep(1)
        while js(d,"return document.getElementById('fileName').textContent") != os.path.basename(f) and time.time()-t00<120: time.sleep(0.5)
        print("open took", round(time.time()-t00), flush=True); xshot(f"31-open-{i}")
        t0 = time.time(); open_toast = toast(d)
        click(d, "#run"); time.sleep(2); wait_idle(d, 300)
        # A quick check can finish after wait_idle looks: wait for the verdict.
        V = "const v=document.getElementById('verdict');return v.hidden?null:v.innerText"
        while js(d, V) is None and time.time() - t0 < 300: time.sleep(0.5)
        v = js(d, V)
        print(f"[{os.path.basename(f)}] open_toast={open_toast!r} verdict={v!r} {time.time()-t0:.0f}s check_toast={toast(d)!r}")
        errs = js(d, "return window.__errs.splice(0)")
        for e in errs: print("   JSERR", e)
        if i in (0, 7): shot(d, f"30-{i}")
finally: stop(d,procs)
