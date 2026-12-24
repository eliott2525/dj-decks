// Writes the page of the second round as plain HTML. The model is added on top, so everything can be read without it.
import { TITLE, ABOUT, TRY, CHANGED, DECIDES, BUILT, ADVICE, ASK, SURE } from './words.js'
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;')
const p = (s) => `<p>${esc(s)}</p>`
export const VIEWS = [['setup', 'Whole setup'], ['top', 'From above'], ['player', 'Player'], ['wheel', 'Wheel'], ['screen', 'Screen'], ['mixer', 'Mixer'], ['back', 'Back']]
const STILLS = [['setup', 'The whole setup'], ['player', 'One player'], ['controls', 'The loop, Cue and Play'], ['screen', 'The screen and the big knob'], ['mixer', 'The mixer']]
const range = ([a, b]) => (a === b ? `${a}` : `${a} to ${b}`)

function money(cost) {
  if (!cost) return ''
  const sign = { EUR: '€', USD: '$', GBP: '£' }[cost.currency] ?? `${cost.currency} `, sum = (r) => `${sign}${range(r)}`
  return `<div class="cost">
    <h3>${BUILT.cost}</h3>
    <p class="sum">${esc(BUILT.sum(sum(cost.total.first), sum(cost.total.second)))}</p>
    <p class="small">These are estimates for ${esc(cost.for)}. I read prices on ${esc(cost.read)}. I asked no shop, and nothing is bought. ${esc(cost.not)}</p>
    <details><summary>See every part and its source</summary>
    <table><thead><tr><th scope="col">Part</th><th scope="col">First round</th><th scope="col">Now</th></tr></thead>
    <tbody>${cost.rows.map((r) => `<tr><th scope="row">${esc(r.part)}<span class="how">${esc(r.how)}${r.sources?.length ? ` ${r.sources.map(([t, u]) => `<a href="${esc(u)}">${esc(t)}</a>`).join(', ')}` : ''}</span></th><td>${sum(r.first)}</td><td>${sum(r.second)}</td></tr>`).join('')}</tbody>
    <tfoot><tr><th scope="row">Together</th><td>${sum(cost.total.first)}</td><td>${sum(cost.total.second)}</td></tr></tfoot></table></details>
  </div>`
}

export function html({ wheels, first, n, drawings, cost, stills, fonts, finishes }) {
  const disc = (w) => `<i class="disc" style="--d:${w}"></i>`
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>${TITLE}</title>
<meta name="description" content="${ABOUT}">
<meta name="theme-color" content="#dcddde">
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Ccircle cx='16' cy='16' r='14' fill='%23b2b4b6'/%3E%3Ccircle cx='16' cy='7' r='2.6' fill='%23f2a01e'/%3E%3C/svg%3E">
<style>${fonts}</style>
<link rel="stylesheet" href="page.css">
</head>
<body>
<section class="viewer" aria-label="3D model">
  <div class="stage">
    <canvas aria-label="3D model of two players and a mixer. The text below describes it."></canvas>
    <p class="wait">Building the model…</p>
  </div>
  <header>
    <h1>${TITLE}</h1>
    <p class="hint" aria-live="polite">${ABOUT}</p>
  </header>
  <div class="deck">
    <div class="wheels">
      <div class="switch" role="group" aria-label="Wheel">${wheels.map((w) => `<button type="button" data-wheel="${w}" aria-pressed="${w === first}">${disc(w)}<span>${w} mm</span></button>`).join('')}</div>
      <p class="size"><span>One player</span> <b>${n[first].w} × ${n[first].d} mm</b></p>
    </div>
    <div class="more">
      <div class="views" role="group" aria-label="View">${VIEWS.map(([v, t]) => `<button type="button" data-view="${v}" aria-pressed="false">${t}</button>`).join('')}<span class="zoom"><button type="button" data-zoom="1.33" aria-label="Further away">−</button><button type="button" data-zoom="0.75" aria-label="Closer">+</button></span></div>
      <div class="tools">
        <button type="button" data-tool="open" aria-pressed="false">Open the box</button>
        <button type="button" data-tool="beside" aria-pressed="false">Hand and card</button>
        <button type="button" data-tool="hand" aria-pressed="false">Hand on the wheel</button>
        <button type="button" data-tool="club" aria-pressed="false">Dark room</button>
        <span class="finishes" role="group" aria-label="Colour">${finishes.map((f, i) => `<button type="button" data-finish="${f.id}" aria-pressed="${!i}" aria-label="${f.name}" title="${f.name}"><i style="background:${f.swatch}"></i></button>`).join('')}</span>
        <button type="button" class="full" data-tool="full" aria-pressed="false">Full screen</button>
      </div>
    </div>
  </div>
</section>

<main>
  <section class="try">
    <h2>What you can try</h2>
    <ul>${TRY.map((t) => `<li>${esc(t)}</li>`).join('')}</ul>
  </section>

  ${stills.length ? `<div class="stills">${STILLS.filter(([v]) => stills.includes(v)).map(([v, t]) => `<figure class="${v}"><img src="stills/body${first}-${v}.webp" alt="${t}" loading="lazy" width="${v === 'setup' ? 2000 : 1200}" height="${v === 'setup' ? 1125 : 900}"><figcaption>${t}</figcaption></figure>`).join('')}</div>` : ''}

  <section>
    <h2>${CHANGED.title}</h2>
    <div class="text">
      ${p(CHANGED.text)}
      <table class="change"><thead><tr><th></th><th scope="col">First round, Plate</th><th scope="col">Now</th></tr></thead>
      <tbody>${CHANGED.rows(n).map(([k, a, b]) => `<tr><th scope="row">${k}</th><td>${a}</td><td>${b}</td></tr>`).join('')}</tbody></table>
      <p class="small">${CHANGED.note}</p>
      <h3>${CHANGED.where}</h3>
      <dl>${CHANGED.gone.map(([k, v]) => `<div><dt>${esc(k)}</dt><dd>${esc(v)}</dd></div>`).join('')}</dl>
    </div>
  </section>

  <section class="wide">
    <div class="lead"><h2>${DECIDES.title}</h2>${p(DECIDES.text(n))}</div>
    <div class="plans">
      ${wheels.map((w) => `<figure style="--c:${n[w].w}"><div class="plan">${drawings[w]}</div><figcaption><b>${n[w].w} × ${n[w].d} mm</b>${p(DECIDES.under[w](n))}<button type="button" class="link" data-show="${w}">See the ${w} in 3D</button></figcaption></figure>`).join('')}
      <figure style="--c:${n.club.w}"><div class="plan">${drawings.club}</div><figcaption><b>${n.club.w} × ${n.club.d} mm</b>${p(DECIDES.club(n))}</figcaption></figure>
      <figure class="scale" style="--c:102"><div class="plan">${drawings.scale}</div><figcaption>${p(DECIDES.hand(n))}</figcaption></figure>
    </div>
    <p class="small">${DECIDES.same}</p>
    <p class="say">${esc(DECIDES.advice(n))}</p>
  </section>

  <section>
    <h2>${BUILT.title}</h2>
    <div class="text">
      ${BUILT.text(n).map(p).join('')}
      <figure class="side"><div class="plan">${drawings.side}</div><figcaption>${BUILT.side}</figcaption></figure>
      <button type="button" class="act" data-show="open">${BUILT.open}</button>
      ${money(cost)}
    </div>
  </section>

  <section>
    <h2>${ADVICE.title}</h2>
    <div class="text say">${ADVICE.text.map(p).join('')}</div>
  </section>

  <section>
    <h2>${ASK.title}</h2>
    <ol class="text">${ASK.list.map(([q, a]) => `<li><h3>${esc(q)}</h3>${p(a)}</li>`).join('')}</ol>
  </section>

  <section>
    <h2>${SURE.title}</h2>
    <div class="text">
      ${SURE.text.map(p).join('')}
      ${[SURE.screen, SURE.first].map(([a, t, u]) => `<p>${esc(a)}<a href="${u}">${esc(t)}</a>.</p>`).join('')}
      <h3>Tools and licences</h3>
      <p>Our own code makes all the shapes. I downloaded no models, textures or pictures. <a href="https://threejs.org">three.js</a> draws the 3D (MIT licence). ${stills.length ? 'The still pictures were made with <a href="https://www.blender.org">Blender</a> from the same models (GPL licence, which doesn’t apply to pictures). ' : ''}The letters are <a href="https://fontsource.org/fonts/hanken-grotesk">Hanken Grotesk</a> on the page and the metal, and <a href="https://fontsource.org/fonts/b612">B612</a> on the glass (both SIL Open Font License).</p>
    </div>
  </section>
</main>
<script type="application/json" id="sizes">${JSON.stringify(Object.fromEntries([...wheels.map((w) => [w, n[w]]), ['hand', n.hand]]))}</script>
<script type="module" src="page.js"></script>
</body>
</html>
`
}
