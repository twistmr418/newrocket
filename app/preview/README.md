# UI preview: see interface changes in your browser

The preview runs the real newrocket screens in your web browser (Safari or
Chrome), so you can review changes to the look and feel in seconds. You don't
need to wait for a new installer.

It opens with a sample rocket ("Dual parachute deployment"), its check results
and its flight already loaded, so you start in the 3D flight replay.

## Start it (Mac)

1. In Finder, open the newrocket folder, then `app`, then `preview`.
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

- The orange **UI preview** tag next to the logo means you are looking at the
  preview. Every number in it (heating, stress, flight) is **saved sample
  data**, not a new calculation. Don't use it to judge whether a rocket is safe.
- When someone changes a colour or the layout, the page updates by itself,
  usually within a second. If something looks stuck, reload the page
  (**Command + R**).
- To open the preview somewhere other than the flight replay, add one of these
  to the address: `?start=model` (the rocket on the pad), `?start=check`
  (after the check, before the flight) or `?start=welcome` (the start screen).

## When the preview isn't enough

The preview shows how the app **looks and behaves on screen**: layout,
buttons, colours, labels, panels, plots, the 3D view and the camera moves.

These still need a real desktop build (a new .dmg) to test:

- anything about the physics or numbers: heating, stress, flutter, the flight
  simulation, Monte Carlo landings
- opening, saving, importing or exporting files, and the native file dialogs
- editing the rocket: in the preview, edits snap back to the sample design
- motor downloads, materials files, plugins, and anything else that changes
  the Rust code

## How we use it

1. A batch of interface feedback goes into a branch, and the reviewer checks it
   in the preview.
2. A new .dmg is built only when the reviewer approves the preview, or when a batch
   changes the physics or other backend code.

## For developers

```sh
cd app
npm install          # once
npm run preview:ui   # http://localhost:5174, opens the browser, hot reload
```

- `preview/mock.ts` stands in for the Tauri backend. Vite loads it only in
  `--mode ui-preview` on the dev server (see `vite.config.ts`). It is never
  part of `npm run build` or the desktop app.
- Sample data lives in `preview/fixtures/`. After a change to what the
  backend returns, regenerate it with `npm run preview:fixtures` (needs Rust).
- To review a branch, check it out (`git checkout <branch>`) before
  double-clicking. The launcher pulls the branch that is checked out.
