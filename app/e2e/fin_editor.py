import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
W="window.__state.ws"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(7)
    js(d, "getSelection().removeAllRanges()")
    select_part(d, "Trapezoidal fin set"); time.sleep(1.5)
    js(d, "document.getElementById('finShape').click()"); time.sleep(1.5)
    shot(d, "105-fin-editor")
    # add a point by clicking near the middle of the tip edge, then drag it outward
    r = js(d, """const s=document.getElementById('feSvg'); const c=[...s.querySelectorAll('circle')]; const a=c[1].getBoundingClientRect(), b=c[2].getBoundingClientRect();
      const x=(a.x+b.x)/2+a.width/2, y=(a.y+b.y)/2+a.height/2;
      s.dispatchEvent(new PointerEvent('pointerdown',{clientX:x,clientY:y,bubbles:true,pointerId:1}));
      s.dispatchEvent(new PointerEvent('pointermove',{clientX:x,clientY:y-40,bubbles:true,pointerId:1}));
      s.dispatchEvent(new PointerEvent('pointerup',{clientX:x,clientY:y-40,bubbles:true,pointerId:1}));
      return document.querySelectorAll('#feRows tr').length""")
    print("rows after add:", r)
    shot(d, "106-fin-editor-edited")
    js(d, "document.getElementById('feOk').click()"); time.sleep(8)
    print("kind:", js(d, f"return {W}.parts.find(p=>p.name==='Trapezoidal fin set').kind"), js(d, f"return {W}.parts.find(p=>p.name==='Trapezoidal fin set').fin_points"))
    print("toast:", toast(d))
    shot(d, "107-fin-freeform-3d")
finally: stop(d,procs)
