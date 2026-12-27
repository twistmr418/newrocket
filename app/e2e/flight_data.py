import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(8)
    click(d, "[data-mode=flight]"); time.sleep(6)
    js(d, "document.getElementById('flightData').click()"); time.sleep(6)
    print("vars:", js(d, "return document.querySelectorAll('#dataDialog .fd-checks input').length"), "charts:", js(d, "return document.querySelectorAll('#dataDialog .fd-chart svg').length"))
    print("branches:", js(d, "return document.querySelector('#fdBranch') ? [...document.querySelectorAll('#fdBranch option')].map(o=>o.text) : null"))
    # hover the first chart
    js(d, """const s=document.querySelector('#dataDialog svg.fd-svg'); const r=s.getBoundingClientRect();
      s.dispatchEvent(new PointerEvent('pointermove',{clientX:r.left+r.width*0.3, clientY:r.top+40, bubbles:true}));""")
    time.sleep(0.5)
    print("tip:", js(d, "return document.querySelector('#dataDialog .fd-tip').innerText"))
    shot(d, "100-flight-data")
    js(d, "const s=document.getElementById('fdX'); s.value='mach_number'; s.dispatchEvent(new Event('change'))"); time.sleep(1)
    js(d, "const s=document.querySelector('select[data-y=\"1\"]'); s.value='drag_force'; s.dispatchEvent(new Event('change'))"); time.sleep(1)
    shot(d, "101-flight-data-mach")
    r = invoke(d, "export_flight_csv", {"sim": 0, "branch": 0, "keys": ["altitude", "mach_number", "stability", "air_temperature"], "imperial": True, "path": "/tmp/e2e/flight.csv"})
    print("export:", r)
    print(open("/tmp/e2e/flight.csv").read()[:600])
finally: stop(d,procs)
