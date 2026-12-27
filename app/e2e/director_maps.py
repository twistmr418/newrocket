import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(8); report(d, "open")
    for i in range(30):
        if js(d, "return !document.getElementById('run').disabled"): break
        time.sleep(1)
    click(d, "#run")
    for i in range(80):
        time.sleep(3)
        if js(d, "return !!window.__state.check"): break
    report(d, "check"); print("map:", js(d, "return window.__state.map"), "modes:", js(d, "return [...document.querySelectorAll('.modes button')].map(b=>b.textContent+(b.getAttribute('aria-checked')==='true'?'*':''))"))
    shot(d, "70-model-heat")
    js(d, "document.querySelector('[data-map=stress]').click()"); time.sleep(2); shot(d, "71-model-stress")
    js(d, "document.querySelector('[data-map=heat]').click()")
    click(d, "[data-mode=flight]"); time.sleep(3)
    print("camera:", js(d, "return window.__stage.camMode")); shot(d, "71b-film")
    js(d, "document.querySelector('[data-cam=director]').click()"); time.sleep(1)
    print("waits for play:", js(d, "return !window.__state.playing"), "clock:", js(d, "return document.getElementById('clock').textContent"))
    print("pauseAt:", js(d, "return window.__state.pauseAt"))
    click(d, "#play")
    shot(d, "72-director-start")
    for i in range(40):
        time.sleep(1)
        if js(d, "return window.__state.held"): break
        if i in (2, 5): shot(d, f"73-director-{i}")
    print("held:", js(d, "return window.__state.held"), "clock:", js(d, "return window.__state.clock"))
    print("moment:", js(d, "return document.getElementById('moment').innerText"))
    shot(d, "74-held")
    print("clock at hold:", js(d, "return document.getElementById('clock').textContent"))
    js(d, "document.getElementById('resume').click()"); time.sleep(5); shot(d, "75-resumed")
    for i in range(40):
        time.sleep(1)
        if "to landing" in js(d, "return document.getElementById('clock').textContent"): break
    print("after apogee:", js(d, "return document.getElementById('clock').textContent")); shot(d, "75b-fast-forward")
    report(d, "flight")
    # stress pause
    js(d, "document.querySelector('[data-map=stress]').click()")
    click(d, "[data-mode=model]"); time.sleep(1); click(d, "[data-mode=flight]"); time.sleep(3); click(d, "#play")
    print("stress pauseAt:", js(d, "return window.__state.pauseAt"))
    for i in range(30):
        time.sleep(1)
        if js(d, "return window.__state.held"): break
    shot(d, "76-held-stress"); print("moment:", js(d, "return document.getElementById('moment').innerText"))
    report(d, "stress flight")
finally: stop(d,procs)
