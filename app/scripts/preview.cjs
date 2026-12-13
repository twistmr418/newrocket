// Preview the app's front end in Chromium with a mocked Tauri backend, for
// screenshots and UI checks without building the desktop app.
//
//   NR_FIXTURES=/tmp/fx cargo test -p nr-app dump_fixtures -- --ignored
//   cd app && npm run build && npx vite preview --port 4173 &
//   NR_FIXTURES=/tmp/fx node scripts/preview.cjs 'click:#run' wait:3000 shot:heat
//
// Needs Playwright with Chromium (npm i -g playwright).
// Steps:  (click:<selector> | wait:<ms> | shot:<name> | key:<k> | mouse:x:y | drag:x1:y1:x2:y2 | eval:<js>)
const { chromium } = require('playwright');
const fs = require('fs');
const FX = process.env.NR_FIXTURES || '/tmp/fx';
const OUT = process.env.NR_SHOTS || '.';
const fx = (n) => fs.readFileSync(require('path').join(FX, n), 'utf8');
(async () => {
  const browser = await chromium.launch({ args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'] });
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 1 });
  page.on('console', (m) => console.log('console', m.type(), m.text()));
  page.on('pageerror', (e) => console.log('pageerror', e.message));
  await page.exposeFunction('__fx', (n) => fx(n));
  await page.addInitScript(() => {
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 0,
      invoke: async (cmd, args) => {
        const j = async (n) => JSON.parse(await window.__fx(n));
        switch (cmd) {
          case 'library': return j('library.json');
          case 'startup_file': return '/x/Dual parachute deployment.ork';
          case 'open_design': case 'undo': case 'redo': case 'edit_part': case 'rename_part': case 'set_part_material': case 'save_design': return j('workspace.json');
          case 'flight': return j('flight.json');
          case 'disperse': return j('landings.json');
          case 'load_log': return j('log.json');
          case 'plugin:dialog|open': return '/x/flight-log.csv';
          case 'run_check': await new Promise(r => setTimeout(r, 800)); return j('check.json');
          case 'materials_dir': return '/x/materials';
          case 'material_detail': return j('material.json');
          case 'material_schema': return j('schema.json');
          case 'save_material': case 'delete_material': case 'import_material': return j('library.json');
          case 'export_material': return true;
          case 'plugins': return { dir: '/home/you/.local/share/newrocket/plugins', files: ['club_rules.py'], python: 'python3' };
          case 'plugin:dialog|save': return '/x/out.toml';
          default: console.log('unmocked', cmd); return null;
        }
      },
    };
  });
  await page.goto('http://localhost:4173/');
  await page.waitForTimeout(4000);
  for (const a of process.argv.slice(2)) {
    const [k, ...r] = a.split(':'); const v = r.join(':');
    if (k === 'click') await page.click(v);
    else if (k === 'wait') await page.waitForTimeout(+v);
    else if (k === 'shot') await page.screenshot({ path: require("path").join(OUT, `${v}.png`) });
    else if (k === 'key') await page.keyboard.press(v);
    else if (k === 'mouse') await page.mouse.move(+r[0], +r[1]);
    else if (k === 'drag') { await page.mouse.move(+r[0], +r[1]); await page.mouse.down(); await page.mouse.move(+r[2], +r[3], { steps: 12 }); await page.mouse.up(); }
    else if (k === 'eval') console.log('eval', await page.evaluate(v));
  }
  await browser.close();
})();
