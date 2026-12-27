import sys; sys.path.insert(0, __import__('os').path.dirname(__file__))
from harness import *
d, procs = start()
EX="/home/user/rocketcooker/validation/openrocket/examples/A simple model rocket.ork"
try:
    time.sleep(5); hook(d)
    click(d, "#open"); dialog(EX); time.sleep(6); report(d, "open")
    click(d, "[data-mode=landings]")
    for i in range(60):
        time.sleep(3)
        if js(d, "return !document.getElementById('legend').hidden && document.getElementById('legend').innerText.includes('field')"): break
    time.sleep(3); report(d,"landings"); shot(d, "80-recovery")
    print(js(d, "return document.getElementById('legend').innerText"))
finally: stop(d,procs)
