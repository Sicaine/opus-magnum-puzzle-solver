const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1400, height: 1000 } });
  await p.addInitScript(() => { Object.defineProperty(navigator, 'hardwareConcurrency', { get: () => 12 }); });
  await p.goto('file://' + require('path').resolve(__dirname, '../../dist/opus-lab.html'));
  await p.click('#set-gen'); await p.waitForTimeout(300); await p.click('#plist li:nth-child(13) button');
  const card = () => p.evaluate(() => { const c = document.querySelector('.runner[data-r="planner@2"]'); return c.querySelector('.best').textContent + ' | ' + c.querySelector('.stats').textContent; });
  await p.waitForTimeout(12000); console.log('before      ', await card());
  for (let i = 0; i < 3; i++) {
    await p.click('button.chip[data-r="evolution@2"]'); await p.waitForTimeout(3000); console.log('evo toggled ', await card());
  }
  await b.close();
})();
