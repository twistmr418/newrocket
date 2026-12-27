# Opens the 2D drawing from the Export menu and from the design panel, toggles
# its layers, and saves it as an SVG through the save_svg command.
import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os, shutil
d, procs = start()
ORK = "/home/user/rocketcooker/validation/openrocket/examples/Dual parachute deployment.ork"
OUT = "/tmp/e2e-drawing/drawing.svg"
shutil.rmtree("/tmp/e2e-drawing", ignore_errors=True); os.makedirs("/tmp/e2e-drawing")
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(ORK); time.sleep(4)
    click(d, "#exportMenu summary"); click(d, "#drawBtn"); time.sleep(1)
    print("open", js(d, "return document.getElementById('drawDialog').open"))
    print("dims", js(d, "return [...document.querySelectorAll('#dwSheet .dw-t')].slice(0,8).map(t=>t.textContent)"))
    print("fins side/back", js(d, "return [document.querySelectorAll('#dwSheet g:not(.dw-title) .dw-fin').length]"))
    shot(d, "97-drawing")
    js(d, "document.getElementById('dwDims').click(); document.getElementById('dwInside').click()"); time.sleep(0.5)
    print("plain dims", js(d, "return document.querySelectorAll('#dwSheet .dw-dim').length"), "inside", js(d, "return document.querySelectorAll('#dwSheet .dw-in').length"))
    shot(d, "98-drawing-plain")
    svg = js(d, "return document.querySelector('#dwSheet svg').outerHTML")
    print("save", invoke(d, "save_svg", {"path": OUT, "svg": svg})[0], os.path.exists(OUT))
    print("refuses other files", invoke(d, "save_svg", {"path": "/tmp/e2e-drawing/x.txt", "svg": svg})[0])
    js(d, "document.getElementById('dwClose').click()")
    js(d, "document.getElementById('dwOpen')?.scrollIntoView()")
    has = js(d, "return !!document.getElementById('dwOpen')")
    if has:
        click(d, "#dwOpen"); time.sleep(1)
        print("panel opens", js(d, "return document.getElementById('drawDialog').open"))
    errs = js(d, "return window.__errs.splice(0)")
    for e in errs: print("   JSERR", e)
finally: stop(d, procs)
