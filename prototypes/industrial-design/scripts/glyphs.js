// Turns the letters of the open fonts into outlines, so markings stay sharp at any zoom and no font file is needed.
import { readFileSync, writeFileSync } from 'node:fs'
import opentype from 'opentype.js'
import { FONTS } from '../src/kit/fonts.js'

const here = new URL('..', import.meta.url).pathname
const chars = [...Array.from({ length: 95 }, (_, i) => String.fromCharCode(32 + i)), '±', '−', '½', '×', '·', '°', '–']
const out = {}
for (const [name, { file }] of Object.entries(FONTS)) {
  const data = readFileSync(`${here}node_modules/@fontsource/${file}.woff`)
  const font = opentype.parse(data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength))
  const k = 1000 / font.unitsPerEm, r = (v) => Math.round(v * k)
  const cap = font.charToGlyph('H').getBoundingBox().y2 * k
  const glyphs = {}
  for (const ch of chars) {
    const g = font.charToGlyph(ch)
    if (!g || g.index === 0) continue
    glyphs[ch] = [r(g.advanceWidth), g.path.commands.map((c) => [c.type, ...['x1', 'y1', 'x2', 'y2', 'x', 'y'].filter((f) => f in c).map((f) => r(c[f]))])]
  }
  out[name] = { cap: Math.round(cap), glyphs }
  console.log(name, Object.keys(glyphs).length, 'letters, cap height', Math.round(cap))
}
writeFileSync(`${here}src/kit/glyphs.json`, JSON.stringify(out))
