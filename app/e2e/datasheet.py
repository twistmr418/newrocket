import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
OUT1="/tmp/e2e-sheet-plain.md"; OUT2="/tmp/e2e-sheet-checked.md"
for p in (OUT1, OUT2):
    if os.path.exists(p): os.remove(p)
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6)
    print("plain returns checked =", invoke(d, "export_datasheet", {"path": OUT1}))
    click(d, "#run"); wait_idle(d, 200); time.sleep(2)
    js(d, "document.getElementById('exportMenu').open=true"); time.sleep(0.5)
    click(d, "#sheetBtn"); dialog(OUT2, save=True); time.sleep(3)
    print("checked toast:", toast(d))
    for p in (OUT1, OUT2):
        t = open(p).read() if os.path.exists(p) else ""
        print(p, len(t), "Check:" in t, t.count("\n### "))
finally: stop(d,procs)
