import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
OUT="/tmp/e2e-export.step"
if os.path.exists(OUT): os.remove(OUT)
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(8)
    js(d, "document.getElementById('exportMenu').open = true"); time.sleep(1); shot(d, "90-export-menu")
    print("export_step:", invoke(d, "export_step", {"path": OUT}))
    print("size", os.path.getsize(OUT) if os.path.exists(OUT) else None)
finally: stop(d,procs)
