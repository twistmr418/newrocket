// Preview the app's front end in Chromium with a mocked Tauri backend, for
// screenshots and UI checks without building the desktop app.
//
//   (sample data: app/preview/fixtures, refreshed with `npm run preview:fixtures`)
//   cd app && npm run build && npx vite preview --port 4173 &
//   node scripts/preview.cjs 'click:#run' wait:3000 shot:heat
//
// Needs Playwright with Chromium (npm i -g playwright).
// Steps:  (click:<selector> | wait:<ms> | shot:<name> | key:<k> | mouse:x:y | drag:x1:y1:x2:y2 | eval:<js>)
const { chromium } = require('playwright');
const fs = require('fs');
const FX = process.env.NR_FIXTURES || require('path').join(__dirname, '..', 'preview', 'fixtures');
const OUT = process.env.NR_SHOTS || '.';
const fx = (n) => fs.readFileSync(require('path').join(FX, n), 'utf8');
(async () => {
  const browser = await chromium.launch({ args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'] });
  const page = await browser.newPage({ viewport: { width: +(process.env.W||1440), height: +(process.env.H||900) }, deviceScaleFactor: 1 });
  page.on('console', (m) => console.log('console', m.type(), m.text()));
  page.on('pageerror', (e) => console.log('pageerror', e.message));
  await page.exposeFunction('__fx', (n) => fx(n));
  // Binary files for commands that return bytes (STEP files), as base64.
  await page.exposeFunction('__bin', (p) => fs.readFileSync(p).toString('base64'));
  await page.addInitScript((start) => {
    window.__TAURI_INTERNALS__ = {
      transformCallback: () => 0,
      invoke: async (cmd, args) => {
        const j = async (n) => JSON.parse(await window.__fx(n));
        switch (cmd) {
          case 'library': return j('library.json');
          case 'startup_file': return start || null;
          case 'new_design': case 'add_part': case 'remove_part': case 'place_part': case 'set_motor': return j(window.__newFx || 'new.json');
          case 'search_motors': await new Promise(r => setTimeout(r, 300)); return [
            { manufacturer: 'AeroTech', designation: 'I211W-M', common_name: 'I211', diameter: 0.038, length: 0.298, total_impulse: 438, average_thrust: 211, burn_time: 2.1, delays: [6, 8, 10, 14], source: 'ThrustCurve.org' },
            { manufacturer: 'Cesaroni', designation: '395I216-14A', common_name: 'I216', diameter: 0.038, length: 0.249, total_impulse: 395, average_thrust: 216, burn_time: 1.8, delays: [14], source: 'ThrustCurve.org' },
            { manufacturer: 'AeroTech', designation: 'I218R', common_name: 'I218', diameter: 0.054, length: 0.156, total_impulse: 390, average_thrust: 218, burn_time: 1.8, delays: [], source: 'this computer' },
          ];
          case 'open_design': case 'undo': case 'redo': case 'edit_part': case 'rename_part': case 'set_part_material': case 'save_design': return j('workspace.json');
          case 'flight': return j('flight.json');
          case 'disperse': return j('landings.json');
          case 'load_log': return j('log.json');
          case 'plugin:dialog|open': return JSON.stringify(args).includes('step') ? (window.__stepFile || '/x/part.step') : '/x/flight-log.csv';
          case 'read_step': { const b = atob(await window.__bin(args.path)); const u = new Uint8Array(b.length); for (let i = 0; i < b.length; i++) u[i] = b.charCodeAt(i); return u.buffer; }
          case 'add_step_part': return j('new.json');
          case 'run_check': await new Promise(r => setTimeout(r, 800)); return j('check.json');
          case 'materials_dir': return '/x/materials';
          case 'material_detail': return j('material.json');
          case 'material_schema': return j('schema.json');
          case 'save_material': case 'delete_material': case 'import_material': return j('library.json');
          case 'export_material': return true;
          case 'plugins': return { dir: '/home/you/.local/share/org.rocketcooker.app/plugins', files: ['club_rules.py'], python: 'python3' };
          case 'plugin:dialog|save': return '/x/out.toml';
          default: console.log('unmocked', cmd); return null;
        }
      },
    };
  }, process.env.NR_START === undefined ? '/x/Dual parachute deployment.ork' : process.env.NR_START);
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
