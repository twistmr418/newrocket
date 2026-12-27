# Paint and decals: OpenRocket's own decals show; paint a part, add a decal, save and reopen.
import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
import os, shutil, zipfile
from PIL import Image
d, procs = start()
SRC = "/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
WORK = "/tmp/e2e-paint/simple.ork"
shutil.rmtree("/tmp/e2e-paint", ignore_errors=True); os.makedirs("/tmp/e2e-paint")
shutil.copy(SRC, WORK)
DECAL = "/tmp/e2e-decal.png"
Image.new("RGB", (64, 64), "#f2551d").save(DECAL)
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(WORK); time.sleep(8)
    shot(d, "99-paint-openrocket-decals")
    select_part(d, "Body tube"); time.sleep(1)
    print("section", js(d, "return [...document.querySelectorAll('#inspector h3')].map(h=>h.textContent)"))
    print("decal shown", js(d, "return document.querySelector('.decal-row')?.innerText"))
    js(d, "const c=document.getElementById('pColor'); c.value='#1d4ef2'; c.dispatchEvent(new Event('change'))"); time.sleep(6)
    select_part(d, "Nose cone"); time.sleep(1)
    js(d, "document.getElementById('decalAdd').scrollIntoView()"); time.sleep(0.5); click(d, "#decalAdd"); dialog(DECAL); time.sleep(8)
    print("nose decal", js(d, "return document.querySelector('.decal-row')?.innerText"))
    js(d, "const e=document.getElementById('dSy'); e.value='0.5'; e.dispatchEvent(new Event('change'))"); time.sleep(6)
    shot(d, "99-paint-edited")
    print("save", invoke(d, "save_design", {"path": None})[0])
    z = zipfile.ZipFile(WORK)
    x = z.read("rocket.ork").decode()
    print("entries", [n for n in z.namelist() if n.startswith("decals/")])
    print("paint saved", 'red="29" green="78" blue="242"' in x, "decal saved", 'decals/e2e-decal.png' in x)
    errs = js(d, "return window.__errs.splice(0)")
    for e in errs: print("   JSERR", e)
finally: stop(d, procs)
