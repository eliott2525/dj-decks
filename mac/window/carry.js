'use strict'

// Songs in the hand, from the list to a deck or a playlist. `app.carry(event, load)` begins it at a pointerdown, and
// `app.receive(element, {over, leave, drop, scroll})` makes a place that takes them. README.md says what a load has.
;(() => {
  // So close to an edge, in pixels, the place under the hand scrolls along. At the edge itself it goes this fast, in
  // pixels a second. A hand on its way to a deck passes the edge in less than PASSING.
  const EDGE = 44, FAST = 1100, PASSING = 160
  const places = [], box = document.getElementById('carried')
  const words = document.createElement('span')
  words.className = 'cut'
  // `spent`: the last press became a carry, so the click at its end means nothing.
  let hand = null, spent = false

  // The last place that was made lies on top. A playlist in the hand only goes where the place knows playlists.
  const under = ({ clientX: x, clientY: y }, load) => places.findLast(place => {
    if (load.list && !place.lists) return false
    const around = place.element.getBoundingClientRect()
    return around.width && x >= around.left && x < around.right && y >= around.top && y < around.bottom
  })

  app.receive = (element, { over = () => true, leave = () => {}, drop, scroll = () => null, lists = false }) =>
    places.push({ element, over, leave, drop, scroll, lists })

  app.carry = (event, load) => {
    if (event.button || event.ctrlKey) return
    hand = { load, at: event, from: event, moving: false, place: null, sheet: null, waits: 0, last: 0, rest: 0 }
  }
  app.carrying = () => !!hand?.moving || spent

  const put = ({ clientX: x, clientY: y }) => {
    box.style.transform = `translate(${Math.min(x + 12, innerWidth - box.offsetWidth - 8)}px, ${
      Math.min(y + 8, innerHeight - box.offsetHeight - 8)}px)`
  }

  function take() {
    const { ids = [], label } = hand.load
    hand.moving = true
    // The first three lie on each other.
    const covers = ids.slice(0, 3).map(id => app.covers.get(id)?.data).filter(Boolean)
    box.replaceChildren(...covers.map(src => Object.assign(new Image(), { src, alt: '', className: 'cover' })), words)
    words.textContent = ids.length > 1 ? ids.length.toLocaleString() + ' songs' : label
    box.className = ''
    box.hidden = false
    document.body.classList.add('carrying')
    // What is typed in a field is ready now.
    if (document.activeElement.matches('input')) document.activeElement.blur()
  }

  function aim() {
    const { load, at } = hand
    const next = under(at, load), takes = next?.over(load, at) ? next : null
    if (hand.place && hand.place !== takes) hand.place.leave(load)
    hand.place = takes
    // Past the edge, such as below the window, the last place still scrolls.
    if (next) hand.sheet = next.scroll(load)
    else if (hand.sheet) {
      const { left, right } = hand.sheet.getBoundingClientRect()
      if (at.clientX < left || at.clientX >= right) hand.sheet = null
    }
  }

  function along(now) {
    if (!hand?.moving) return
    const passed = Math.min(now - hand.last, 50) / 1000, sheet = hand.sheet
    hand.last = now
    const { top, bottom } = sheet?.getBoundingClientRect() ?? {}, y = hand.at.clientY
    const deep = !sheet ? 0 : y < top + EDGE ? y - top - EDGE : y > bottom - EDGE ? y - bottom + EDGE : 0
    if (!deep) hand.waits = now
    if (now - hand.waits < PASSING) return
    // Whole pixels, because a browser can forget the rest.
    hand.rest += app.clamp(deep / EDGE, -1, 1) * FAST * passed
    const step = Math.trunc(hand.rest), before = sheet.scrollTop
    hand.rest -= step
    sheet.scrollTop += step
    if (sheet.scrollTop !== before) aim()
  }

  function end(give) {
    const { load, place, moving, at, from } = hand
    hand = null
    if (!moving) return
    spent = true
    document.body.classList.remove('carrying')
    place?.leave(load)
    if (give && place && place.drop(load, at) !== false) box.hidden = true
    else {
      // They go back to where they were.
      box.classList.add('home')
      put(from)
      setTimeout(() => { if (!hand?.moving) box.hidden = true }, 180)
    }
  }

  addEventListener('pointerdown', () => { spent = false }, true)
  addEventListener('click', event => {
    if (!spent) return
    spent = false
    event.stopImmediatePropagation()
    event.preventDefault()
  }, true)
  // A browser would carry the picture of a cover by itself, and the hand would lose it.
  addEventListener('dragstart', event => event.preventDefault())
  addEventListener('pointermove', event => {
    if (!hand) return
    // Let go where nobody told us, such as over a menu.
    if (!event.buttons) return end(false)
    hand.at = event
    if (!hand.moving) {
      if (Math.hypot(event.clientX - hand.from.clientX, event.clientY - hand.from.clientY) < 5) return
      take()
    }
    put(event)
    aim()
  })
  addEventListener('pointerup', event => {
    if (!hand) return
    if (hand.moving) {
      hand.at = event
      aim()
    }
    end(true)
  })
  addEventListener('pointercancel', () => { if (hand) end(false) })
  addEventListener('blur', () => { if (hand) end(false) })
  addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !hand?.moving) return
    event.stopImmediatePropagation()
    event.preventDefault()
    end(false)
  }, true)
  app.on('frame', along)
})()
