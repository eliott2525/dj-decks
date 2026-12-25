'use strict'

// Songs in the hand, from the list to a deck or a playlist. `app.carry(event, load)` begins it at a pointerdown, and
// `app.receive(element, {over, leave, drop})` makes a place that takes songs. `load` is {ids, items, from, label}:
// items are the numbers of the places in the playlist `from`, when the songs come out of one.
;(() => {
  const places = []
  let hand = null

  // The last place that was made lies on top.
  const under = event => places.findLast(place => {
    const box = place.element.getBoundingClientRect()
    return box.width && event.clientX >= box.left && event.clientX < box.right
      && event.clientY >= box.top && event.clientY < box.bottom
  })

  app.receive = (element, { over = () => true, leave = () => {}, drop }) => places.push({ element, over, leave, drop })

  app.carry = (event, load) => {
    if (event.button) return
    hand = { load, x: event.clientX, y: event.clientY, moving: false, place: null }
  }
  // Whether the last press became a carry. A click that ends one opens nothing.
  app.carrying = () => !!hand?.moving

  function end(event, take) {
    const { load, place, moving } = hand
    hand = null
    document.getElementById('carried').hidden = true
    document.body.classList.remove('carrying')
    place?.leave(load)
    if (take && moving) place?.drop(load, event)
  }

  addEventListener('pointermove', event => {
    if (!hand) return
    // Let go where nobody told us, such as over a menu.
    if (!event.buttons) return end(event, false)
    if (!hand.moving && Math.hypot(event.clientX - hand.x, event.clientY - hand.y) < 5) return
    const box = document.getElementById('carried')
    if (!hand.moving) {
      hand.moving = true
      box.textContent = hand.load.label
      box.hidden = false
      document.body.classList.add('carrying')
    }
    box.style.transform = `translate(${event.clientX + 12}px, ${event.clientY + 8}px)`
    const next = under(event), takes = next?.over(hand.load, event) ? next : null
    if (hand.place && hand.place !== takes) hand.place.leave(hand.load)
    hand.place = takes
  })
  addEventListener('pointerup', event => { if (hand) end(event, true) })
  addEventListener('pointercancel', event => { if (hand) end(event, false) })
  addEventListener('blur', event => { if (hand) end(event, false) })
  addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !hand?.moving) return
    event.stopImmediatePropagation()
    end(event, false)
  }, true)
})()
