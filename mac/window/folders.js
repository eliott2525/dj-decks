'use strict'

// Music in: a folder is chosen, its songs are prepared, and the line at the bottom of the sidebar says how far it is.
app.part('folders', () => {
  const box = document.getElementById('in')
  const add = app.element('<button id="add"><span class="cut">Add music</span></button>', box)
  const line = app.element('<p id="progress" role="status" hidden></p>', box)

  async function scan(op) {
    add.disabled = true
    try {
      const answer = await app.call(op)
      if (answer?.warnings?.length) app.say(answer.warnings[0])
    } catch (error) { app.say(error.message) }
    add.disabled = false
    line.hidden = true
    await app.refresh().catch(error => app.say(error.message))
  }
  add.onclick = () => scan('choose')
  addEventListener('decks-open', () => scan('choose'))
  app.on('progress', ({ stage, done, total }) => {
    line.hidden = false
    line.textContent = stage + (total ? ` ${done.toLocaleString()} of ${total.toLocaleString()}` : '')
  })
  // After quitting in the middle, it goes on where it was.
  app.on('ready', () => app.call('continue').then(() => app.refresh()).catch(() => {}))
})
