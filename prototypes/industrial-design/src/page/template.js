// Writes the page as plain HTML. The viewer is added on top, so the text is readable before the 3D has loaded.
import { SIZES } from '../sizes.js'
const esc = (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;')
const button = (attrs, label, on) => `<button type="button" ${attrs} aria-pressed="${on}">${label}</button>`
export const VIEWS = [['setup', 'Whole setup'], ['top', 'From above'], ['player', 'Player'], ['wheel', 'Wheel'], ['controls', 'Controls'], ['mixer', 'Mixer'], ['back', 'Back']]
/** Rows of the table that come from the models. */
const COUNTED = ['Player', 'All three together', 'Wheel', 'Lit part of the screen']
const STILLS = [['setup', 'The whole setup'], ['player', 'One player'], ['wheel', 'The wheel'], ['controls', 'The controls']]

export function html({ designs, words, stills, fonts }) {
  const { DIRECTIONS, CHOICES, ADVICE, SOON } = words, first = designs[0]
  const direction = (d) => {
    const w = DIRECTIONS[d.id], s = d.facts
    return `
  <section class="direction" id="about-${d.id}">
    <header>
      <h2>${d.number}. ${d.name}</h2>
      <p class="line">${esc(w.line)}</p>
      <button type="button" class="show" data-show="${d.id}">Turn it in 3D</button>
    </header>
    ${stills[d.id]?.length ? `<div class="stills">${STILLS.filter(([v]) => stills[d.id].includes(v)).map(([v, t]) => `<figure class="${v}"><img src="stills/${d.id}-${v}.webp" alt="${t}, ${d.name}" loading="lazy" width="${v === 'setup' ? 2000 : 1200}" height="${v === 'setup' ? 1125 : 900}"><figcaption>${t}</figcaption></figure>`).join('')}</div>` : ''}
    <div class="words">
      <div class="idea">${w.idea.map((p) => `<p>${esc(p)}</p>`).join('')}<h3>The price you pay</h3><p>${esc(w.price)}</p></div>
      <div class="facts">
        <h3>Sizes, not final</h3>
        <dl>${s.map(([k, v]) => `<div><dt>${k}</dt><dd>${v}</dd></div>`).join('')}</dl>
        <h3>What it is made of</h3>
        <dl>${w.made.map(([k, v]) => `<div><dt>${k}</dt><dd>${esc(v)}</dd></div>`).join('')}</dl>
      </div>
    </div>
  </section>`
  }
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover">
<title>What the decks could look like</title>
<meta name="description" content="Design directions for two players and a mixer, as 3D models you can turn.">
<meta name="theme-color" content="#dcddde">
<link rel="icon" href="data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 32 32'%3E%3Ccircle cx='16' cy='16' r='14' fill='%23b2b4b6'/%3E%3Ccircle cx='16' cy='7' r='2.6' fill='%23ff5a36'/%3E%3C/svg%3E">
<style>${fonts}</style>
<link rel="stylesheet" href="page.css">
</head>
<body>
<div class="first">
<header class="top">
  <h1>What the decks could look like</h1>
  <p>Two players and a mixer, as models you can turn and touch. Nothing here is decided, and every size can still change.</p>
</header>

<section class="viewer" aria-label="3D model">
  <div class="bar">
    <div class="group tabs" role="group" aria-label="Direction">${designs.map((d) => button(`data-design="${d.id}"`, `<span>${d.number}</span> ${d.name}`, d === first)).join('')}${SOON ? `<span class="soon">${esc(SOON)}</span>` : ''}</div>
    <div class="group tools">
      <button type="button" data-tool="club" aria-pressed="false">Dark room</button>
      <button type="button" data-tool="size" aria-pressed="false">Compare size</button>
      <button type="button" data-tool="full" aria-pressed="false">Full screen</button>
    </div>
  </div>
  <div class="stage">
    <canvas aria-label="3D model of the decks. The text below describes it."></canvas>
    <p class="hint" aria-live="polite"></p>
    <div class="zoom"><button type="button" data-zoom="0.75" aria-label="Closer">+</button><button type="button" data-zoom="1.33" aria-label="Further away">−</button></div>
    <p class="wait">Building the model…</p>
  </div>
  <div class="bar">
    <div class="group views" role="group" aria-label="View">${VIEWS.map(([v, t], i) => button(`data-view="${v}"`, t, i === 0)).join('')}</div>
    <div class="group finishes" role="group" aria-label="Colour"></div>
  </div>
</section>
</div>

<main>
  ${ADVICE ? `<section class="advice" id="advice"><h2>${esc(ADVICE.title)}</h2>${ADVICE.text.map((p) => `<p>${esc(p)}</p>`).join('')}</section>` : ''}
  ${designs.map(direction).join('')}
  ${words.COMPARE ? `<section class="compare" id="compare"><h2>Side by side</h2><div class="scroll"><table><thead><tr><th></th>${designs.map((d) => `<th scope="col">${d.name}</th>`).join('')}</tr></thead><tbody>${[...COUNTED.map((k) => [k, ...designs.map((d) => d.facts.find(([x]) => x === k)[1].replace(/ \(.*\)/, ''))]), ...words.COMPARE].map(([k, ...v]) => `<tr><th scope="row">${esc(k)}</th>${v.map((x) => `<td>${esc(x)}</td>`).join('')}</tr>`).join('')}</tbody></table></div></section>` : ''}
  ${CHOICES.length ? `<section class="choices" id="choices"><h2>What I would ask you to choose</h2><p>You can pick a whole direction, or take parts from different ones. Not today: the real choices belong to chapter 8 (the layout) and chapter 13 (the case).</p><ol>${CHOICES.map(([q, a]) => `<li><h3>${esc(q)}</h3><p>${esc(a)}</p></li>`).join('')}</ol></section>` : ''}
  <section class="honest" id="honest">
    <h2>How sure is this?</h2>
    <p>The models use real millimetres. A program measured every gap between two controls, the room for a finger, the way every slider moves and the big parts under the metal, with a computer of the size of a Raspberry Pi in each box. Nothing touches. The sizes of hands, screens and parts come from published sources where I found one. The rest are estimates, and the project folder says which.</p>
    <p>Nobody has held any of this. A picture can't tell you if the wheel feels right, if the slider is precise enough or if the metal gets warm. A cardboard model at real size would be the first honest test.</p>
    <p>The picture on the screens is only an example. The real one is being designed separately.</p>
    <h3>Tools and licences</h3>
    <p>All shapes are made by our own code. No downloaded models, textures or pictures. <a href="https://threejs.org">three.js</a> draws the 3D (MIT licence). ${Object.keys(stills).length ? 'The still pictures were made with <a href="https://www.blender.org">Blender</a> from the same models (GPL licence, which doesn’t apply to pictures). ' : ''}The letters are ${words.FONTS} (all SIL Open Font License).</p>
  </section>
</main>
<script type="module" src="page.js"></script>
</body>
</html>
`
}

/** Sizes read from the finished model. */
export function facts(d, boxes, wheel, screen) {
  const size = (b) => `${b.w} × ${b.d} × ${b.h} mm`, club = SIZES.wheel
  return [['Player', size(boxes.A)], ['Mixer', size(boxes.M)], ['All three together', `${(boxes.all / 10).toFixed(0)} cm wide`], ['Wheel', `${Math.round(wheel * 2)} mm across (a big club player: ${club.cdj3000} mm)`], ['Lit part of the screen', `${Math.round(screen.aw)} × ${Math.round(screen.ah)} mm`], ...(d.sizes ?? [])]
}
