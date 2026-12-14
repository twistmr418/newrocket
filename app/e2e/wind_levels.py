import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/newrocket/validation/openrocket/examples/A simple model rocket.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(7)
    js(d, "getSelection().removeAllRanges()")
    js(d, "document.getElementById('launchBtn').click()"); time.sleep(1.5)
    js(d, "document.querySelector('.ls-levels').open=true; document.getElementById('lsAddLevel').click(); document.getElementById('lsAddLevel').click()")
    js(d, """const r=[...document.querySelectorAll('#lsRows tr')]; const set=(tr,v)=>tr.querySelectorAll('input').forEach((i,k)=>i.value=v[k]);
      set(r[0],[0,1,270]); set(r[1],[200,12,250]);""")
    shot(d, "111-wind-levels")
    js(d, "document.getElementById('lsOk').click()"); time.sleep(12)
    print("levels:", js(d, "return window.__state.ws.launch.wind_levels"), toast(d))
finally: stop(d,procs)
