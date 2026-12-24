// A long list with rows of different heights. Only the rows in view exist. When rows come, go or open, the others glide.
import { HIGH } from './picture.js'

export function rows({ box, make, tall, paint }) {
  const space = document.createElement('div'), live = new Map(), free = []
  space.className = 'space'; box.append(space)
  let extra = [], glide = 0
  const me = { items: [], live,
    top(i) { let y = i * HIGH; for (const e of extra) if (e.i < i) y += e.more; return y },
    /** The row at a height in the list. */
    at(y) {
      let more = 0
      for (const e of extra) { const a = e.i * HIGH + more; if (y < a) break; if (y < a + HIGH + e.more) return e.i; more += e.more }
      return Math.floor((y - more) / HIGH)
    },
    set(items, move = false) { me.items = items; me.measure(move) },
    measure(move = false) {
      extra = me.items.flatMap((t, i) => { const h = tall(t); return h === HIGH ? [] : [{ i, more: h - HIGH }] })
      space.style.height = `${me.top(me.items.length)}px`; me.draw(move)
    },
    draw(move = false) {
      const y = box.scrollTop, end = y + box.clientHeight, want = new Map()
      for (let i = Math.max(0, me.at(y) - 1); i < me.items.length && me.top(i) < end; i++) want.set(me.items[i].id, i)
      for (const [id, e] of live) if (!want.has(id)) { live.delete(id); e.hidden = true; e.style.transition = 'none'; free.push(e) }
      if (move) { clearTimeout(glide); glide = setTimeout(() => { for (const e of live.values()) e.style.transition = 'none' }, 200) }
      for (const [id, i] of want) {
        let e = live.get(id)
        const old = !!e
        if (!e) { e = free.pop() ?? space.appendChild(make()); live.set(id, e); e.hidden = false; e.style.transition = 'none' }
        else if (move) e.style.transition = 'transform .17s cubic-bezier(.2,.8,.2,1)'
        const t = me.items[i], place = `translateY(${me.top(i)}px)`
        if (e.place !== place || !old) { e.style.transform = place; e.place = place }
        e.style.height = `${tall(t)}px`; e.index = i; e.track = t; paint(e, t, i, !old)
      }
    },
    show(i, middle = false) {
      if (i < 0) return
      const a = me.top(i), h = tall(me.items[i])
      if (middle) box.scrollTop = a - (box.clientHeight - h) / 2
      else if (a < box.scrollTop) box.scrollTop = a
      else if (a + h > box.scrollTop + box.clientHeight) box.scrollTop = a + h - box.clientHeight
    },
  }
  box.addEventListener('scroll', () => me.draw(), { passive: true })
  return me
}
