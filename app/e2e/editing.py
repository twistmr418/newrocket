import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
from selenium.webdriver.common.action_chains import ActionChains
d, procs = start()
try:
    time.sleep(5); hook(d)
    js(d, "document.getElementById('welcomeNew').click()"); time.sleep(5); report(d,"new")
    names = lambda: js(d, "return [...document.querySelectorAll('#partList .nm')].map(e=>e.textContent)")
    print("parts:", names())
    # reorder body tube forward
    select_part(d, "Body tube"); time.sleep(1)
    js(d, "document.getElementById('moveFwd').click()"); time.sleep(3); report(d,"move fwd")
    print("after move:", names()[:3])
    js(d, "document.getElementById('moveAft').click()"); time.sleep(3); report(d,"move aft"); print("back:", names()[:3])
    # fins: tabs + reset
    fins = next(n for n in names() if 'fin' in n.lower())
    select_part(d, fins); time.sleep(1)
    js(d, "const e=document.getElementById('finTabs'); e.checked=true; e.dispatchEvent(new Event('change',{bubbles:true}))"); time.sleep(3); report(d,"tabs")
    print("tab fields:", js(d, "return [...document.querySelectorAll('#inspector input[data-prop]')].map(i=>i.dataset.prop+'='+i.value).join(', ')"))
    set_input(d, "#f-rootchord", "250"); time.sleep(3); report(d,"rootchord")
    js(d, "document.getElementById('resetSize').click()"); time.sleep(3); report(d,"reset")
    print("after reset:", js(d, "return document.getElementById('f-rootchord').value"))
    click(d, "[data-mode=xray]"); time.sleep(2); shot(d, "60-xray-tabs")
    # chute reset
    select_part(d, next(n for n in names() if 'chute' in n.lower())); time.sleep(1)
    js(d, "document.getElementById('resetSize').click()"); time.sleep(3); report(d,"chute reset")
    print("chute:", js(d, "return document.getElementById('f-diameter')?.value"))
    # cut-away click picks inner part at the screen center of the motor tube
    st = "window.__stage"
    print("pick centre:", js(d, f"const r={st}.renderer.domElement.getBoundingClientRect(); const h={st}.pick(r.left+r.width/2, r.top+r.height*0.5); return h && window.__state.ws.parts[h.index].name"))
    # drag the parachute forward 40 px
    select_part(d, next(n for n in names() if 'chute' in n.lower())); time.sleep(2)
    pos_before = js(d, "return document.getElementById('placeOff')?.value")
    # find screen point of the selected part: sample grid
    pt = js(d, f"""const r={st}.renderer.domElement.getBoundingClientRect(); const sel=window.__state.selected;
      for (let y=r.top+40;y<r.bottom-40;y+=6) for (let x=r.left+r.width*0.3;x<r.left+r.width*0.7;x+=6) {{const h={st}.pick(x,y); if(h&&h.index===sel) return [x,y];}} return null""")
    print("chute at:", pt, "offset before:", pos_before)
    if pt:
        cv = d.find_element(By.CSS_SELECTOR, "#stage canvas")
        r = js(d, "const r=document.querySelector('#stage canvas').getBoundingClientRect(); return [r.left,r.top,r.width,r.height]")
        ox, oy = pt[0]-r[0]-r[2]/2, pt[1]-r[1]-r[3]/2
        ActionChains(d).move_to_element_with_offset(cv, int(ox), int(oy)).click_and_hold().move_by_offset(0,-20).move_by_offset(0,-20).release().perform()
        time.sleep(4); report(d,"drag")
        print("offset after:", js(d, "return document.getElementById('placeOff')?.value"))
    shot(d, "61-after-drag")
finally: stop(d,procs)
