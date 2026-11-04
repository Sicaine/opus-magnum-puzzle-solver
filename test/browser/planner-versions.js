const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1400, height: 1000 } });
  const errs = []; p.on('console', m => { if (m.type() === 'error') errs.push(m.text().slice(0, 300)); }); p.on('pageerror', e => errs.push('PAGEERR ' + e.message));
  await p.goto('file://' + require('path').resolve(__dirname, '../../dist/opus-lab.html'));
  await p.click('#set-lb'); await p.waitForTimeout(500);
  console.log(await p.evaluate(() => document.getElementById('setnote').textContent));
  // pick a puzzle that needs one of the new glyphs
  const idx = await p.evaluate(() => [...document.querySelectorAll('#plist li')].findIndex(li => /Animismus|Purification|Dispersion|Triplex|Duplication/.test(li.innerText)));
  await p.evaluate(() => { const b = [...document.querySelectorAll('#plist button')].find(x => true); });
  const names = await p.evaluate(() => [...document.querySelectorAll('#plist .pz-name')].map(x => x.textContent));
  // find one whose recipe needs new glyphs by clicking through the first 40
  let found = null;
  for (let i = 0; i < Math.min(60, names.length) && !found; i++) {
    await p.evaluate((i) => document.querySelectorAll('#plist button')[i].click(), i);
    const r = await p.evaluate(() => document.getElementById('recipe').innerText);
    if (/Animismus|Purification|Dispersion|Unification|Triplex|Duplication/.test(r)) found = r.replace(/\n+/g, ' / ');
  }
  console.log('selected:', found);
  await p.click('button.cmp[data-fam="planner"]'); await p.waitForTimeout(15000);
  console.log(await p.evaluate(() => document.getElementById('panel').innerText.replace(/\n+/g, ' | ')));
  console.log(await p.evaluate(() => [...document.querySelectorAll('.runner')].map(r => r.dataset.r + ' ' + r.querySelector('.best').textContent + ' [' + r.querySelector('.stats').textContent + ']').join('\n')));
  await p.screenshot({ path: (process.argv[2] || require('os').tmpdir()) + '/shot10.png' });
  console.log('errors', errs);
  await b.close();
})();
