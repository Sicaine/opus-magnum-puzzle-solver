const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const ctx = await b.newContext({ viewport: { width: 1400, height: 1000 } }); const p = await ctx.newPage();
  const errs = []; p.on('pageerror', e => errs.push('PAGEERR ' + e.message));
  await p.goto('file://' + require('path').resolve(__dirname, '../../dist/opus-lab.html'));
  await p.click('#set-gen'); await p.waitForTimeout(300); await p.click('#plist li:nth-child(8) button');
  await p.waitForTimeout(12000);
  const snap = () => p.evaluate(() => document.querySelector('#recipe .note').textContent.slice(0, 22) + ' | ' + (document.getElementById('panel').innerText.match(/\d+ results saved[^\n]*/) || [''])[0] + '\n   ' + [...document.querySelectorAll('.runner')].map(r => r.dataset.r + ' = ' + r.querySelector('.best').textContent + '  [' + r.querySelector('.stats').textContent + ']').join('\n   '));
  console.log('run 1  ', await snap());
  await p.waitForTimeout(4500);
  await p.reload(); await p.waitForTimeout(1500);
  console.log('reload ', await snap());
  await p.waitForTimeout(6000);
  console.log('+6 s   ', await snap());
  console.log('errors', errs);
  await b.close();
})();
