// Makes the music of the prototype as files, so that the prototype and the real program show the same songs. All of it is
// calculated: names, covers and sound.
//
//   bun screen/test/music.js FOLDER [ID...]
//
// FOLDER/songs.tsv   all 5,000 songs, one per line. The last column is the file, or empty
// FOLDER/music/*     the songs with these numbers, as FLAC with tags and a cover. Without numbers: 17 42 88 131
import { mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { run, RATE } from '../../prototypes/deck-screen/core/maker.js'
import { tracks } from '../../prototypes/deck-screen/core/library.js'

const [folder, ...asked] = process.argv.slice(2)
if (!folder) throw Error('say where: bun screen/test/music.js FOLDER [ID...]')
const ids = asked.length ? asked.map(Number) : [17, 42, 88, 131]
const TODAY = Date.UTC(2026, 11, 24) / 864e5, here = import.meta.dir
mkdirSync(`${folder}/music`, { recursive: true }); mkdirSync(`${folder}/covers`, { recursive: true })
const file = (t) => `${String(t.id).padStart(4, '0')} ${t.artist} - ${t.full}.flac`.replace(/[/:]/g, ' ')

/** Draws the covers with the code of the prototype, in a browser without a window. */
async function covers() {
  const built = await Bun.build({ entrypoints: [`${here}/covers.js`], target: 'browser' })
  if (!built.success) throw Error(built.logs.join('\n'))
  const page = `${folder}/covers.html`
  writeFileSync(page, `<!doctype html><body><script>window.ids=${JSON.stringify(ids)}</script><script type="module">${(await built.outputs[0].text()).replaceAll('</script', '<\\/script')}</script>`)
  const chrome = Bun.spawn([process.env.CHROME ?? 'google-chrome', '--headless=new', '--disable-gpu', '--no-sandbox', '--virtual-time-budget=20000', `--user-data-dir=${folder}/chrome`, '--dump-dom', `file://${page}`], { stdout: 'pipe', stderr: 'ignore' })
  const dom = await new Response(chrome.stdout).text(), found = [...dom.matchAll(/<img id="c(\d+)" src="data:image\/png;base64,([^"]+)"/g)]
  if (found.length !== ids.length) throw Error(`${found.length} covers instead of ${ids.length}`)
  for (const [, id, data] of found) writeFileSync(`${folder}/covers/${id}.png`, Buffer.from(data, 'base64'))
  rmSync(`${folder}/chrome`, { recursive: true, force: true }); rmSync(page)
}

async function music(t) {
  const tags = { title: t.full, artist: t.artist, album: t.label, genre: t.genre }
  const out = Bun.spawn(['ffmpeg', '-y', '-loglevel', 'error', '-threads', '1', '-f', 'f32le', '-ar', String(RATE), '-ac', '2', '-i', '-', '-i', `${folder}/covers/${t.id}.png`,
    '-map', '0:a', '-map', '1:v', '-c:v', 'copy', '-disposition:v', 'attached_pic', '-c:a', 'flac', '-sample_fmt', 's16', ...Object.entries(tags).flatMap(([k, v]) => ['-metadata', `${k}=${v}`]), `${folder}/music/${file(t)}`], { stdin: 'pipe' })
  const port = { postMessage: (m) => { if (m.pcm) out.stdin.write(new Uint8Array(m.pcm, 0, m.frames * 8)) } }
  await run({ track: t, port, serial: 1, gentle: false }, () => {})
  await out.stdin.end()
  if (await out.exited) throw Error(`ffmpeg stopped at ${t.id}`)
}

const line = (t) => [t.id, t.full, t.artist, t.label, t.genre, t.bpm, t.key, t.seconds, t.first, TODAY - t.days, t.crates.join(';'), ids.includes(t.id) ? file(t) : ''].join('\t')
writeFileSync(`${folder}/songs.tsv`, `${tracks.map(line).join('\n')}\n`)
await covers()
for (const id of ids) await music(tracks[id])
console.log(`${ids.length} songs in ${folder}/music, ${tracks.length} names in ${folder}/songs.tsv`)
