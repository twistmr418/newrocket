import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/newrocket/validation/openrocket/examples/Dual parachute deployment.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(8); report(d, "open")
    click(d, "#run")
    for i in range(80):
        time.sleep(3)
        if js(d, "return !!window.__state.check"): break
    report(d, "check"); print("map:", js(d, "return window.__state.map"), "modes:", js(d, "return [...document.querySelectorAll('.modes button')].map(b=>b.textContent+(b.getAttribute('aria-checked')==='true'?'*':''))"))
    shot(d, "70-model-heat")
    js(d, "document.querySelector('[data-map=stress]').click()"); time.sleep(2); shot(d, "71-model-stress")
    js(d, "document.querySelector('[data-map=heat]').click()")
    click(d, "[data-mode=flight]"); time.sleep(3)
    print("pauseAt:", js(d, "return window.__state.pauseAt"))
    shot(d, "72-director-start")
    for i in range(40):
        time.sleep(1)
        if js(d, "return window.__state.held"): break
        if i in (2, 5): shot(d, f"73-director-{i}")
    print("held:", js(d, "return window.__state.held"), "clock:", js(d, "return window.__state.clock"))
    print("moment:", js(d, "return document.getElementById('moment').innerText"))
    shot(d, "74-held")
    js(d, "document.getElementById('resume').click()"); time.sleep(5); shot(d, "75-resumed")
    report(d, "flight")
    # stress pause
    js(d, "document.querySelector('[data-map=stress]').click()")
    click(d, "[data-mode=model]"); time.sleep(1); click(d, "[data-mode=flight]"); time.sleep(3)
    print("stress pauseAt:", js(d, "return window.__state.pauseAt"))
    for i in range(30):
        time.sleep(1)
        if js(d, "return window.__state.held"): break
    shot(d, "76-held-stress"); print("moment:", js(d, "return document.getElementById('moment').innerText"))
    report(d, "stress flight")
finally: stop(d,procs)
