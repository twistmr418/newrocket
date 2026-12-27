import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(8)
    js(d, "document.getElementById('anOpen').click()"); time.sleep(4)
    print("analysis open:", js(d, "return document.getElementById('analysisDialog').open"))
    print(js(d, "return document.querySelector('.an-table tfoot').innerText"))
    shot(d, "98-analysis")
    js(d, "const s=document.getElementById('anMach'); s.value='1.2'; s.dispatchEvent(new Event('change'))"); time.sleep(4)
    print("at 1.2:", js(d, "return document.querySelector('.an-table tfoot').innerText"))
    js(d, "document.getElementById('anClose').click()"); time.sleep(1)
    L0 = js(d, "return window.__state.ws.length")
    js(d, "document.getElementById('scalePct').value='50'; document.getElementById('scaleGo').click()"); time.sleep(8)
    print("length", L0, "->", js(d, "return window.__state.ws.length"))
    shot(d, "99-scaled")
finally: stop(d,procs)
