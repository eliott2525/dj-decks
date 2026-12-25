'use strict'

// The songs of the open playlist: a list, a wall of covers, and the search.
app.part('list', () => {
  const HEIGHT = 58
  const music = document.getElementById('music')
  music.innerHTML = `<div id="bar"><h1 class="cut"></h1><span id="count"></span>
    <input id="search" type="search" placeholder="Search title or artist" aria-label="Search title or artist"></div>
    <div id="list" tabindex="0" role="listbox" aria-label="Songs"><div></div></div>`
  const list = document.getElementById('list'), sheet = list.firstElementChild, search = document.getElementById('search')
  let ids = [], chosen = 0

  async function find() {
    const open = app.playlist(), words = search.value.trim()
    const asked = words
    if (!words) ids = open ? open.ids : [...app.songs.keys()]
    else {
      const found = await app.call('search', { words, playlist: open?.key }).catch(error => app.say(error.message))
      if (!found || asked !== search.value.trim()) return
      ids = found.ids
    }
    music.querySelector('h1').textContent = open?.name ?? 'All music'
    document.getElementById('count').textContent = ids.length.toLocaleString() + (ids.length === 1 ? ' song' : ' songs')
    sheet.style.height = ids.length * HEIGHT + 'px'
    draw()
  }

  // Only the rows on the screen exist.
  function draw() {
    const first = Math.max(0, Math.floor(list.scrollTop / HEIGHT) - 3)
    const shown = ids.slice(first, first + Math.ceil(list.clientHeight / HEIGHT) + 6)
    app.covers.want('list', shown)
    sheet.replaceChildren(...shown.map((id, n) => {
      const song = app.songs.get(id), at = first + n
      const row = app.element(`<div class="row" role="option"><img class="cover" alt=""><div class="who"><b class="cut"></b><span class="cut"></span></div>
        <span></span><span></span><span></span></div>`)
      row.style.top = at * HEIGHT + 'px'
      row.setAttribute('aria-selected', at === chosen)
      if (!song) return row
      const [cover, who, bpm, key, long] = row.children
      const picture = app.covers.get(id)?.data
      if (picture) cover.src = picture
      who.firstElementChild.textContent = song.title
      who.lastElementChild.textContent = song.artist
      bpm.textContent = song.grid ? Math.round(song.grid.bpm) : ''
      key.textContent = song.key ?? ''
      long.textContent = app.clock(song.seconds)
      row.onpointerdown = event => {
        chosen = at
        for (const other of sheet.children) other.setAttribute('aria-selected', other === row)
        app.carry(event, { ids: [id], items: null, from: app.open, label: song.title })
      }
      row.ondblclick = () => app.load(app.view === 'one' || !app.decks[0]?.busy ? 0 : 1, id)
      return row
    }))
  }

  list.onscroll = draw
  search.oninput = find
  new ResizeObserver(draw).observe(list)
  for (const what of ['songs', 'playlists']) app.on(what, find)
  app.on('open', () => { search.value = ''; chosen = list.scrollTop = 0; find() })
  app.on('song', draw)
  app.on('cover', draw)
})
