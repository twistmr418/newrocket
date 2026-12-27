import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os, subprocess
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6)
    select_part(d, "Nose cone"); time.sleep(1.5)
    shot(d, "91-shape-section")
    js(d, "document.getElementById('matchCad').scrollIntoView({block:'center'})"); time.sleep(0.5)
    click(d, "#matchCad"); dialog("/tmp/nosecad/vk-nose.step")
    env = dict(os.environ, DISPLAY=":99")
    for w in subprocess.run(["xdotool", "search", "--name", "^(Open|Select).*"], env=env, capture_output=True, text=True).stdout.split():
        subprocess.run(["xdotool", "windowclose", w], env=env)
    for i in range(30):
        time.sleep(1)
        if js(d, "return !!document.getElementById('fitUse')"): break
    time.sleep(1); shot(d, "92-fit-dialog"); xshot("92x-fit-dialog")
    print(js(d, "return document.getElementById('stepDialog').innerText"))
    print("dialog open:", js(d, "return document.getElementById('stepDialog').open"))
    js(d, "const g=document.getElementById('stepDialog'); if(!g.open) g.showModal()"); time.sleep(1); xshot("92x-fit-dialog")
    js(d, "document.getElementById('fitUse').click()"); time.sleep(10)
    print("toast:", toast(d))
    print(js(d, "const p=window.__state.ws.parts.find(p=>p.kind==='nosecone');return JSON.stringify(p.properties)"))
    shot(d, "93-after-fit")
finally: stop(d,procs)
