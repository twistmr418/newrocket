import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6); report(d, "open")
    # CSV import
    choose(d, "#sim", "import"); dialog("/home/user/rocketcooker/validation/openrocket/flights/dual-parachute-si.csv"); time.sleep(5); report(d, "csv import")
    print("flights:", js(d, "return [...document.querySelectorAll('#sim option')].map(o=>o.value+':'+o.textContent)"))
    xshot("39-after-csv")
    print("verdict:", js(d, "return document.getElementById('verdict').innerText"))
    shot(d, "40-csv-check")
    pass
    pass
    pass
    click(d, "[data-mode=model]"); time.sleep(2)
    # STEP import into the first body tube
    names = js(d, "return [...document.querySelectorAll('#partList .nm')].map(e=>e.textContent)")
    tube = next(n for n in names if 'tube' in n.lower() or 'body' in n.lower())
    print("into:", tube)
    select_part(d, tube)
    choose(d, "#addInside", "step"); xshot("43b-stepfile"); dialog("/tmp/cad/av-sled.step"); time.sleep(12); report(d, "step read")
    shot(d, "44-step-dialog")
    print("step dlg open:", js(d, "return document.getElementById('stepDialog').open"), js(d, "return document.getElementById('stRead')?.innerText"))
    js(d, "document.getElementById('stAdd').click()")
    for i in range(60):
        time.sleep(3)
        if not js(d, "return document.getElementById('stepDialog').open"): print("dialog closed after", 3*(i+1), "s"); break
    report(d, "step add")
    click(d, "[data-mode=xray]"); time.sleep(3); shot(d, "45-step-xray")
    print("panel:", js(d, "return document.getElementById('inspector').innerText")[:300])
    click(d, "#saveAs"); dialog("/tmp/e2e/dual-step.ork", save=True); time.sleep(4); report(d, "save")
    click(d, "#open"); dialog("/tmp/e2e/dual-step.ork"); time.sleep(10); report(d, "reopen")
    print("parts:", js(d, "return [...document.querySelectorAll('#partList .kd')].map(e=>e.textContent).filter(t=>t=='3D print')"))
    click(d, "[data-mode=xray]"); time.sleep(3); shot(d, "46-reopen-xray")
finally: stop(d,procs)
