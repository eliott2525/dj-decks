'use strict'

// The big waveform of each deck, which moves under the hand and with the music, and the whole song above it.
app.part('scroll', () => {
  const sides = [0, 1].map(deck => {
    const whole = app.piece('whole', deck, '<canvas></canvas><i></i><u></u>')
    const big = app.piece('big', deck, '<canvas></canvas>')
    whole.onpointerdown = event => {
      const on = app.decks[deck], box = whole.getBoundingClientRect()
      if (on && !event.button) app.press(deck, 'seek', (event.clientX - box.left) / box.width * on.seconds, event)
    }
    let drawn = ''

    return {
      paint(at) {
        const on = app.decks[deck], wave = on && app.waves.get(on.id), p = app.place(deck, at)
        const want = [on?.id, !!wave, whole.clientWidth].join()
        if (want !== drawn) {
          drawn = want
          if (wave?.data) waves.bars(whole.firstElementChild, wave)
          else waves.fit(whole.firstElementChild)
        }
        const part = on ? p / on.seconds * 100 + '%' : 0
        whole.children[1].style.width = whole.children[2].style.left = part
        // Seven seconds around the place. This first version draws every frame again.
        const { ctx, w, h, scale } = waves.fit(big.firstElementChild)
        if (!wave?.data) return
        const span = 7.6 * (1 + on.tempo), first = Math.floor((p - span / 2) * wave.rate), columns = span * wave.rate
        ctx.fillStyle = '#9d9da4'
        for (let x = 0; x < w; x += scale) {
          const i = 4 * Math.floor(first + x / w * columns)
          if (i < 0 || i >= wave.data.length) continue
          const tall = wave.data[i] / 255 * (h - 2)
          ctx.fillRect(x, deck ? 0 : h - tall, scale, tall)
        }
        ctx.fillStyle = getComputedStyle(big).getPropertyValue('--head')
        ctx.fillRect(w / 2 - scale, 0, 2 * scale, h)
      },
    }
  })
  app.on('decks', () => app.decks.forEach((on, deck) => app.waves.want('deck' + deck, on ? [on.id] : [])))
  app.on('frame', at => { for (const side of sides) side.paint(at) })
})
