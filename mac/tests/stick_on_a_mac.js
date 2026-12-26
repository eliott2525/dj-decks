'use strict'

// For stick_on_a_mac.sh, which puts it into the page of the real app: what the owner did before the stick comes. They
// corrected the beats of one song, and made a playlist in an order of their own.
;(() => {
  async function begin() {
    const find = title => [...app.songs.values()].find(song => song.title === title)
    while (!find('Numbered') || !find('Quiet') || [...app.songs.values()].some(song => song.waiting === 'analysis')) {
      await new Promise(done => setTimeout(done, 300))
    }
    const songs = [find('Quiet').id, find('Numbered').id]
    await app.change('edit', { id: songs[1], field: 'grid', value: { first: .501, bpm: 120, bar: true } })
    const { made } = await app.change('playlistMake', { name: 'Warm-up' })
    await app.change('playlistAdd', { id: made, ids: songs, twice: true })
  }
  if (app.ready) begin()
  else app.on('ready', begin)
})()
