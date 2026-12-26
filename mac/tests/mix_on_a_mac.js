'use strict'

// For mix_on_a_mac.sh, which puts it into the page of the real app: it puts the two longest songs onto the decks. Then it
// says once a second what the program says about them, and where the controls are that a mouse can take. A page can't
// write a file, so the names of playlists carry the words out. gaps.py reads the lines about late blocks: "gaps0", "gaps1"
// and so on say when they came and why, "recent" how much of its time the longest block took in each of the last 20 seconds,
// and "lates" how many there are. The library takes 200 letters for a name and refuses more, so a line that would get
// longer goes on in the next one, and each one says when it was written.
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
    const said = await make('mix begins'), places = await make('places begin'), lates = await make('lates begin'), recents = await make('recent begins')
    const news = [], recent = [], parts = [], FOUR = 4
    let gaps = 0
    app.on('state', () => {
      const { whilePlaying, last } = app.state.times
      if (whilePlaying <= gaps) return
      // The clock on the wall, so that it can be compared with what the script did then, and with the controls.
      news.push([(Date.now() / 1000 - last.ago).toFixed(3), last.why, whilePlaying - gaps, round(last.ms)].join(','))
      gaps = whilePlaying
    })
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
      recent.push(round(app.state.recent))
      const most = times.slowest, now = (Date.now() / 1000).toFixed(2)
      // One after the other, and "lates" last. So whoever reads a number there finds all of its gaps.
      for (let n = 0; n * FOUR < news.length; n++) {
        parts[n] ??= make('gaps' + n + ' begins')
        const name = line('gaps' + n, { when: news.slice(n * FOUR, (n + 1) * FOUR).join(';') })
        parts[n].then(id => app.change('playlistName', { id, name })).catch(() => {})
      }
      app.change('playlistName', { id: recents, name: line('recent', { now, recent: recent.slice(-20).join(',') }) }).catch(() => {})
      Promise.all(parts).then(() => app.change('playlistName', { id: lates, name: line('lates', {
        now, all: times.whilePlaying,
        slowest: most ? [round(most.ms), 'decks', ...most.decks.map(round), 'mixer', round(most.mixer)].join(',') : 'none',
      }) })).catch(() => {})
      if (decks.every(Boolean)) app.change('playlistName', { id: places, name: line('places', {
        playA: middle('Play, deck A'), playB: middle('Play, deck B'), volume: middle('Volume, deck B'),
        low: middle('Low, deck A'), filter: middle('Filter, deck B'), ear: middle('Headphones, deck A'),
      }) }).catch(() => {})
    }, window.reportEvery ?? 1000)
  }
  if (app.ready) begin()
  else app.on('ready', begin)
})()
