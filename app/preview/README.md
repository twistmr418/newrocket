# Browser preview: try the app, physics included, in your browser

The browser preview runs the real RocketCooker screens **and the real physics**
in your web browser (Safari or Chrome). You can review changes to the look and
feel in seconds, and test physics changes too: the checks, flights, heat and
stress maps and landing spreads are worked out fresh, by the same code as the
desktop app. You don't need to wait for a new installer.

It opens with a sample rocket ("Dual parachute deployment"), checks it and
starts the 3D flight replay.
## Start it (Mac)

1. In Finder, open the project folder, then `app`, then `preview`.
2. Double-click **Start UI preview.command**.
   - The first time, macOS may ask whether to open it. Click **Open**. If it
     won't open, right-click the file, choose **Open**, then **Open** again.
   - The first time it also installs what it needs (about a minute). If it
     says Node.js is missing, it opens nodejs.org. Download and run the
     **LTS** installer, then double-click the file again.
3. A Terminal window opens and keeps running. A few seconds later your
   browser opens **http://localhost:5174** with the app.

Each time you start it, it first downloads the latest changes to review.

## Stop it

Close the Terminal window, or click in it and press **Control + C**. The
browser tab then stops working; you can close it.

## While you look

- The orange **Browser preview** tag next to the logo means you are in the
  preview. Its numbers are real calculations, identical to the desktop app's
  (an automatic test compares them on 16 rockets on every change).
- You can edit the rocket, change the launch site, run the check, fly it and
  open the recovery area, just as in the app.
- **Open** shows your browser's file picker. The file stays in that browser
  tab: the preview never changes files on your computer.
- **Save** and **Export** put the file in your **Downloads** folder.
- The motor picker searches ThrustCurve.org through the preview's own server on
  your computer, so it needs the Terminal window open and an internet connection.
- Materials you add and motor curves you download are kept in this browser
  between visits.
- When someone changes a colour or the layout, the page updates by itself,
  usually within a second. After a physics change, reload the page
  (**Command + R**); an open design that isn't saved is lost on reload.
- The buttons at the right of the 3D view take the rocket apart, cut it open,
  probe a result, save a picture or make a film of the flight. Films need Chrome
  or another browser that can encode video; the page says so if yours can't.
- **Settings > Graphics** goes from Low to Cinematic. Auto suits your computer.
- To open the preview somewhere other than the flight replay, add one of these
  to the address: `?start=model` (the rocket on the pad), `?start=check`
  (after the check, before the flight) or `?start=welcome` (the start screen).

## When you need the desktop app

Almost everything works in the preview. These still need a real desktop build
(a new .dmg):

- the finite-element models (the **Finite-element models** setting, greyed out in the
  preview), which run the CalculiX program. 3D heat conduction works.
- Python plugins
- reading OpenRocket's own motor database (`motors.db`); `.eng` and `.rse`
  motor files work
- stopping the optimizer part-way (in the preview it runs to the end)
- the final check of the finished app: how it installs, opens and feels on a
  Mac

## How we use it

1. Each batch of changes, physics included, goes into a branch, and the
   reviewer checks it in the preview.
2. A .dmg is built only for the final version, or when something in the list
   above needs testing.

## For developers

```sh
cd app
npm install          # once
npm run preview:ui   # http://localhost:5174, opens the browser, hot reload
```

- `preview/backend.ts` stands in for Tauri's bridge. Vite loads it only in
  `--mode ui-preview` on the dev server (see `vite.config.ts`). It is never
  part of `npm run build` or the desktop app.
- It passes each command to `web/worker.ts`, a Web Worker that runs the
  desktop app's Rust commands compiled to WebAssembly (`web/nr_web.wasm`,
  built from crate `app/web-wasm`, which uses `nr-app` without its `desktop`
  feature: `src-tauri/src/web.rs` and `web_shim.rs`). Files live on an
  in-memory file system (`web/engine.ts`): `/materials` (the repository's
  materials), `/samples`, `/user` (kept in IndexedDB), `/files` (opened
  files) and `/out` (saved files, downloaded by the page).
- The engine is committed, so reviewers don't need Rust. **After changing any
  Rust code, rebuild it** and commit `web/nr_web.wasm` and its `.stamp`:
  ```sh
  rustup target add wasm32-wasip1   # once
  npm run build:wasm
  npm run check:wasm                # same answers as the desktop app?
  ```
  CI fails when the stamp doesn't match the Rust sources.
- `preview/fixtures/` holds the desktop app's answers for the sample design.
  `npm run preview:fixtures` (needs Rust) remakes them from the desktop
  build; `check:wasm` compares the browser engine with them.
- To review a branch, check it out (`git checkout <branch>`) before
  double-clicking. The launcher pulls the branch that is checked out.
