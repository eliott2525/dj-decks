'use strict'

// The sidebar with the playlists, and the choice of the screen: one deck, two decks, or the library.
app.part('window', () => {
  const lists = document.getElementById('lists'), screens = document.getElementById('screens')

  for (const [view, name] of [['one', 'One deck'], ['two', 'Two decks'], ['music', 'Library']]) {
    app.element(`<button data-view="${view}">${name}</button>`, screens).onclick = () => app.show(view)
  }
  app.on('view', () => {
    for (const button of screens.children) button.setAttribute('aria-pressed', button.dataset.view === app.view)
  })

  function draw() {
    const rows = [{ key: 'all', name: 'All music', ids: { length: app.songs.size } }, ...app.playlists]
    lists.replaceChildren(...rows.map(({ key, name, ids }) => {
      const button = app.element('<button><span class="cut"></span><em></em></button>')
      button.dataset.key = key
      button.firstChild.textContent = name
      button.lastChild.textContent = ids.length.toLocaleString()
      button.setAttribute('aria-pressed', key === app.open)
      button.onclick = () => app.browse(key)
      return button
    }))
  }
  for (const what of ['songs', 'playlists', 'open']) app.on(what, draw)

  const over = event => event && Array.from(lists.children).find(button => {
    const box = button.getBoundingClientRect()
    return event.clientY >= box.top && event.clientY < box.bottom && app.playlist(button.dataset.key)?.kind === 'own'
  })
  const mark = target => { for (const button of lists.children) button.classList.toggle('over', button === target) }
  app.receive(lists, {
    over(load, event) { const target = over(event); mark(target); return !!target },
    leave: () => mark(null),
    drop: (load, event) => app.change('playlistAdd', { id: over(event).dataset.key, ids: load.ids }).catch(() => {}),
  })
})
