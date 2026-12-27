import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
W="window.__state.ws"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(7)
    js(d, "getSelection().removeAllRanges()")
    select_part(d, "Nose cone"); time.sleep(1.5)
    js(d, "document.getElementById('pickPreset').click()"); time.sleep(3)
    print("count:", js(d, "return document.getElementById('catCount').innerText"))
    print("first:", js(d, "return [...document.querySelectorAll('#catList li')].slice(0,3).map(l=>l.innerText.replace(/\\n/g,' | '))"))
    shot(d, "108-catalogue")
    js(d, "const q=document.getElementById('catQ'); q.value='estes BNC-20'; q.dispatchEvent(new Event('input'))"); time.sleep(2)
    print("search:", js(d, "return [...document.querySelectorAll('#catList li')].slice(0,3).map(l=>l.innerText.replace(/\\n/g,' | '))"))
    js(d, "document.querySelector('#catList button[data-i]').click()"); time.sleep(10)
    print("nose now:", js(d, f"const p={W}.parts.find(p=>p.kind==='nosecone'); return [p.name, p.mass, p.material, p.properties.filter(x=>['length','aftradius','shape'].includes(x[0]))]"))
    print("toast:", toast(d))
    shot(d, "109-catalogue-applied")
finally: stop(d,procs)
