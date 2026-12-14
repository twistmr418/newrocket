import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/newrocket/validation/openrocket/examples/A simple model rocket.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6); report(d, "open")
    click(d, "#run"); time.sleep(25); report(d, "check")
    js(d, "document.querySelector('[data-map=stress]').click()"); time.sleep(2); shot(d, "50-stress")
    print("legend:", js(d, "return document.getElementById('legend').innerText"))
    # launch site
    js(d, "document.getElementById('launchBtn').click()"); time.sleep(1)
    shot(d, "51-launch")
    js(d, "const s=(id,v)=>{const e=document.getElementById(id); e.value=v; e.dispatchEvent(new Event('input',{bubbles:true}))}; s('lsAlt','1400'); s('lsTemp','35'); s('lsWind','4')")
    print("note:", js(d, "return document.getElementById('lsNote').innerText"))
    js(d, "document.getElementById('lsOk').click()"); time.sleep(30); report(d, "launch set + recheck")
    print("title:", js(d, "return document.getElementById('launchBtn').title"))
    click(d, "[data-mode=flight]"); time.sleep(8)
    js(d, "document.querySelector('[data-cam=chase]').click()")
    click(d, "#play"); time.sleep(4); shot(d, "52-chase")
    print("telemetry:", js(d, "return document.getElementById('telemetry').innerText.replace(/\\n/g,' | ')"))
    print("colour ms:", js(d, "const st=window.__stage; const sc=null; const t0=performance.now(); for(let i=0;i<20;i++) st.rocket.colour('heat', window.__state.check.scene, 2+i*0.1); return (performance.now()-t0)/20"))
    time.sleep(6); report(d,"play")
finally: stop(d,procs)
