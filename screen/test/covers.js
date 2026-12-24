// Runs in the browser that `music.js` starts: draws the covers and leaves them in the page as pictures.
import { tracks } from '../../prototypes/deck-screen/core/library.js'
import { cover } from '../../prototypes/deck-screen/screen/cover.js'

for (const id of window.ids) {
  const canvas = document.createElement('canvas')
  canvas.style.width = '600px'; canvas.style.display = 'block'
  document.body.append(canvas); cover(canvas, tracks[id])
  const picture = document.createElement('img'), src = canvas.toDataURL('image/png')
  canvas.remove(); picture.id = `c${id}`; picture.src = src; document.body.append(picture)
}
