// Turns the rendered PNGs in renders/png/<design>-<finish>-<view>/ into renders/<design>-<view>.webp for the page.
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { createCanvas, loadImage } from '@napi-rs/canvas'
const here = new URL('../renders', import.meta.url).pathname
for (const folder of readdirSync(join(here, 'png'))) for (const file of readdirSync(join(here, 'png', folder))) {
  const image = await loadImage(readFileSync(join(here, 'png', folder, file))), canvas = createCanvas(image.width, image.height)
  canvas.getContext('2d').drawImage(image, 0, 0)
  const webp = await canvas.encode('webp', 86), name = file.replace('.png', '.webp')
  writeFileSync(join(here, name), webp); console.log(name, `${image.width} x ${image.height}`, `${Math.round(webp.length / 1024)} kB`)
}
