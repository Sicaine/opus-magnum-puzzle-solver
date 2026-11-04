const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1400, height: 950 } });
  const errs = []; p.on('console', m => { if (m.type() === 'error' || m.type() === 'warning') errs.push(m.text()); }); p.on('pageerror', e => errs.push('PAGEERR ' + e.message));
  await p.goto('file://' + require('path').resolve(__dirname, '../../dist/opus-lab.html'));
  await p.waitForTimeout(6000);
  await p.screenshot({ path: (process.argv[2] || require('os').tmpdir()) + '/shot1.png' });
  console.log(await p.evaluate(() => document.getElementById('tally').innerText + ' | ' + document.getElementById('metrics').innerText.replace(/\n/g,' ')));
  await p.click('#mode-sweep'); await p.waitForTimeout(8000);
  console.log(await p.evaluate(() => document.getElementById('tally').innerText.replace(/\n/g,' ')));
  await p.setViewportSize({ width: 400, height: 900 }); await p.waitForTimeout(500);
  console.log('scrollW', await p.evaluate(() => document.documentElement.scrollWidth));
  console.log('errors:', errs.slice(0, 10));
  await b.close();
})();
