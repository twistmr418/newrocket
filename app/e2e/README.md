# End-to-end tests in the real app (Linux, WebKitGTK)

These drive the built desktop app through WebDriver, the way a person would: native file
dialogs, real WebKit, real Rust commands. They found bugs the mocked Chromium preview hides.

Setup (Ubuntu):

    sudo apt-get install -y webkit2gtk-driver xvfb xdotool xclip imagemagick
    cargo install tauri-driver --locked
    pip install selenium
    cd app && npx tauri build --debug --no-bundle   # -> target/debug/nr-app

Run with the repository at /home/user/rocketcooker (paths are fixed in the scripts for now):

    python3 app/e2e/build_from_scratch.py   # new rocket, parts, motor, ratings, save as, check
    python3 app/e2e/open_examples.py        # open and check every OpenRocket example (FROM/TO env)
    python3 app/e2e/csv_flight_step.py      # CSV flight import, STEP part, save, reopen

`python3 app/e2e/preview_webkit.py` drives the browser preview instead of the desktop app, in
WebKit (the engine behind Safari). It needs WebKitGTK's MiniBrowser (`libwebkit2gtk-4.1-0`).

Native GTK file dialogs are answered by pasting the path (xclip + xdotool); typing races
GTK's autocompletion. Screenshots go to /tmp/e2e/shots. A debug build is about ten times
slower than a release build, so checks of supersonic designs take a minute or more.
build_from_scratch.py needs a motor file at /tmp/e2e/AeroTech_I211W.eng and
csv_flight_step.py a STEP file at /tmp/cad/av-sled.step (make one with cadquery).

If every script stops at the start with "session deleted because of page crash",
the software graphics driver is using processor instructions the machine lacks.
Run them with `GALLIUM_OVERRIDE_CPU_CAPS=avx`.
