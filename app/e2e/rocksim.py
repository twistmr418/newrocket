# Opens a RockSim file, checks it, saves it as a .ork and exports a RockSim copy.
import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os, shutil
d, procs = start()
SRC = "/home/user/rocketcooker/validation/rocksim/TubeFins1.rkt"
RKT = "/tmp/e2e-rocksim/TubeFins1.rkt"
ORK = "/tmp/e2e-rocksim/TubeFins1.ork"
COPY = "/tmp/e2e-rocksim/copy.rkt"
shutil.rmtree("/tmp/e2e-rocksim", ignore_errors=True); os.makedirs("/tmp/e2e-rocksim")
shutil.copy(SRC, RKT)
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(RKT); time.sleep(4)
    print("file", js(d, "return document.getElementById('fileName').textContent"))
    print("parts", js(d, "return document.querySelectorAll('#tree li').length"))
    print("flights", js(d, "return [...document.querySelectorAll('#sim option')].map(o=>o.textContent)"))
    shot(d, "95-rocksim-open")
    # No internet here for ThrustCurve: give the app OpenRocket's motor database.
    DB = "/tmp/or-src/openrocket/core/src/main/resources/datafiles/thrustcurves/initial_motors.db"
    if os.path.exists(DB): print("motors", invoke(d, "add_motor_files", {"paths": [DB]})[0])
    click(d, "#run"); time.sleep(2); wait_idle(d, 300)
    V = "const v=document.getElementById('verdict');return v.hidden?null:v.innerText"
    t0 = time.time()
    while js(d, V) is None and time.time() - t0 < 300: time.sleep(0.5)
    print("verdict", js(d, V))
    shot(d, "96-rocksim-checked")
    print("save ork", invoke(d, "save_design", {"path": ORK})[0], os.path.exists(ORK))
    print("export rkt", invoke(d, "save_design", {"path": COPY})[0], os.path.exists(COPY))
    print("file after", js(d, "return document.getElementById('fileName').textContent"))
    print("copy reads back:", "<RockSimDocument>" in open(COPY).read())
    errs = js(d, "return window.__errs.splice(0)")
    for e in errs: print("   JSERR", e)
finally: stop(d, procs)
