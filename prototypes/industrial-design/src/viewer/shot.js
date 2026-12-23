// A bare page for preview pictures: one direction, one camera.
import designs from '../designs/index.js'
import { FIT } from '../kit/frame.js'
import { Stage } from './stage.js'
const stage = new Stage(document.querySelector('canvas'))
window.shot = async ({ design, finish, view, mood = 'day', set = {}, press = [] }) => {
  const d = designs.find((x) => x.id === design)
  await document.fonts.ready
  if (stage.design !== d || stage.finishId !== finish) stage.show(d, finish)
  stage.setMood(mood)
  document.body.style.background = mood === 'club' ? '#0b0b0f' : '#dcddde'
  for (const [k, v] of Object.entries(set)) stage.set(stage.controls.get(k), v)
  for (const k of press) stage.press(stage.controls.get(k))
  stage.look(typeof view === 'string' ? { ...d.views[view], fit: FIT[view] } : view, 0)
  await new Promise((r) => setTimeout(r, 120))
  stage.update()
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))
  const i = stage.renderer.info
  return { calls: i.render.calls, triangles: i.render.triangles, programs: i.programs.length }
}
window.ready = true
