const { chromium } = require('playwright');
(async () => {
  const b = await chromium.launch(); const p = await b.newPage({ viewport: { width: 1400, height: 1000 } });
  await p.goto('file://' + require('path').resolve(__dirname, '../../dist/opus-lab.html'));
  await p.waitForTimeout(4000);
  let ok = 0; const N = 16;
  for (let i = 0; i < N; i++) {
    if (await p.evaluate(() => !!document.getElementById('cmp-exit'))) { await p.click('#cmp-exit'); await p.waitForTimeout(600); }
    const box = await p.evaluate(() => { const r = document.querySelector('button.cmp[data-fam="evolution"]').getBoundingClientRect(); return { x: r.x, y: r.y }; });
    await p.mouse.move(box.x + 10, box.y + 5); await p.mouse.down(); await p.waitForTimeout(140); await p.mouse.up();
    await p.waitForTimeout(400);
    if (await p.evaluate(() => !!document.getElementById('cmp-exit'))) ok++;
  }
  console.log(`human-speed clicks that worked: ${ok}/${N}`);
  await b.close();
})();
