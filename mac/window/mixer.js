'use strict'

// The strip of each deck: High, Mid, Low and the volume. In the top bar: the outputs and how late the sound was.
app.part('mixer', () => {
  const late = app.element('<span id="late" title="Blocks of sound that came too late since Decks was opened"></span>',
    document.getElementById('sound'))

  const sides = [0, 1].map(deck => {
    const name = 'AB'[deck]
    const strip = app.piece('chan', deck, `<b>${name}</b>
      <div class="fader" role="slider" tabindex="0" aria-label="Volume, deck ${name}" aria-valuemin="0" aria-valuemax="1"><i></i></div>`)
    const fader = strip.lastElementChild
    const volume = app.control(value => {
      fader.firstElementChild.style.top = `calc((100% - 16px) * ${1 - value})`
      fader.setAttribute('aria-valuenow', value.toFixed(3))
    }, value => app.turn('fader', deck, value))
    const move = event => {
      const box = fader.getBoundingClientRect()
      volume.move(app.clamp(1 - (event.clientY - box.top - 8) / (box.height - 16), 0, 1))
    }
    fader.onpointerdown = event => {
      if (event.button) return
      fader.setPointerCapture(event.pointerId)
      volume.hold(true)
      move(event)
    }
    fader.onpointermove = event => { if (fader.hasPointerCapture(event.pointerId)) move(event) }
    fader.onpointerup = fader.onpointercancel = () => volume.hold(false)
    return { take: asked => volume.take(app.state.controls.fader[deck], asked) }
  })
  app.on('state', asked => {
    for (const side of sides) side.take(asked)
    late.textContent = app.state.late ? app.state.late.toLocaleString() + ' late' : ''
  })
})
