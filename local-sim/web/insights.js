// Loaded only by Opus Lab. The two sources have separate books, models and clocks.
(function () {
'use strict';
const $ = id => document.getElementById(id);
const esc = s => window.OL.esc(s);
const number = n => Number(n || 0).toLocaleString();
const date = t => new Date(t * 1000).toLocaleString(undefined, { timeZone: 'UTC', month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' });
let source = 'race', period = 'week', metric = 'saved', snapshot, timer, loading = false;
const labels = { saved: 'Sum points saved', firsts: 'First solves', improvements: 'Improvements', trials: 'Candidate replays' };
function bars(series, field) {
  const peak = Math.max(1, ...series.map(d => d[field]));
  const step = 900 / series.length;
  const marks = series.map((d,i) => {
    const h = 132 * d[field] / peak;
    const hint = date(d.time) + ' UTC · ' + number(d[field]) + ' ' + labels[field].toLowerCase();
    return `<g><rect x="${i*step + step*.09}" width="${step*.82}" y="${139-h}" height="${h}" rx="2" fill="var(--accent)"/><rect x="${i*step}" width="${step}" height="144" fill="transparent"><title>${esc(hint)}</title></rect></g>`;
  }).join('');
  return `<svg viewBox="0 0 900 142" preserveAspectRatio="none" role="img" aria-label="${labels[field]} by UTC interval"><path d="M0 7H900 M0 73H900 M0 139H900" stroke="var(--grid)"/>${marks}</svg>
    <div class="ix-axis"><span>${date(series[0].time)}</span><span>${series.some(d => d[field]) ? 'Peak ' + number(peak) : 'No activity'} · UTC</span><span>${date(series.at(-1).time)}</span></div>`;
}
function model(m) {
  const mode = !m.samples ? 'Waiting for replays' : m.samples < 32 || m.hits < 2 ? 'Collecting examples' : m.active ? 'Guiding selection' : 'Baseline ahead or tied';
  const points = m.curve;
  const max = Math.max(.001, ...points.flatMap(d => d.slice(1)));
  function line(k, color) {
    const xy = points.map((d,i) => `${i*498/(points.length-1)},${95 - 90*d[k]/max}`).join(' ');
    return `<polyline points="${xy}" fill="none" stroke="var(--${color})" stroke-width="2" vector-effect="non-scaling-stroke"/>`;
  }
  const graph = points.length > 1 ? `<svg viewBox="0 0 500 100" preserveAspectRatio="none" role="img" aria-label="Prediction error by training example">${line(2,'brass')}${line(1,'accent')}</svg>
    <div class="ix-axis"><span>${number(points[0][0])}</span><span>Training examples</span><span>${number(points.at(-1)[0])}</span></div>` : '<p>The curve starts at 32 examples.</p>';
  const score = x => m.samples ? Number(x).toFixed(4) : '–';
  return `<h2>Technique predictor</h2><p><strong>${mode}</strong> · ${number(m.samples)} examples · ${number(m.hits)} successful proposals</p>
    <p><b style="color:var(--accent)">Model ${score(m.loss)}</b> · <b style="color:var(--brass)">Baseline ${score(m.baseline)}</b></p>${graph}
    <p>Lower prediction error is better. Each proposal is scored before learning its outcome. The baseline uses the historical success rate. Both lines show mean squared probability error, smoothed after 256 examples. The model can guide one in five direct picks after 32 examples and two successes if its error is lower.</p>
    <p>This measures the current search stream. The puzzle exam stays in Training.</p>`;
}
function table(head, rows, empty) {
  if (!rows.length) return '<p>' + empty + '</p>';
  return `<div class="ix-scroll"><table><thead><tr>${head.map(h => '<th>'+h+'</th>').join('')}</tr></thead><tbody>${rows.join('')}</tbody></table></div>`;
}
function render() {
  if (!snapshot) return;
  const d = snapshot[source];
  $('ix-stamp').textContent = (source === 'training' ? (snapshot.run || 'No active run') + ' · ' : '') +
    (d ? 'Updated ' + date(d.now) + ' UTC' : 'Waiting for the trainer to report');
  $('ix-content').hidden = !d;
  if (!d) return;
  const w = d[period];
  $('ix-metrics').innerHTML = Object.entries(labels).map(([k,v]) =>
    `<button data-metric="${k}" aria-pressed="${metric===k}">${v}<strong>${number(w[k])}</strong></button>`).join('');
  $('ix-bars').innerHTML = bars(w.series, metric);
  $('ix-note').textContent = (source === 'race' ? 'Wins beat the whole race field or solve a new puzzle.' :
    'Each polishing improvement counts, even when several improve the same candidate.') +
    ' First solves add no saved points. ' + (d.since ? 'Tracking since ' + date(d.since) + ' UTC.' : 'Tracking starts with a new discovery or replay.');
  $('ix-model').innerHTML = model(d.predictor);
  const known = new Map(d.examples.map(s => [s.key,s]));
  const rows = w.rows.map(r => {
    const st = known.get(r.key);
    const name = st ? esc(st.title) + ' · ' + esc(st.name) + ' · ' + esc(st.key.slice(-8)) : window.OL.motionGlyph(r.key);
    return `<tr><td>${name}</td><td>${number(r.saved)}</td><td>${number(r.improvements)}</td><td>${number(r.firsts)}</td></tr>`;
  });
  $('ix-rank').innerHTML = '<h2>Contribution by technique</h2><p>Top 100 by saved sum, then first solves. Includes retired techniques.</p>' +
    table(['Technique','Saved','Gains','Firsts'],rows,'No verified transfers in this interval.');
  const stations = d.examples.map(s => `<tr><td>${esc(s.title)}<br><small>${esc(s.key.slice(-8))}</small></td><td>${esc(s.name)}</td><td>${number(s.trials)}</td><td>${number(s.wins)}</td></tr>`);
  $('ix-stations').innerHTML = `<h2>Manufacturing stations</h2><p>${number(d.stations)} active · ${number(d.count)} total techniques · ${number(w.found)} techniques added this interval</p>` +
    table(['Station','Source','Replays','Wins'],stations,'No independent output line has passed replay yet.') +
    '<p>Up to 24 active stations, ranked by lifetime wins. Each contains the parts and timing to make one product independently. A combined machine credits its primary station once.</p>';
}
async function refresh() {
  if (loading) return;
  loading = true;
  try { snapshot = await window.OL.api('/api/techniques/insights'); render(); }
  catch { $('ix-stamp').textContent = 'Could not refresh. Retrying in 10 seconds.'; }
  finally { loading = false; }
}
$('ix-source').onchange = e => { source=e.target.value; render(); };
$('ix-period').onchange = e => { period=e.target.value; render(); };
$('ix-metrics').onclick = e => {
  const b = e.target.closest('[data-metric]');
  if (b) { metric=b.dataset.metric; render(); $('ix-metrics').querySelector('[aria-pressed=true]').focus(); }
};
window.OLInsights = { visible(on) {
  clearInterval(timer);
  if (on) { refresh(); timer=setInterval(refresh,10000); }
} };
})();
