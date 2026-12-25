'use strict'

// For mix_on_a_mac.sh, which puts it into the page of the real app: it puts the two longest songs onto the decks. Then it
// says once a second what the program says about them, and where the controls are that a mouse can take. A page can't
// write a file, so the names of three playlists carry the words out. The third one says when blocks came late, and why.
;(() => {
  const round = value => Math.round(value * 100) / 100
  const line = (first, all) => first + ' ' + Object.entries(all).map(([name, value]) => name + '=' + value).join(' ')
  function middle(label) {
    const one = [...document.querySelectorAll(`[aria-label="${label}"]`)].find(one => one.getClientRects().length)
    if (!one) return 'nowhere'
    const box = one.getBoundingClientRect()
    return Math.round(box.x + box.width / 2) + ',' + Math.round(box.y + box.height / 2)
  }

  async function begin() {
    const songs = [...app.songs.values()].sort((a, b) => b.seconds - a.seconds || a.title.localeCompare(b.title))
    const make = async name => (await app.change('playlistMake', { name, ids: [] })).made
    const said = await make('mix begins'), places = await make('places begin'), lates = await make('lates begin')
    const news = []
    let gaps = 0
    for (const deck of [0, 1]) await app.load(deck, songs[deck].id)
    setInterval(() => {
      const { decks, controls, late, times, blocks, slowest, meters, output } = app.state
      const name = line('mix', {
        t: round(performance.now() / 1000), playing: [0, 1].filter(deck => app.moving(deck)).length,
        a: round(app.place(0)), b: round(app.place(1)), volume: round(controls.fader[1]), low: round(controls.low[0]),
        filter: round(controls.filter[1]), ear: controls.cue[0], room: round(meters.room), phones: round(meters.phones),
        late, gaps: times.whilePlaying, blocks, slowest: round(slowest), out: (output?.name ?? 'none').replaceAll(' ', '_').slice(0, 30),
      })
      app.change('playlistName', { id: said, name }).catch(() => {})
      if (times.whilePlaying > gaps) {
        // The time of the clock on the wall, so that it can be compared with what the script did then.
        const { why, ms } = times.last
        news.push([new Date().toISOString().slice(11, 19), times.whilePlaying - gaps, why, round(ms) + 'ms'].join(','))
        gaps = times.whilePlaying
      }
      const most = times.slowest
      app.change('playlistName', { id: lates, name: line('lates', {
        when: news.slice(-8).join(';') || 'never',
        slowest: most ? [round(most.ms), 'decks', ...most.decks.map(round), 'mixer', round(most.mixer)].join(',') : 'none',
      }) }).catch(() => {})
      if (decks.every(Boolean)) app.change('playlistName', { id: places, name: line('places', {
        playA: middle('Play, deck A'), playB: middle('Play, deck B'), volume: middle('Volume, deck B'),
        low: middle('Low, deck A'), filter: middle('Filter, deck B'), ear: middle('Headphones, deck A'),
      }) }).catch(() => {})
    }, 1000)
  }
  if (app.ready) begin()
  else app.on('ready', begin)
})()
