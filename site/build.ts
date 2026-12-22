// Turns the Markdown files into the website in dist/.
import { cpSync, existsSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { Marked } from 'marked'
import { type Chapter, read, readRoadmap, readState, root, slug } from './content'

const dist = join(root, 'dist')
const repo = 'https://github.com/eliott2525/dj-decks'
const state = readState()
const stages = readRoadmap()
const status = (n: number) => (n < state.chapter ? 'done' : n === state.chapter ? 'now' : 'later')
const statusText = { done: 'Finished', now: 'We are here', later: 'Not started' }

/** Links between files become links between pages. */
function link(href: string) {
  if (/^(https?:|#)/.test(href)) return href
  const [path, hash] = href.split('#')
  const end = hash ? `#${hash}` : ''
  const chapter = path.match(/(\d\d)-[^/]+\/README\.md$/)
  if (chapter) return `chapter-${Number(chapter[1])}.html${end}`
  if (path.endsWith('ROADMAP.md') || path.endsWith('STATE.md')) return `index.html${end}`
  if (path.endsWith('tour/README.md')) return `inside-the-engine.html${end}`
  if (path.endsWith('SPEC.md')) return `engine.html${end}`
  if (path.endsWith('DECISIONS.md')) return `decisions.html${end}`
  return `${repo}/blob/main/${path.replace(/^(\.\.\/)+/, '')}${end}`
}

function markdown(text: string, folder = '') {
  const marked = new Marked({
    renderer: {
      heading({ tokens, depth }) {
        const inner = this.parser.parseInline(tokens)
        return `<h${depth} id="${slug(inner)}">${inner}</h${depth}>\n`
      },
      link({ href, tokens }) {
        return `<a href="${link(href)}">${this.parser.parseInline(tokens)}</a>`
      },
      paragraph({ tokens }) {
        const [only] = tokens
        if (tokens.length !== 1 || only.type !== 'image') return `<p>${this.parser.parseInline(tokens)}</p>\n`
        // picture.html next to picture.svg is the interactive version of the same picture.
        const live = join(folder, only.href.replace(/\.svg$/, '.html'))
        return existsSync(join(root, live)) ? read(live) : `<figure>${read(join(folder, only.href))}</figure>`
      },
    },
  })
  return (marked.parse(text) as string)
    .replaceAll('<table>', '<div class="table"><table>').replaceAll('</table>', '</table></div>')
    .replaceAll('<td>Yes</td>', '<td class="yes">Yes</td>').replaceAll('<td>Your call</td>', '<td class="ask">Your call</td>')
    .replaceAll('<td>Later</td>', '<td class="later">Later</td>')
}

const page = (title: string, body: string, current: string, head = '') => `<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${title}</title>
<link rel="icon" href="icon.svg">
<link rel="stylesheet" href="style.css">${head}
<header><a class="home" href="index.html">DJ decks</a><nav>
<a href="index.html"${current === 'home' ? ' aria-current="page"' : ''}>Roadmap</a>
<a href="decisions.html"${current === 'decisions' ? ' aria-current="page"' : ''}>Decisions</a>
<a href="engine.html"${current.includes('plan') ? ' aria-current="page"' : ''}>Engine plan</a>
<a href="inside-the-engine.html"${current === 'tour' ? ' aria-current="page"' : ''}>Inside the engine</a>
<a href="${repo}">GitHub</a></nav></header>
<main class="${current}">${body}</main>
</html>`

function chapterRow(c: Chapter) {
  const s = status(c.number)
  return `<details class="chapter ${s}" id="chapter-${c.number}"${s === 'now' ? ' open' : ''}>
<summary><span class="lamp">${c.number}</span><span class="title">${c.name}</span><span class="status">${statusText[s]}</span></summary>
<dl><div><dt>You need to know</dt><dd>${c.know}</dd></div><div><dt>We do</dt><dd>${c.doing}</dd></div><div><dt>Finished when</dt><dd>${c.test}</dd></div></dl>
${c.folder ? `<a class="button" href="chapter-${c.number}.html">Open chapter ${c.number}</a>` : ''}
</details>`
}

const all = stages.flatMap((s) => s.chapters)
const drawing = read('site/decks.svg')
  .replace(/class="part" data-chapter="(\d+)"/g, (_, n) => `class="part is-${status(Number(n))}" data-chapter="${n}"`)
  .replace(/<g class="tag" data-chapter="(\d+)">(.*?)<\/g>/g, (_, n, inner) =>
    `<a class="tag" data-chapter="${n}" href="#chapter-${n}" aria-label="Chapter ${n}, ${all[n - 1].name}">${inner}</a>`)

const home = `<h1>Building DJ decks from zero</h1>
<p class="lead">Two players and a mixer that work without a laptop. There are ${all.length} chapters, in order. Each one ends with something that works.</p>
<section class="here"><h2>You are at chapter ${state.chapter}: ${state.name}</h2>${markdown(state.next)}<a class="button" href="chapter-${state.chapter}.html">Open chapter ${state.chapter}</a></section>
<figure class="decks">${drawing}<figcaption>Dashed parts don’t exist yet. They turn solid when their chapter is finished. <span class="wide">Each number is the chapter that builds the part. Click one to read about it.</span></figcaption></figure>
<div id="roadmap">${stages.map((s) => `<section class="stage"><div class="about"><h2>${s.name}</h2>${markdown(s.intro)}<p class="result"><b>You end up with</b> ${s.result}</p></div><div>${s.chapters.map(chapterRow).join('\n')}</div></section>`).join('\n')}</div>
<script>
const open = () => { const d = document.querySelector(location.hash || '#none'); if (d?.matches('details')) { d.open = true; d.scrollIntoView({ block: 'center' }) } }
addEventListener('hashchange', open); open()
for (const el of document.querySelectorAll('details.chapter')) {
  const light = (on) => document.querySelectorAll('.part[data-chapter="' + el.id.slice(8) + '"]').forEach((p) => p.classList.toggle('is-lit', on))
  el.onpointerenter = () => light(true); el.onpointerleave = () => light(false)
}
</script>`

rmSync(dist, { recursive: true, force: true })
mkdirSync(join(dist, 'fonts'), { recursive: true })
for (const weight of [400, 700])
  cpSync(join(root, `node_modules/@fontsource/b612/files/b612-latin-${weight}-normal.woff2`), join(dist, `fonts/b612-${weight}.woff2`))
cpSync(join(root, 'site/style.css'), join(dist, 'style.css'))
cpSync(join(root, 'site/icon.svg'), join(dist, 'icon.svg'))
writeFileSync(join(dist, 'index.html'), page('DJ decks', home, 'home'))
writeFileSync(join(dist, 'decisions.html'), page('Decisions, DJ decks', markdown(read('DECISIONS.md')), 'decisions'))
writeFileSync(join(dist, 'engine.html'), page('Building the sound engine, DJ decks', markdown(read('engine/SPEC.md'), 'engine'), 'lesson plan'))
// The page that explains the engine, with the engine itself in it.
cpSync(join(root, 'engine/tour'), join(dist, 'tour'), { recursive: true, filter: (f) => !/\.(html|md|rs|toml)$/.test(f) })
writeFileSync(join(dist, 'inside-the-engine.html'), page('The sound engine, from top to bottom', read('engine/tour/page.html'), 'tour',
  '<link rel="stylesheet" href="tour/tour.css"><script type="module" src="tour/main.js"></script>'))
for (const c of all) {
  if (!c.folder) continue
  const folder = `chapters/${c.folder}`
  const body = `<p class="where">Chapter ${c.number} of ${all.length}</p>${markdown(read(`${folder}/README.md`), folder)}`
  writeFileSync(join(dist, `chapter-${c.number}.html`), page(`${c.name}, DJ decks`, body, 'lesson'))
}
console.log(`Built the roadmap, the decisions, the engine plan and ${all.filter((c) => c.folder).length} chapter(s) in dist/`)
