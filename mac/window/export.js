'use strict'

// Music out: playlists onto a stick, for the player.
app.part('export', () => {
  app.element('<button id="copy"><span class="cut">Copy to a stick</span></button>', document.getElementById('out'))
    .onclick = () => app.say('Copying to a stick isn’t in the new window yet.')
})
