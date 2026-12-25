'use strict'

// Music out: playlists onto a stick, for the player. What is on a stick and what fits is worked out by the program. The
// page only gives numbers back, and never a path. The owner can go on playing and sorting while a copy runs.
app.part('export', () => {
  const out = document.getElementById('out')
  const icon = path => `<svg viewBox="0 0 24 24" aria-hidden="true">${path}</svg>`
  const STICK = icon('<path d="M8 3h8v5H8zM6 8h12v11a2 2 0 0 1-2 2H8a2 2 0 0 1-2-2z"/>')
  const EJECT = icon('<path d="M12 5l7 8H5zM5 18h14"/>')
  const CLOSE = icon('<path d="M7 7l10 10M17 7L7 17"/>')
  const count = n => n.toLocaleString('en')
  const songs = n => count(n) + (n === 1 ? ' song' : ' songs')
  const lists = n => count(n) + (n === 1 ? ' playlist' : ' playlists')
  const text = (element, words) => { if (element.textContent !== words) element.textContent = words }

  // As the Finder counts.
  function size(bytes) {
    const units = ['KB', 'MB', 'GB', 'TB']
    let n = bytes / 1000, i = 0
    while (n >= 999.5 && i < 3) { n /= 1000; i++ }
    return (n < 10 && i > 1 ? n.toFixed(1) : Math.ceil(n)) + ' ' + units[i]
  }

  /* ---------- the sidebar: the sticks that are in, and the copy that runs ---------- */

  const rows = app.element('<div id="sticks"></div>', out)
  const open = app.element(`<button id="copy" tabindex="0" aria-haspopup="dialog" aria-expanded="false">${STICK}<span class="cut">Copy to a stick</span></button>`, out)
  const box = app.element(`<section id="copying" aria-label="Copy" hidden>
    <p class="what" role="status"></p><p class="how"></p>
    <div class="bar" role="progressbar" aria-label="Copied" aria-valuemin="0" aria-valuemax="100"><i></i></div>
    <div class="do"></div></section>`, out)
  const [what, how, bar, buttons] = box.children

  let sticks = []
  // {name, to, id, cancelled, waits, stage, began, part} while a copy runs.
  let copy = null
  // The number of the stick that is taken off now.
  let ejecting = null
  const stick = id => sticks.find(one => one.id === id)

  function drawSticks() {
    const had = document.activeElement?.closest('#sticks [data-id]')?.dataset.id
    rows.replaceChildren(...sticks.filter(one => !one.why).map(({ id, name, free }) => {
      const row = app.element(`<div class="stick"><button tabindex="0" class="to">${STICK}<span><b class="cut"></b><small class="cut"></small></span></button>
        <button tabindex="0" class="eject">${EJECT}</button></div>`)
      const [to, eject] = row.children
      row.dataset.id = id
      row.querySelector('b').textContent = name
      row.querySelector('small').textContent = ejecting === id ? 'Ejecting…' : size(free) + ' free'
      to.setAttribute('aria-label', `Copy to ${name}, ${size(free)} free`)
      to.onclick = () => panel.open(id)
      eject.title = 'Eject'
      eject.setAttribute('aria-label', 'Eject ' + name)
      eject.disabled = !!ejecting || !!copy && !copy.waits
      eject.onclick = () => takeOff(id)
      return row
    }))
    if (had) rows.querySelector(`[data-id="${CSS.escape(had)}"] .to`)?.focus()
  }

  // One of these at a time: a copy that runs, how it ended, or what went wrong.
  function say(title, more, ...actions) {
    box.hidden = false
    text(what, title)
    text(how, more)
    bar.hidden = true
    buttons.replaceChildren(...actions.map(([name, act]) => {
      const button = app.element('<button tabindex="0"></button>')
      button.textContent = name
      button.onclick = act
      return button
    }))
  }
  function close() {
    const had = box.contains(document.activeElement)
    box.hidden = true
    // Hidden words must not be read again with the next ones.
    text(what, '')
    if (had) open.focus()
  }

  async function takeOff(id) {
    const { name } = stick(id)
    ejecting = id
    drawSticks()
    try {
      await app.call('stickEject', { id })
      ejecting = null
      takeSticks(sticks.filter(one => one.id !== id))
      say(`You can pull “${name}” out now`, '', ['OK', close])
    } catch (error) {
      ejecting = null
      drawSticks()
      say(`“${name}” is still in use`, error.message, ['Try again', () => stick(id) ? takeOff(id) : close()], ['Close', close])
    }
  }

  function takeSticks(list) {
    // A finished one that is gone has nothing left to say.
    const ready = box.dataset.ready
    if (!box.hidden && ready && !copy && stick(ready) && !list.some(one => one.id === ready)) close()
    sticks = list
    drawSticks()
    panel.sticks()
  }

  /* ---------- a copy ---------- */

  const STAGES = { 'Getting ready': 'Getting ready', Copying: 'Copying', Removing: 'Taking old songs off', Finishing: 'Finishing',
    Checking: 'Checking', Comparing: 'Reading it again', Cancelling: 'Putting it back as it was' }
  // Reading is faster than writing.
  const WRITING = .8

  function time(seconds) {
    if (seconds < 60) return 'less than a minute left'
    if (seconds < 3570) return `${Math.round(seconds / 60)} min left`
    return `${Math.floor(seconds / 3600 + 1 / 120)} h ${Math.round(seconds % 3600 / 60) % 60} min left`
  }

  function takeCopying({ stage, done, total, bytes, of }) {
    if (!copy) return
    const now = app.now()
    if (copy.stage !== stage) {
      copy.stage = stage
      const checks = stage === 'Checking' || stage === 'Comparing'
      // From here on, the new songs are what a player finds. So there is nothing left to cancel.
      const button = buttons.firstElementChild
      if (checks && !copy.cancelled) { text(button, 'Skip this check'); button.disabled = false }
      if (stage === 'Copying') copy.began = now
    }
    if (copy.cancelled && stage !== 'Cancelling') return
    const part = of ? bytes / of : total ? done / total : 0
    const whole = stage === 'Copying' ? part * WRITING : stage === 'Comparing' ? WRITING + part * (1 - WRITING) : null
    const words = [STAGES[stage] ?? stage]
    if (stage === 'Copying') {
      words[0] = `${count(done + 1)} of ${count(total)}`
      // The first songs say little about the others.
      if (of && now - copy.began > 4000 && whole > .01) words.push(time((now - copy.began) / 1000 * (1 - whole) / whole))
    }
    text(how, words.join(' · '))
    bar.hidden = whole === null
    if (whole !== null) {
      bar.firstElementChild.style.transform = `scaleX(${whole})`
      bar.setAttribute('aria-valuenow', Math.round(whole * 100))
    }
  }

  function cancel() {
    copy.cancelled = true
    if (copy.waits) return copy.waits()
    const button = buttons.firstElementChild
    button.disabled = true
    text(how, 'Stopping…')
    app.call('cancel', { export: true }).catch(error => app.say(error.message))
  }

  // Music that is prepared now goes first, and the copy begins when that is done.
  async function begin(wanted) {
    for (;;) {
      try { return await app.call('exportStart', wanted) } catch (error) {
        if (!error.message.startsWith('Decks is still preparing')) throw error
      }
      text(how, 'It begins when your new music is prepared')
      await new Promise(next => {
        copy.waits = next
        setTimeout(next, 1500)
      })
      if (copy.cancelled) return { stopped: true, never: true }
      copy.waits = null
    }
  }

  async function start({ name, id, folder, update }, wanted, inParts) {
    copy = { name, id, cancelled: false }
    delete box.dataset.ready
    drawSticks()
    say(`Copying to “${name}”`, 'Getting ready', ['Cancel', cancel])
    const again = ['Look again', () => { close(); panel.open(id) }]
    let done = null
    try {
      // A correction or a playlist that is still being saved comes along too.
      await app.change('', () => null)
      done = await begin({ ...wanted, inParts, quiet: true })
    } catch (error) {
      say(id ? `“${name}” isn’t ready` : 'Nothing was copied', error.message, again, ['Close', close])
    }
    copy = null
    drawSticks()
    if (done) ended(done, { name, id, folder, update, inParts, again })
    // What a player corrected is in the library by now, also after a cancel or an error.
    if (done?.corrections) app.refresh().catch(error => app.say(error.message))
  }

  function ended(done, { name, id, folder, update, inParts, again }) {
    if (done.stopped) {
      if (inParts && done.there !== undefined && !done.never) {
        return say(`“${name}” has only a part`, `${count(done.there)} of ${songs(done.of)} are on it. Copy again, and it goes on.`, again, ['Close', close])
      }
      close()
      return app.say(!id && !update ? 'Cancelled. Nothing was created.' : `Cancelled. “${name}” is as it was before.`)
    }
    const words = [`${songs(done.tracks)}, ${count(done.new ?? done.tracks)} new.`]
    if (done.unchecked) words.push('Not all of it was read again.')
    if (done.failed?.length) words.push(`${songs(done.failed.length)} couldn’t be copied: ${done.failed.slice(0, 3).join(' ')}`)
    if (done.missing) words.push(`${size(done.missing)} more must be free for the rest.`)
    if (done.corrections) words.push(`${count(done.corrections)} ${done.corrections === 1 ? 'correction' : 'corrections'} from a player came back.`)
    if (done.lost) words.push(done.lost)
    if (!id) words.push('It is in ' + (update ? folder : done.folder.slice(0, done.folder.lastIndexOf('/'))) + '.')
    if (id && stick(id)) words.push('Eject it before you pull it out.')
    if (id) box.dataset.ready = id
    const title = done.failed?.length || done.missing ? `“${name}” has most of it` : `“${name}” is ready`
    say(title, words.join(' '), ...id && stick(id) ? [['Eject', () => stick(id) ? takeOff(id) : close()]] : [], ['Close', close])
  }

  /* ---------- the choice: where, what, and what would happen ---------- */

  const panel = (() => {
    const root = app.element(`<div id="send" role="dialog" aria-label="Copy to a stick" tabindex="-1" hidden>
      <header><h2>Copy to a stick</h2><button tabindex="0" class="x" aria-label="Close">${CLOSE}</button></header>
      <div class="body">
        <div class="where" role="radiogroup" aria-label="Where to"></div>
        <button tabindex="0" class="folder">Choose a folder on this Mac…</button>
        <h3 id="sendwhat">What</h3>
        <div class="lists" role="group" aria-labelledby="sendwhat"></div>
        <div class="plan" aria-live="polite"></div>
      </div>
      <footer><p class="fit"></p><button tabindex="0" class="go" disabled>Copy</button></footer>
    </div>`, document.body)
    const [where, choose, boxes, plan, fit, go] =
      ['.where', '.folder', '.lists', '.plan', '.fit', '.go'].map(name => root.querySelector(name))

    // `to` is what is chosen: {id} of a stick, or {folder: answer}. `place` is what the program said about it.
    let to = null, place = null, tracks = null, changes = null, folder = null
    let all = false, keys = new Set(), touched = false, inParts = false
    // Each look has a number, and an older one never shows its answer.
    let turn = 0, line = Promise.resolve(), soon = 0

    const isOpen = () => !root.hidden

    function openWith(id) {
      if (copy) return
      all = app.open === 'all'
      keys = new Set(all ? [] : [app.open])
      touched = false
      folder = place = null
      const usable = sticks.filter(one => !one.why)
      to = id && stick(id) ? { id } : usable.length === 1 ? { id: usable[0].id } : null
      root.hidden = false
      open.setAttribute('aria-expanded', true)
      drawWhere()
      drawLists()
      root.querySelector('.body').scrollTop = 0
      ;(root.querySelector('.where :checked') ?? root).focus()
      look(true)
      // Finder can have filled one since it came.
      app.call('sticks').then(takeSticks, () => {})
    }

    function shut() {
      if (!isOpen()) return
      const had = root.contains(document.activeElement)
      turn++
      clearTimeout(soon)
      root.hidden = true
      open.setAttribute('aria-expanded', false)
      if (had) open.focus()
    }

    /* where */

    function option(name, words, chosen, usable, act) {
      const label = app.element('<label><input type="radio" name="sendto" tabindex="0"><span><b class="cut"></b><small></small></span></label>')
      const input = label.firstElementChild
      label.querySelector('b').textContent = name
      label.querySelector('small').textContent = words
      input.checked = chosen
      input.disabled = !usable
      input.onchange = act
      return label
    }

    function drawWhere() {
      const had = where.contains(document.activeElement)
      const all = sticks.map(({ id, name, format, size: whole, free, why }) => {
        const holds = { FAT32: 'FAT32, files up to 4 GB', exFAT: 'exFAT, holds large files' }[format] ?? format
        return option(name, why ?? `${size(free)} of ${size(whole)} free · ${holds}`, to?.id === id, !why, () => pick({ id }))
      })
      if (folder) {
        const words = folder.update ? `Updates it. It is in ${folder.folder}` : `A new folder in ${folder.folder}`
        all.push(option(folder.name, words, to?.folder === folder, true, () => pick({ folder })))
      }
      if (!sticks.length) all.unshift(app.element('<p class="none">Put a stick in. It appears here by itself.</p>'))
      where.replaceChildren(...all)
      if (had) (where.querySelector(':checked') ?? root).focus()
    }

    function pick(next) {
      to = next
      place = null
      look(true)
    }

    choose.onclick = async () => {
      choose.disabled = true
      try {
        const picked = await app.call('exportTo', { sticks: true })
        // Null when the panel was dismissed. What was chosen before still counts.
        if (picked?.stick) {
          if (!stick(picked.stick)) sticks = await app.call('sticks')
          drawSticks()
          to = { id: picked.stick }
        } else if (picked) to = { folder: folder = picked }
        if (picked) {
          place = null
          drawWhere()
          look(true)
        }
      } catch (error) {
        to = place = null
        drawWhere()
        turn++
        show(error.message)
      }
      choose.disabled = false
    }

    /* what */

    // All music and the playlists take the place of each other.
    function drawLists() {
      const had = boxes.contains(document.activeElement) ? document.activeElement.value : null
      const at = boxes.scrollTop
      keys = new Set([...keys].filter(key => app.playlist(key)))
      boxes.replaceChildren(...[{ key: 'all', name: 'All music', ids: { length: app.songs.size } }, ...app.playlists].map(({ key, name, ids }) => {
        const label = app.element('<label><input type="checkbox" tabindex="0"><span class="cut"></span><em></em></label>')
        const input = label.firstElementChild
        input.value = key
        input.checked = key === 'all' ? all : keys.has(key)
        label.children[1].textContent = name
        label.lastElementChild.textContent = count(ids.length)
        input.onchange = () => {
          touched = true
          if (key === 'all') { all = input.checked; keys.clear() } else { all = false; keys[input.checked ? 'add' : 'delete'](key) }
          for (const one of boxes.querySelectorAll('input')) one.checked = one.value === 'all' ? all : keys.has(one.value)
          look()
        }
        return label
      }))
      boxes.scrollTop = at
      if (had !== null) (boxes.querySelector(`input[value="${CSS.escape(had)}"]`) ?? root).focus()
    }

    // What this stick got the last time. Another choice of the owner comes first.
    function remember() {
      if (touched || !to?.id) return
      const { chosen, update } = place
      const names = new Set(update?.playlists)
      const before = chosen ? chosen.keys : app.playlists.filter(one => names.has(one.name)).map(one => one.key)
      if (!(chosen?.all || update?.all) && !before.some(key => app.playlist(key))) return
      all = !!(chosen ? chosen.all : update.all)
      keys = new Set(all ? [] : before)
      drawLists()
    }

    /* what would happen */

    function show(problem) {
      plan.replaceChildren()
      text(fit, '')
      go.disabled = true
      text(go, 'Copy')
      if (problem) app.element('<p class="problem"></p>', plan).textContent = problem
    }

    // One look after the other, because the program keeps only the last of each answer. Those between are left out.
    function look(again) {
      const n = ++turn
      clearTimeout(soon)
      inParts = false
      tracks = changes = null
      go.disabled = true
      if (again || !plan.childElementCount) show()
      if (to) text(fit, 'Looking…')
      line = line.then(async () => {
        if (n !== turn) return
        try { await work(n) } catch (error) { if (n === turn) show(error.message) }
      })
    }

    async function work(n) {
      if (!to) return show()
      if (!place) {
        const found = to.folder ?? await app.call('exportStick', { id: to.id })
        if (n !== turn) {
          // It has these corrections now, whatever the owner chose meanwhile.
          if (found.corrections) app.refresh().catch(() => {})
          return
        }
        place = found
        remember()
        if (found.corrections) {
          app.say(`${count(found.corrections)} ${found.corrections === 1 ? 'correction' : 'corrections'} from a player came back.`)
          await app.refresh()
          // That has begun another look.
          if (n !== turn) return
        }
      }
      if (!all && !keys.size) return show('Choose all music, or one playlist or more.')
      const names = all ? null : app.playlists.filter(one => keys.has(one.key)).map(one => one.name)
      const found = await app.call('exportTracks', { playlists: names })
      if (n !== turn) return
      if (!found.tracks) {
        show('There are no songs to copy in it.')
        return leftOut(found)
      }
      const next = await app.call('exportChanges', { tracks: found.number, place: place.number })
      if (n !== turn) return
      tracks = found
      changes = next
      drawPlan()
    }

    function line2(words, kind = '') {
      const p = app.element(`<p class="${kind}"></p>`, plan)
      p.textContent = words
      return p
    }

    // The names are only made when somebody opens them. There can be thousands.
    function names(title, all, kind = '') {
      if (!all.length) return
      const details = app.element(`<details class="${kind}"><summary tabindex="0"></summary></details>`, plan)
      details.firstElementChild.textContent = title
      details.ontoggle = () => {
        if (details.childElementCount > 1) return
        const list = app.element('<ul></ul>', details)
        for (const name of all.slice(0, 200)) app.element('<li></li>', list).textContent = name
        if (all.length > 200) app.element('<li></li>', list).textContent = `and ${count(all.length - 200)} more`
      }
    }

    function leftOut({ missing, tooLong, withoutBeats }) {
      names(`${songs(missing.length)} can’t come: the file is missing or has changed`, missing)
      names(`${songs(tooLong.length)} can’t come: longer than 4 GB, which is too much for a stick`, tooLong)
      if (withoutBeats) line2(`${songs(withoutBeats)} ${withoutBeats === 1 ? 'has' : 'have'} no beats yet, and ${withoutBeats === 1 ? 'comes' : 'come'} without them.`, 'soft')
    }

    function drawPlan() {
      const { copy: more, bytes, waiting, stay, going, listsGoing, lost, same, free, short, shortAfter } = changes
      const repair = !!place.repair, home = !to.id
      plan.replaceChildren()
      if (place.damaged) line2('The list on this stick can’t be read, so a player finds nothing on it. This writes a new one.', 'problem')
      if (place.update?.older) line2('The newest list on it is damaged, so this compares with the one before.', 'problem')
      if (place.other) line2('Another Mac wrote this stick. It gets your music in the place of what it has.', 'problem')
      if (lost) line2(lost, 'problem')
      if (repair) line2('Some songs on it were damaged the last time. This reads all of it, and repairs them.', 'problem')
      if (more) line2(`${songs(more)} to copy, ${size(bytes)}`)
      if (waiting) line2(`${songs(waiting)} ${waiting === 1 ? 'is' : 'are'} there already from the last try`)
      if (stay) line2(`${songs(stay)} ${stay === 1 ? 'stays' : 'stay'}`)
      names([going.length && songs(going.length), listsGoing.length && lists(listsGoing.length)].filter(Boolean).join(' and ') +
        ` ${going.length + listsGoing.length === 1 ? 'goes' : 'go'} from ${home ? 'the folder' : 'the stick'}`, [...listsGoing.map(name => `Playlist “${name}”`), ...going], 'goes')
      if (!more && !waiting && !going.length && !listsGoing.length && !same) line2('Only playlists, beats or names have changed')
      if (same && !repair) line2('Everything is on it already')
      leftOut(tracks)

      if (short) {
        text(fit, home ? `This Mac is too full. ${size(short)} more must be free.` : shortAfter ? `Too full. ${size(short)} more must be free. Choose fewer playlists, or take files off it in Finder.`
          : 'The old and the new songs don’t fit at once.')
        if (!home && !shortAfter) {
          const label = app.element('<label class="parts"><input type="checkbox" tabindex="0"><span>Take the old songs off first. If the copy stops in the middle, the stick has only a part until you copy again.</span></label>', plan)
          label.firstElementChild.onchange = event => { inParts = event.target.checked; ready() }
        }
      } else text(fit, more || waiting ? `It fits. ${size(Math.max(0, free - bytes))} ${home ? 'on this Mac ' : ''}stay free.` : '')
      text(go, repair ? 'Repair' : more + waiting ? `Copy ${songs(more + waiting)}` : 'Update')
      ready()
    }

    function ready() {
      go.disabled = !!copy || !changes || changes.same && !place.repair || changes.short > 0 && !inParts
    }

    go.onclick = () => {
      const { name, folder, update } = place
      const wanted = { tracks: tracks.number, place: place.number, changes: changes.number, chosen: { all, keys: [...keys] } }
      const parts = inParts
      shut()
      start({ name, id: to.id, folder, update }, wanted, parts)
    }

    root.querySelector('.x').onclick = shut
    root.addEventListener('keydown', event => {
      if (event.key === 'Escape') { event.preventDefault(); shut() }
      // Space ticks a box here, and starts no deck.
      if (!event.metaKey && !event.ctrlKey) event.stopPropagation()
    })

    // Songs can come and go while it is open.
    function later() {
      if (!isOpen()) return
      drawLists()
      clearTimeout(soon)
      soon = setTimeout(() => look(), 400)
    }
    app.on('playlists', later)

    return {
      open: openWith,
      shut,
      toggle: () => isOpen() ? shut() : openWith(),
      sticks() {
        if (!isOpen()) return
        const gone = to?.id && !stick(to.id)
        const usable = sticks.filter(one => !one.why)
        // The first one that comes is the one that the owner waits for.
        if (gone || !to && usable.length === 1) pick(usable.length === 1 ? { id: usable[0].id } : null)
        drawWhere()
      },
    }
  })()

  open.onclick = () => copy ? app.say('A copy runs already.') : panel.toggle()
  out.addEventListener('keydown', event => { if (event.key === ' ' || event.key === 'Enter') event.stopPropagation() })
  app.on('closing', panel.shut)
  decks.on({ sticks: takeSticks, copying: takeCopying })
  app.on('ready', () => app.call('sticks').then(takeSticks, () => {}))
})
