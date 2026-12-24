// Writes the manual (out/manual.html, made for A4 paper) and SHOPPING.md. It holds no facts of its own: steps.ts, stops.ts, wiring.ts, shop.ts and the drawings do.
//   bun hardware/manual/write.ts
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { STEPS, PARTS_OF, WHY_OF, type Step } from './steps.ts'
import { STOPS, MEASURE } from './stops.ts'
import { LINKS, PLUGS } from './wiring.ts'
import { ALL, MODEL, nameOf } from './parts.ts'
import { BASKETS, TOOLS, POST, FIRST, sum, euro, type Line } from './shop.ts'
import { firstStep, opens as isFirst, tight as isTight, TALL } from './page.ts'
import { flatDrawings } from './flat.ts'

const here = import.meta.dir, out = join(here, 'out')
for (const [k, v] of Object.entries(flatDrawings())) await Bun.write(join(out, `drawings/${k}.svg`), v)
const esc = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/"/g, '&quot;')
/** **bold**, `code` and the numbers of parts in brackets. */
const rich = (s: string) => esc(s).replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/`(.+?)`/g, '<code>$1</code>')
const list = (l: string[], tag = 'ul') => `<${tag}>${l.map((x) => `<li>${rich(x)}</li>`).join('')}</${tag}>`
const picture = (id: string, alt: string, cls = '') => {
  const file = join(out, `drawings/${id}.svg`); if (!existsSync(file)) return ''
  const t = readFileSync(file, 'utf8'), [, w, h] = t.match(/viewBox="[-\d.]+ [-\d.]+ ([\d.]+) ([\d.]+)"/)!
  return `<img class="${cls}" style="aspect-ratio:${w}/${h};max-width:min(100%, calc(var(--tall) * ${(+w / +h).toFixed(3)}))" alt="${esc(alt)}" src="data:image/svg+xml;base64,${Buffer.from(t).toString('base64')}">`
}
/** The files that the steps name, what they are, and the first step that needs them. */
const FILES = [['engine/pi/README.md', 'Gets the project onto the player, plays the first sound, and holds <code>pi.sh</code>', '1.4'], ['board/README.md', 'Where <code>board.uf2</code> comes from, the program of the button board', '1.6'], ['hardware/manual/see-board.py', 'Shows what the keys, the slider and the wheel send', '2.3'], ['hardware/player', 'The 3D model, with <code>out/templates-a4.pdf</code>, the box on paper', '4.1'], ['prototypes/wheel', 'The files for the metal and the prints of the wheel', '3.1']]
const tag = (id: string, cls = '') => `<b class="tag ${cls}">${id}</b>`
const KIND = { connection: 'something can break', drawing: 'not drawn or not written yet', open: 'nobody has tried or decided it' }

function step(s: Step) {
  const no = +s.id.split('.')[0], opens = isFirst(s)
  const stops = (s.stop ?? []).map((n) => STOPS.find((x) => x.no === n)!)
  const pictures = [s.id, `${s.id}b`].map((id, i) => picture(id, `Step ${s.id}: ${s.title}${i ? ', second drawing' : ''}`)).filter(Boolean)
  const tight = isTight(s), old = stops.filter((x) => firstStep(x.no) !== s.id) // tight leaves room for the red blocks
  return `<article class="step${opens ? ' opens' : ''}${tight ? ' tight' : ''}" id="step-${s.id}">${opens ? `<header class="part" id="part-${no}"><p>Part ${no} of 6</p><h2>${PARTS_OF[no - 1]}</h2><p class="why">${WHY_OF[no - 1]}</p></header>` : ''}
<h3><span class="no">${s.id}</span>${esc(s.title)}<span class="tick" aria-hidden="true"></span></h3>
<dl class="need">${s.take?.length ? `<dt>Take</dt><dd>${s.take.map(([id, n]) => `<span>${tag(id)} ${esc(nameOf(id))}${n > 1 ? ` <b>× ${n}</b>` : ''}</span>`).join('')}</dd>` : ''}${s.again?.length ? `<dt>Already here</dt><dd class="again">${s.again.map((id) => `<span>${tag(id, 'pale')} ${esc(nameOf(id))}</span>`).join('')}</dd>` : ''}${s.tools?.length ? `<dt>Tools</dt><dd>${rich(s.tools.join(', '))}</dd>` : ''}</dl>
${pictures.length ? `<figure class="${pictures.length > 1 ? 'two' : ''}">${pictures.join('')}</figure>` : ''}
${stops.filter((x) => firstStep(x.no) === s.id).map((x) => `<aside class="stop"><b>Stop ${x.no}. ${esc(x.title)}</b><p>${rich(x.unknown)}</p><p><b>${x.kind === 'connection' ? 'Before you go on:' : 'What it needs:'}</b> ${rich(x.answer)}</p></aside>`).join('')}${old.length ? `<aside class="stop short">${old.map((x) => `<b>Stop ${x.no}. ${esc(x.title)}</b> (step ${firstStep(x.no)}).`).join(' ')} Only go on when ${old.length > 1 ? 'they are' : 'it is'} answered.</aside>` : ''}
<div class="cols">${s.round?.length ? `<section><h4>Which way round</h4>${list(s.round)}</section>` : ''}<section><h4>Do this</h4>${list(s.do, 'ol')}</section>
<section class="good"><h4>It is right when</h4>${list(s.good)}</section><section><h4>If not, or to go back</h4>${list(s.back)}</section></div>
${s.id === '4.1' ? measure() : ''}</article>`
}
/** The stops that can still change the metal. */
const HOLES = STOPS.filter((s) => s.hole)
const measure = () => `<table class="measure"><thead><tr><th>Part</th><th>Measure (mm)</th><th>Model</th><th>Limit</th><th>Yours</th></tr></thead><tbody>${MEASURE.map((m) => `<tr><td>${tag(m.part, 'pale')}</td><td>${esc(m.what)}</td><td>${esc(m.plan)}</td><td>${esc(m.limit)}</td><td class="fill"></td></tr>`).join('')}</tbody></table>
<table class="measure"><thead><tr><th>Stop</th><th>Answer it before the metal is ordered</th><th>What it can change</th><th>Your answer</th></tr></thead><tbody>${HOLES.map((s) => `<tr><td><b>${s.no}</b></td><td>${esc(s.title)}</td><td>${esc(s.hole!)}</td><td class="fill"></td></tr>`).join('')}</tbody></table>`

const cost = (l: Line) => (l.price === null ? 'no price' : l.price === 0 ? 'no cost' : euro(l.price))
const known = +(BASKETS.reduce((t, b) => t + sum(b.lines), 0)).toFixed(2), noPrice = BASKETS.flatMap((b) => b.lines).filter((l) => l.price === null).length
const tools = sum(TOOLS), post = sum(POST)
const ids = (l: Line) => l.for.map(([id, n]) => `${tag(id, 'pale')}${n > 1 ? ` × ${n}` : ''}`).join(' ')
const shopping = `<section class="page" id="shopping"><h2>Shopping list</h2>
<p class="lead"><b>${euro(known)}</b> for everything that has a price, and <b>${noPrice} lines without one.</b> So this is not the price of the player. The metal, the prints and the sensor are missing from it.</p>
<p>Nothing is bought. Prices with VAT, read on 24 December 2026 on the shop's own page. Tools: ${euro(tools)} more if you have none. Postage that we know: ${euro(post)}. Buy one basket at a time, in this order: each one waits for the tests of the one before.</p>
${BASKETS.map((b) => `<div class="basket"><h3>${b.no}. ${b.title}<span>${b.lines.every((l) => l.price === null) ? 'no price' : euro(sum(b.lines))}</span></h3><p>Before step ${b.before}. ${rich(b.when)}${b.post ? ` ${rich(b.post)}` : ''}</p>
<table><tbody>${b.lines.map((l) => `<tr><td class="ids">${ids(l)}</td><td>${l.link ? `<a href="${esc(l.link)}">${rich(l.what)}</a>` : rich(l.what)}${l.note ? `. ${rich(l.note)}` : ''}${l.search ? `. <span class="seen">Seen in a search only: ${rich(l.search)}</span>` : ''}</td><td class="money">${cost(l)}</td></tr>`).join('')}</tbody></table></div>`).join('')}
<div class="basket"><h3>Tools<span>${euro(tools)}</span></h3><table><tbody>${TOOLS.map((t) => `<tr><td class="ids">from ${t.from}</td><td>${t.link ? `<a href="${esc(t.link)}">${esc(t.what)}</a>` : esc(t.what)}</td><td class="money">${t.price === null ? 'no price' : euro(t.price)}</td></tr>`).join('')}</tbody></table></div></section>`

const usedIn = (id: string) => STEPS.filter((s) => s.take?.some(([i]) => i === id) || s.again?.includes(id)).map((s) => s.id)
const order = (id: string) => { const m = id.match(/^([A-Z]*)(\d+)/)!; return ['', 'E', 'W', 'A', 'B', 'S', 'T', 'M', 'C', 'K', 'F'].indexOf(m[1]) * 1000 + +m[2] }
const index = `<section class="page" id="parts"><h2>All parts by number</h2><p>1 to 31 are bought parts. E is for the breadboard and the soldering. W, A, B, S, T and M are the wheel. C is the case, K the caps and trays, F the screws and spacers.</p>
<div class="index">${[...ALL.values()].filter((p) => p.count || p.id === '18').sort((a, b) => order(a.id) - order(b.id)).map((p) => `<p>${tag(p.id, 'pale')}<span>${esc(p.name)}${p.count > 1 ? ` <b>× ${p.count}</b>` : ''}</span><i>${usedIn(p.id).join(', ')}</i></p>`).join('')}</div></section>`

const html = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Build one rough player</title><style>
:root { --ink:#1d1d1f; --soft:#6e6e73; --line:#d2d2d7; --pale:#f5f5f7; --red:#c23a22; --tall:${TALL.one}mm }
* { box-sizing:border-box } html { -webkit-text-size-adjust:100% }
body { margin:0 auto; max-width:182mm; padding:0 16px; font:10.2pt/1.42 "Helvetica Neue", Helvetica, Arial, sans-serif; color:var(--ink); background:#fff }
h1 { font-size:33pt; line-height:1.05; letter-spacing:-.02em; margin:0 0 4mm } h2 { font-size:20pt; letter-spacing:-.015em; line-height:1.15; margin:0 0 3mm } h3 { font-size:13.5pt; margin:0 0 2mm; line-height:1.25 } h4 { font-size:9.4pt; margin:0 0 1mm }
p { margin:0 0 2.4mm } ul, ol { margin:0; padding-left:4.6mm } li { margin:0 0 .9mm } ol { padding-left:5.4mm } code { font:.92em ui-monospace, Menlo, Consolas, monospace; background:var(--pale); padding:0 1mm; border-radius:1mm; overflow-wrap:anywhere } a { color:inherit; text-decoration-color:#aaa; text-underline-offset:2px }
.lead { font-size:12.4pt; line-height:1.4 }
.cover { padding-top:16mm } .cover img { width:100%; margin:8mm 0 } .cover .never { border:1.2pt solid var(--red); color:var(--red); border-radius:3mm; padding:3.4mm 4.4mm; font-size:11.4pt; margin:0 }
.from { color:var(--soft); font-size:9.4pt; margin-top:3mm } .page { padding-top:12mm } .toc { columns:2; column-gap:9mm; padding:0; list-style:none } .toc li { break-inside:avoid; margin:0 0 3mm } .toc p { margin:0; color:var(--soft) }
.tag { display:inline-block; background:var(--ink); color:#fff; border-radius:99px; padding:0 2mm; font-size:8.4pt; line-height:4.6mm; min-width:6mm; text-align:center; white-space:nowrap } .tag.pale { background:#fff; color:var(--ink); box-shadow:inset 0 0 0 .8pt #86868b }
.part { padding:5mm 0 6mm } .part p { margin:0; color:var(--soft) } .part h2 { font-size:26pt; margin:0 0 1mm } .part .why { font-size:12pt; color:var(--ink); max-width:150mm }
.step { padding:7mm 0 6mm; border-bottom:.8pt solid var(--line) } .step h3 { font-size:15pt; display:flex; gap:3.4mm; align-items:baseline } .no { color:var(--soft); font-weight:500; min-width:11mm } .tick { margin-left:auto; flex:none; width:5mm; height:5mm; border:1pt solid #86868b; border-radius:1mm; align-self:center }
.need { display:grid; grid-template-columns:auto 1fr; gap:1mm 4mm; margin:0 0 2mm; font-size:9.4pt } dt { color:var(--soft) } dd { margin:0 } .need dd > span { display:inline-block; margin:0 4mm .8mm 0 } .again { color:var(--soft) }
figure { margin:2mm 0 3mm; text-align:center } figure img { display:inline-block; width:100% } .two { --tall:${TALL.two}mm; display:grid; grid-template-columns:1fr 1fr; gap:2mm; align-items:center; justify-items:center } .tight { --tall:${TALL.tight}mm } .tight .two { --tall:${TALL.tightTwo}mm }
.cols { display:grid; grid-template-columns:1fr 1fr; gap:3mm 7mm; font-size:9.7pt } .cols section { break-inside:avoid }
.stop { border-left:1.6mm solid var(--red); background:#fdf1ee; padding:2.2mm 3.4mm; margin:0 0 2.6mm; font-size:9.5pt; break-inside:avoid; border-radius:0 2mm 2mm 0 } .stop b:first-child, .short b { color:var(--red) } .stop p b { color:inherit !important } .stop p { margin:.8mm 0 0 }
table { width:100%; border-collapse:collapse; font-size:9.1pt } th { text-align:left; color:var(--soft); font-weight:500 } td, th { padding:1.1mm 2.4mm 1.1mm 0; border-bottom:.6pt solid var(--line); vertical-align:top } tr { break-inside:avoid } .fill { width:26mm; border-left:.6pt solid var(--line) } .ids { width:33mm; line-height:1.7 } .money { text-align:right; width:19mm; padding-right:0; white-space:nowrap } .seen { color:var(--soft) } .measure { margin-top:4mm } .cols + .measure { break-before:page; margin-top:0 } table + h3 { margin-top:7mm } .first td { padding:2.4mm 3mm 2.4mm 0 } .first p { margin:1mm 0 0 }
.basket { margin:0 0 3mm; padding-top:1.4mm } .basket h3 { display:flex; justify-content:space-between; margin:0 0 .6mm; break-after:avoid } .basket > p { color:var(--soft); margin:0 0 1mm; break-after:avoid }
.index { columns:2; column-gap:8mm; font-size:8.4pt; line-height:1.3 } .index p { display:grid; grid-template-columns:11mm 1fr auto; gap:2mm; align-items:start; margin:0; padding:.45mm 0; border-bottom:.6pt solid var(--line); break-inside:avoid } .index i { font-style:normal; color:var(--soft); font-size:8.2pt; max-width:30mm; text-align:right }
.wide { width:100%; --tall:230mm } .rules li { margin-bottom:1.6mm } .plugs { display:grid; grid-template-columns:1fr 1fr; gap:4mm 8mm } .plugs > div { break-inside:avoid } .plugs p { margin:0; color:var(--soft); font-size:9pt }
@page lying { size:A4 landscape; margin:11mm 14mm 13mm }
@page { size:A4; margin:13mm 14mm 15mm; @bottom-left { content:"One rough player. Never built."; font:8pt Helvetica, Arial, sans-serif; color:#6e6e73 } @bottom-right { content:counter(page); font:8pt Helvetica, Arial, sans-serif; color:#6e6e73 } }
@media print { body { max-width:none; padding:0 } .page, .opens { break-before:page; padding-top:0 } .step { break-inside:avoid; padding:4mm 0 } .part { padding-top:0 } .land { page:lying } .land .wide { --tall:158mm } .step:has(.measure) { break-inside:auto } a { text-decoration:none } h2, h3, h4 { break-after:avoid } }
@media screen { :root { --tall:640px } .two, .tight, .tight .two { --tall:520px } body { font-size:16px; max-width:900px; padding-bottom:80px } .cols, .need, .stop { font-size:15px } table, .index { font-size:14px } h4 { font-size:15px } }
@media screen and (max-width:640px) { .cols, .plugs { grid-template-columns:1fr } .toc, .index { columns:1 } .need { grid-template-columns:1fr } h1 { font-size:34px } .scroll { overflow-x:auto } .scroll table, .scroll img { min-width:680px } }
</style></head><body>
<section class="cover"><h1>Build one rough player</h1><p class="lead">From the first cable on a table to a closed box, in ${STEPS.length} steps.</p>${picture('cover', 'The finished player: screen at the back, wheel in front')}
<p class="never"><b>Nobody has built this yet.</b> Every size and every drawing comes from a model on a computer. No part was bought, cut, printed or connected. Where something is not known, the step says stop.</p><p class="from">${MODEL.revision.endsWith('+') ? '<b>Draft.</b> The 3D model was still being changed. ' : ''}Drawn from the 3D model at revision ${MODEL.revision.replace('+', '')}, 24 December 2026.</p></section>
<section class="page"><h2>Read this first</h2>
<ul class="toc">${PARTS_OF.map((t, i) => `<li><b>${i + 1}. ${t}</b><p>${esc(WHY_OF[i])}</p></li>`).join('')}</ul>
<h3>How to read a step</h3><ul class="rules"><li><b>Coral</b> parts are new in this step or move in it. <b>Grey</b> parts are already there. A dashed arrow shows the way.</li><li>${tag('K2')} is the number of a part. It is the same in the drawings, the lists and the 3D model. Put it on every bag when a parcel arrives.</li><li><b>You</b> stand in front of the player: the wheel is near you, the screen is far away. Left and right are always yours, also in a drawing from behind.</li><li>A <b style="color:var(--red)">red block</b> names something that nobody knows yet. Do not guess there. A wrong guess at a connection can destroy the part.</li><li>All sizes are in mm.</li></ul>
<h3>Seven rules</h3><ol class="rules"><li><b>No power while you change a wire.</b> The computer: shut it down first, then pull the power. The button board: pull its USB cable.</li><li><b>5 V and 3.3 V never meet.</b> The button board and all its parts live on 3.3 V. Only the screen gets 5 V.</li><li><b>Measure before the first power</b>, every time a step asks for it. It takes a minute.</li><li><b>Warm, or a smell: power out.</b> Then look for the reason.</li><li><b>Never into PHONO</b>, and +48 V stays off.</li><li><b>Never press on the bare back of the screen.</b> Hold it by its edges, on a soft cloth.</li><li><b>A sheet with parts under it never lies flat on the table.</b> Two strips of wood, 4 cm high, carry its front and back edge.</li></ol></section>
<section class="page" id="first"><h2>Before you buy anything</h2><p class="lead">The cheapest check needs only paper. Do it before the first order.</p>
<table class="first"><tbody>${FIRST.map((f) => `<tr><td class="ids"><b>${esc(f.cost)}</b></td><td><b>${esc(f.what)}</b><p>${rich(f.how)}</p><p>${rich(f.says)}</p></td></tr>`).join('')}</tbody></table>
<h3>Files that the steps name</h3><p>All of them belong to the project: <a href="https://github.com/eliott2525/dj-decks">github.com/eliott2525/dj-decks</a>. When this manual was made, some of them were still in branches that are not joined with the main one.</p>
<table><tbody>${FILES.map(([f, w, s]) => `<tr><td><code>${f}</code></td><td>${w}</td><td class="money">${s}</td></tr>`).join('')}</tbody></table></section>
<section class="page" id="stops"><h2>What is not known yet</h2><p class="lead">${STOPS.length} stops. ${STOPS.filter((s) => s.kind === 'connection').length} of them protect a part from a wrong guess, ${STOPS.filter((s) => s.kind === 'drawing').length} wait for a drawing. ${HOLES.length} of them can still change the metal, so step 4.1 asks for them before the order.</p>
<table><thead><tr><th></th><th>Stop</th><th>Why</th><th>First in step</th><th>What you can do without it</th></tr></thead><tbody>${STOPS.map((s) => `<tr><td><b>${s.no}</b></td><td>${esc(s.title)}</td><td>${KIND[s.kind]}</td><td>${s.hole && s.no !== 4 && +firstStep(s.no).split('.')[0] >= 4 ? '4.1, ' : ''}${firstStep(s.no)}</td><td>${rich(s.free)}</td></tr>`).join('')}</tbody></table></section>
${shopping}
<section class="page land" id="wiring"><div class="scroll">${picture('wiring-box', 'Wiring diagram: computer, sound card, music sockets, screen and button board', 'wide')}</div></section>
<section class="page"><h2>The cables, box to box</h2>
<div class="scroll"><table><thead><tr><th>No.</th><th>Cable</th><th>From</th><th>To</th><th>Which way round</th><th>Long</th><th>Step</th></tr></thead><tbody>${LINKS.map((l) => `<tr><td>${tag(l.no, 'pale')}</td><td>${esc(l.name)}</td><td>${esc(l.from)}</td><td>${esc(l.to)}</td><td>${esc(l.way)}</td><td>${l.long}</td><td>${[l.desk, l.box].filter(Boolean).join(', ')}</td></tr>`).join('')}</tbody></table></div></section>
<section class="page land"><div class="scroll">${picture('wiring-board', 'Wiring diagram: the 40 pins of the Pico and what each one is joined to', 'wide')}</div></section>
<section class="page"><h2>The six plugs</h2><p>JST XH, 2.5 mm between the contacts. The order of the contacts is agreed between the plans. The board that carries them has not been drawn (stop 4).</p>
<div class="plugs">${PLUGS.map((p) => `<div><h3>${p.id} ${p.name}</h3><p>From ${esc(p.from)}. Cut to ${esc(p.cut)} mm. On the board: ${esc(p.side)}.</p><table><thead><tr><th>Contact</th><th>Wire</th><th>Pin of the Pico</th><th>Goes to</th></tr></thead><tbody>${p.contacts.map((c, i) => `<tr><td>${i + 1}</td><td>${esc(c.is)}</td><td>${esc(c.leg)}</td><td>${esc(c.to)}</td></tr>`).join('')}</tbody></table></div>`).join('')}</div></section>
${STEPS.map(step).join('\n')}
${index}
<p style="color:var(--soft);font-size:8.6pt;margin-top:6mm">Drawn from the 3D model at revision ${MODEL.revision}, with the mark ${MODEL.model}. The pin table comes from the program of the button board. The files are in hardware/manual.</p>
</body></html>
`
await Bun.write(join(out, 'manual.html'), html)

const md = (s: string) => s.replace(/\|/g, '/')
await Bun.write(join(here, 'SHOPPING.md'), `# Shopping list for one rough player

Written by \`write.ts\` from \`shop.ts\`. Do not edit this file.

**${euro(known)} for everything that has a price, and ${noPrice} lines without one.** So this is not the price of the player: the metal, the prints and the sensor are missing from it. **Nothing is bought.** Prices with VAT, read on 24 December 2026 on the shop's own page. Tools are ${euro(tools)} more if you have none. Postage that we know: ${euro(post)}.

Buy one basket at a time, in this order. Each one waits for the tests of the one before. The numbers are the ones in the manual.

${BASKETS.map((b) => `## ${b.no}. ${b.title}: ${b.lines.every((l) => l.price === null) ? 'no price' : euro(sum(b.lines))}

Before step ${b.before}. ${b.when}${b.post ? ` ${b.post}` : ''}

| For | What | Price |
|---|---|---|
${b.lines.map((l) => `| ${l.for.map(([id, n]) => id + (n > 1 ? ` × ${n}` : '')).join(', ') || 'nuts'} | ${l.link ? `[${md(l.what)}](${l.link})` : md(l.what)}${l.note ? `. ${md(l.note)}` : ''}${l.search ? `. Seen in a search only: ${md(l.search)}` : ''} | ${md(cost(l))} |`).join('\n')}`).join('\n\n')}

## Tools: ${euro(tools)}

| From step | What | Price |
|---|---|---|
${TOOLS.map((t) => `| ${t.from} | ${t.link ? `[${t.what}](${t.link})` : t.what} | ${t.price === null ? 'no price' : euro(t.price)} |`).join('\n')}
`)
console.log(`manual.html ${(html.length / 1e6).toFixed(1)} MB, ${STEPS.length} steps, ${euro(known)} known, ${noPrice} lines without a price`)
