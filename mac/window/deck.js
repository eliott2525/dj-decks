'use strict'

// The hands of each deck: Cue, Play, jump, loop, tempo and key lock, and what is on it.
app.part('deck', () => {
  const text = (element, value) => { if (element.textContent !== value) element.textContent = value }

  const sides = [0, 1].map(deck => {
    const name = 'AB'[deck]
    const back = app.piece('back', deck)
    const hands = app.piece('hands', deck, `<button class="round cue" aria-label="Cue, deck ${name}">CUE</button>
      <button class="round play" aria-label="Play, deck ${name}">▶</button>`)
    const art = app.piece('art', deck, '<img class="cover" alt="">')
    const who = app.piece('name', deck, '<b class="cut"></b><span class="cut"></span>')
    app.piece('tools', deck)
    const facts = app.piece('facts', deck, '<div><b></b><small>BPM</small></div><div><b></b><small>key</small></div><div><b></b><small></small></div>')
    const [cue, play] = hands.children

    play.onpointerdown = event => { if (!event.button) app.press(deck, 'play', undefined, event) }
    cue.onpointerdown = event => {
      if (event.button) return
      cue.setPointerCapture(event.pointerId)
      app.press(deck, 'cueDown', undefined, event)
    }
    cue.onpointerup = cue.onpointercancel = event => app.press(deck, 'cueUp', undefined, event)

    app.receive(back, {
      over: () => { back.classList.add('over'); return true },
      leave: () => back.classList.remove('over'),
      drop: load => app.load(deck, load.ids[0]),
    })

    return {
      show() {
        const on = app.decks[deck], picture = on && app.covers.get(on.id)?.data
        text(who.firstElementChild, on?.title ?? 'Drop a song here')
        text(who.lastElementChild, on?.artist ?? '')
        art.firstElementChild.hidden = !picture
        if (picture) art.firstElementChild.src = picture
        play.setAttribute('aria-pressed', on?.state === 'playing')
        text(play, on?.state === 'playing' ? '❚❚' : '▶')
        cue.disabled = play.disabled = !on
        text(facts.children[0].firstElementChild, on?.grid ? (on.grid.bpm * (1 + on.tempo)).toFixed(1) : '')
        text(facts.children[1].firstElementChild, on ? app.songs.get(on.id)?.key ?? '' : '')
      },
      paint(at) {
        const on = app.decks[deck], p = app.place(deck, at), [left, gone] = facts.children[2].children
        text(left, on ? '−' + app.clock(on.seconds - p) : '')
        text(gone, on ? app.clock(p) : '')
      },
    }
  })
  const show = () => { for (const side of sides) side.show() }
  app.on('decks', () => app.decks.forEach((on, deck) => app.covers.want('deck' + deck, on ? [on.id] : [])))
  for (const what of ['state', 'cover', 'song']) app.on(what, show)
  app.on('frame', at => { for (const side of sides) side.paint(at) })
  addEventListener('keydown', event => {
    if (event.key !== ' ' || event.target.matches('input, textarea')) return
    event.preventDefault()
    if (!event.repeat && app.decks[app.active]) app.press(app.active, 'play', undefined, event)
  })
})
