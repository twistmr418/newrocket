import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
try:
    time.sleep(5); hook(d)
    js(d, "localStorage.setItem('nr.units','imperial')"); d.refresh(); time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6)
    print("design:", js(d, "return document.querySelector('#inspector .sub').innerText"))
    select_part(d, "Body tube"); time.sleep(1.5)
    print("length field:", js(d, "const i=document.getElementById('f-length');return i.value+' '+i.nextElementSibling.textContent"))
    js(d, "const i=document.getElementById('f-length'); i.value='12'; i.dispatchEvent(new Event('change'))"); time.sleep(4)
    print("stored:", js(d, "return window.__state.ws.parts.find(p=>p.name==='Body tube').properties.find(p=>p[0]==='length')[1]"))
    js(d, "document.getElementById('options').open=true"); time.sleep(0.5); shot(d, "94-units-imperial")
    js(d, "const s=document.getElementById('units'); s.value='metric'; s.dispatchEvent(new Event('change'))"); time.sleep(1)
    print("metric length:", js(d, "const i=document.getElementById('f-length');return i.value+' '+i.nextElementSibling.textContent"))
finally: stop(d,procs)
