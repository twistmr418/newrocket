import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog("/home/user/rocketcooker/validation/openrocket/examples/Pods--airframes and winglets.ork"); time.sleep(8)
    print("pods offsets:", js(d, "return window.__state.ws.geometry.parts.filter(p=>p.offsets).map(p=>[p.name,p.offsets.length])"))
    shot(d, "102-pods")
    click(d, "#open"); dialog("/home/user/rocketcooker/validation/openrocket/examples/Parallel booster staging.ork"); time.sleep(8)
    print("booster offsets:", js(d, "return window.__state.ws.geometry.parts.filter(p=>p.offsets).map(p=>[p.name,p.offsets.map(o=>o.map(v=>+v.toFixed(3)))])"))
    shot(d, "103-boosters")
finally: stop(d,procs)
