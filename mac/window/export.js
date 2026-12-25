'use strict'

// Music out: playlists onto a stick, for the player. What is on a stick and what fits is worked out by the program. The
// page only gives numbers back, and never a path. The owner can go on playing and sorting while a copy runs.
app.part('export', () => {
  const out = document.getElementById('out')
  const icon = (path, more = '') => `<svg class="icon ${more}" viewBox="0 0 22 22" aria-hidden="true"><path d="${path}"/></svg>`
  const STICK = icon('M7 9.5h8v8a1.5 1.5 0 0 1-1.500 1.500h-5a1.500 1.500 0 0 1-1.500-1.500zM8.500 9.500v-6h5v6M10.300 6h.1M11.800 6h.1')
  const EJECT = icon('M11 5l6 7H5zM5 16.500h12')
  const TICK = icon('M4 12l5 5 9-11', 'small')
  const count = n => n.toLocaleString('en')
  const of = (n, one, more = one + 's') => n === 1 ? one : more
  const songs = n => `${count(n)} ${of(n, 'song')}`
  const text = (element, words) => { if (element.textContent !== words) element.textContent = words }

  // As the Finder counts.
  function size(bytes) {
    const units = ['KB', 'MB', 'GB', 'TB']
    let n = bytes / 1000, i = 0
    while (n >= 999.5 && i < 3) { n /= 1000; i++ }
    return (n < 10 && i > 1 ? n.toFixed(1) : Math.ceil(n)) + ' ' + units[i]
  }

  let sticks = []
  // While a copy runs: {name, id, wish, cancelled, waits, stage, began, done, total}.
  let copy = null
  // How the last one ended, until somebody has read it: {title, small, do, draw, id}, and `side` where `title` is too long
  // for the sidebar, or `said` where `small` is too short for a sentence.
  let last = null
  // The number of the stick that is taken off now.
  let ejecting = null
  const stick = id => sticks.find(one => one.id === id)
  const usable = () => sticks.filter(one => !one.why)

  /* ---------- the sidebar: one place of one height ---------- */

  const open = app.element(`<button id="copy" tabindex="0" aria-haspopup="dialog">${STICK}<span class="two"><span class="cut">Copy to a stick</span><small><span class="cut"></span><span></span></small></span></button>`, out)
  const eject = app.element(`<button class="eject" tabindex="0" title="Eject" hidden>${EJECT}</button>`, out)
  const box = app.element(`<div id="copying" class="job" role="group" aria-label="Copy" hidden>
    <button class="words" tabindex="0" aria-haspopup="dialog"><span class="cut"></span><small class="cut"></small></button><button class="quiet do" tabindex="0"></button>${bar()}</div>`, out)
  const [words, act, line] = box.children

  function bar() {
    return '<div class="line" role="progressbar" aria-label="Copied" aria-valuemin="0" aria-valuemax="100"></div>'
  }

  function drawSide() {
    const had = out.contains(document.activeElement)
    const one = usable().length === 1 ? usable()[0] : null
    const busy = !!copy || !!last
    box.hidden = !busy
    open.hidden = busy
    eject.hidden = busy || !one
    open.classList.toggle('in', !!one)
    // A copy of nothing is no copy, but an empty stick can still go.
    open.disabled = app.ready && !app.songs.size
    open.title = open.disabled ? 'Add music first' : ''
    const [what, room] = open.querySelector('small').children
    text(room, one && !ejecting ? ` · ${size(one.free)} free` : '')
    text(what, ejecting ? 'Ejecting…' : one ? one.name
      : usable().length ? `${usable().length} sticks are in` : sticks.length ? `${sticks[0].name} can’t be used` : '')
    if (one) eject.setAttribute('aria-label', 'Eject ' + one.name)
    eject.disabled = !!ejecting
    eject.onclick = () => takeOff(one.id)
    if (last && !copy) {
      text(words.firstChild, last.side ?? last.title)
      text(words.lastChild, last.small)
      text(act, last.do)
      act.disabled = false
      act.removeAttribute('aria-label')
      act.onclick = () => last.id && stick(last.id) && last.do === 'Eject' ? takeOff(last.id) : sheet.show()
      line.hidden = true
    }
    if (had && !out.contains(document.activeElement)) (busy ? words : open).focus()
  }

  open.onclick = () => sheet.choose()
  words.onclick = () => sheet.show()
  out.addEventListener('keydown', event => { if (event.key === ' ' || event.key === 'Enter') event.stopPropagation() })

  async function takeOff(id) {
    if (ejecting) return
    const { name } = stick(id)
    ejecting = id
    sheet.ejecting(true)
    drawSide()
    let trouble = null
    try { await app.call('stickEject', { id }) } catch (error) { trouble = error.message }
    ejecting = null
    if (trouble === null) {
      last = null
      takeSticks(sticks.filter(one => one.id !== id))
      const said = `You can pull ${name} out now.`
      if (!sheet.said(`You can pull ${name} out now`)) app.say(said)
      return
    }
    end({ title: `${name} is still in`, side: 'Still in', small: 'It is in use', do: 'Show', draw: () => sheet.end(`${name} is still in`, '', [alarm(sentence(trouble))],
      ['Close', sheet.close], ['Try again', () => stick(id) ? takeOff(id) : sheet.close()]) }, true)
  }

  function takeSticks(list) {
    sticks = list
    // A finished one that is gone has nothing left to say.
    if (last?.do === 'Eject' && !stick(last.id)) {
      last = null
      sheet.gone()
    }
    drawSide()
    sheet.sticks()
  }

  // It ended. The dialog says so when it is open, or when the owner just pressed something. Otherwise a hand is perhaps
  // in the middle of a mix, and the sidebar says it.
  function end(how, now) {
    last = how
    drawSide()
    if (now || sheet.isOpen()) sheet.show()
    else app.say(`${how.title}. ${how.said ?? how.small}.`)
  }

  /* ---------- a copy ---------- */

  const STAGES = { 'Getting ready': 'Getting ready', Removing: 'Taking old songs off', Finishing: 'Finishing', Checking: 'Checking',
    Comparing: 'Reading it again', Cancelling: 'Putting it back as it was' }
  // Reading is faster than writing.
  const WRITING = .8

  function time(seconds) {
    if (seconds < 60) return 'less than a minute left'
    if (seconds < 3570) return `${Math.round(seconds / 60)} min left`
    return `${Math.floor(seconds / 3600 + 1 / 120)} h ${Math.round(seconds % 3600 / 60) % 60} min left`
  }

  // How far it is, in the sidebar and in the dialog. `whole` is null when nobody can say.
  function say(far, more, whole = null, left = '') {
    text(words.firstChild, 'Copying')
    text(words.lastChild, far)
    for (const one of [line, sheet.line]) {
      one.hidden = whole === null
      if (whole === null) continue
      one.style.setProperty('--is', whole)
      one.setAttribute('aria-valuenow', Math.round(whole * 100))
    }
    sheet.far(far + left, more)
  }

  function takeCopying({ stage, done, total, name, bytes, of }) {
    if (!copy || copy.cancelled && stage !== 'Cancelling') return
    const now = app.now()
    if (copy.stage !== stage) {
      copy.stage = stage
      if (stage === 'Copying') copy.began = now
      // From here on, the new songs are what a player finds. So there is nothing left to stop.
      if (stage === 'Checking' || stage === 'Comparing') stopper('Skip', 'Skip this check')
    }
    const part = of ? bytes / of : total ? done / total : 0
    if (stage !== 'Copying') return say(STAGES[stage] ?? stage, name ?? '', stage === 'Comparing' ? WRITING + part * (1 - WRITING) : null)
    Object.assign(copy, { done, total })
    const whole = part * WRITING
    // The first songs say little about the others.
    const left = of && now - copy.began > 4000 && whole > .01 ? ' · ' + time((now - copy.began) / 1000 * (1 - whole) / whole) : ''
    say(`${count(done + 1)} of ${songs(total)}`, name, whole, left)
  }

  // The button of the sidebar and the one of the dialog do the same.
  function stopper(short, long, off = false) {
    text(act, short)
    act.setAttribute('aria-label', long)
    act.onclick = stop
    act.disabled = off
    sheet.stopper(long, off)
  }

  function stop() {
    if (!copy) return
    copy.cancelled = true
    if (copy.waits) return copy.waits()
    stopper(act.textContent, act.getAttribute('aria-label'), true)
    say('Stopping…', '')
    // Before the program has it, there is nothing to cancel there.
    if (copy.asked) app.call('cancel', { export: true }).catch(error => app.say(error.message))
  }

  // Music that is prepared now goes first, and the copy begins when that is done.
  async function begin(wanted) {
    while (!copy.cancelled) {
      copy.asked = true
      try { return await app.call('exportStart', wanted) } catch (error) {
        if (!error.message.startsWith('Decks is still preparing')) throw error
      }
      say('Waiting for your new music', 'It begins when that is prepared.')
      await new Promise(next => {
        copy.waits = next
        setTimeout(next, 1500)
      })
      copy.waits = null
    }
    return { stopped: true, never: true }
  }

  // `place` is what the program said about it, and `wish` what the owner wanted.
  async function start({ name, id, folder, update }, wanted, wish) {
    const mine = copy = { name, id, wish, cancelled: false }
    last = null
    stopper('Stop', 'Stop')
    say('Getting ready', '')
    drawSide()
    sheet.show()
    let done = null, trouble = null
    try {
      // A correction or a playlist that is still being saved comes along too.
      await app.change('', () => null)
      done = await begin({ ...wanted, inParts: wish.inParts, quiet: true })
    } catch (error) { trouble = error.message }
    copy = null
    if (done) ended(done, { name, id, folder, update, wish })
    else broken(trouble, mine)
    // What a player corrected is in the library by now, also after a stop or an error.
    if (done?.corrections) app.refresh().catch(error => app.say(error.message))
  }

  // The stick can come back with another number.
  const again = (name, id) => stick(id) ?? usable().find(one => one.name === name)

  function broken(why, { name, id, wish, stage, done, total }) {
    const out = id && why.includes('was pulled out')
    const [title, rest] = sentence(why)
    const copied = stage === 'Copying' && total ? `${count(done)} of ${songs(total)} ${of(total, 'was', 'were')} copied. ` : ''
    end({ title: 'The copy isn’t finished', side: 'Not finished', small: out ? 'Stick pulled out' : 'Something is wrong', said: title, do: 'Show', draw() {
      const back = id ? again(name, id) : null
      const next = [out ? 'Go on' : 'Look again', () => sheet.choose(back?.id, wish, out), id && !back && `Put ${name} in first`]
      sheet.end('The copy isn’t finished', '', [alarm([title, copied + rest])], ['Close', sheet.close], next)
    } })
  }

  function ended(done, { name, id, folder, update, wish }) {
    const next = [() => sheet.choose(again(name, id)?.id, wish, true)]
    if (done.stopped) {
      if (wish.inParts && done.there !== undefined && !done.never) {
        const title = `${name} has only a part`
        return end({ title, side: 'Copied a part', small: `${count(done.there)} of ${songs(done.of)}`, do: 'Show', draw: () => sheet.end(title, '',
          [alarm([`${count(done.there)} of ${songs(done.of)} are on it`, 'Copy again, and it goes on from there.'])], ['Close', sheet.close], ['Go on', ...next]) })
      }
      drawSide()
      sheet.close()
      return app.say(!id && !update ? 'Stopped. Nothing was created.' : `Stopped. ${name} is as it was before.`)
    }
    const failed = done.failed ?? []
    const title = `${name} is ready` + (failed.length ? `, without ${songs(failed.length)}` : done.missing ? ', without a part of it' : '')
    end({ title: `${name} is ready`, side: id ? 'Stick is ready' : 'Copy is ready', small: failed.length ? `Without ${songs(failed.length)}` : songs(done.tracks), do: id && !failed.length ? 'Eject' : 'Show', id, draw() {
      const where = id ? 'Eject it before you pull it out.' : `It is in ${update ? folder : done.folder.slice(0, done.folder.lastIndexOf('/'))}.`
      const sums = [[done.tracks, of(done.tracks, 'song') + (done.playlists ? ` in ${count(done.playlists)} ${of(done.playlists, 'playlist')}` : '')],
        [done.new, 'of them ' + of(done.new, 'is new', 'are new')], [done.went, 'went away'],
        [done.corrections, `${of(done.corrections, 'correction')} from a player came back to this Mac`]].filter(([n], i) => n || !i)
      if (done.unchecked) sums.push(['', 'Not all of it was read again'])
      const alarms = []
      if (failed.length) alarms.push(['These stayed out', ...failed.slice(0, 20), ...failed.length > 20 ? [`And ${count(failed.length - 20)} more.`] : []])
      if (done.missing) alarms.push(['The rest doesn’t fit', `${size(done.missing)} more must be free.`])
      if (done.lost) alarms.push(sentence(done.lost))
      const actions = [failed.length && ['Try these again', ...next], ['Done', sheet.close], id && ['Eject', () => stick(id) ? takeOff(id) : sheet.close()]]
      sheet.end(title, (failed.length ? 'Everything else is on it. ' : '') + where, [table(sums), alarms.length && alarm(...alarms)], ...actions.filter(Boolean))
    } })
  }

  /* ---------- pieces of the dialog ---------- */

  // The first sentence says what is wrong, and the others what to do.
  function sentence(words) {
    const at = words.indexOf('. ')
    return at < 0 ? [words.replace(/\.$/, ''), ''] : [words.slice(0, at), words.slice(at + 2)]
  }

  // Each one is [what is wrong, ...what to do].
  function alarm(...all) {
    const root = app.element('<div class="alarm"></div>')
    for (const [title, ...more] of all) {
      const one = app.element('<div><b></b></div>', root)
      one.firstChild.textContent = title
      for (const words of more) if (words) app.element('<p></p>', one).textContent = words
    }
    return root
  }

  // Each one is [number, words, names or a few words]. The names are only made when somebody opens them. There can be
  // thousands.
  function table(all) {
    const root = app.element('<div class="sums"></div>')
    for (const [n, words, more] of all) {
      const row = app.element('<div><b></b><span></span></div>', root)
      row.firstChild.textContent = typeof n === 'number' ? count(n) : n
      row.lastChild.textContent = words
      if (!more?.length) continue
      const small = app.element('<small class="cut"></small>', row)
      small.textContent = typeof more === 'string' ? more : more.slice(0, 5).join(', ')
      if (typeof more === 'string' || more.length < 2) continue
      const all = app.element('<button class="quiet" tabindex="0" aria-expanded="false">Show all</button>')
      small.before(all)
      all.setAttribute('aria-label', `Show all: ${count(n)} ${words}`)
      let list = null
      all.onclick = () => {
        if (!list) {
          list = app.element('<ul></ul>', row)
          for (const name of more.slice(0, 200)) app.element('<li></li>', list).textContent = name
          if (more.length > 200) app.element('<li></li>', list).textContent = `and ${count(more.length - 200)} more`
          list.hidden = true
        }
        list.hidden = !list.hidden
        small.hidden = !list.hidden
        all.setAttribute('aria-expanded', !list.hidden)
        text(all, list.hidden ? 'Show all' : 'Show less')
      }
    }
    return root
  }

  /* ---------- the dialog: the choice, the copy that runs, and how it ended ---------- */

  const sheet = (() => {
    const root = app.element(`<dialog id="send" class="dialog" aria-labelledby="sendtitle">
      <header><h1 id="sendtitle"></h1><p></p></header>
      <div class="choice-of"><div class="halves">
        <div><h2 id="sendwhat">What</h2><div class="ticks" role="group" aria-labelledby="sendwhat"></div></div>
        <div><h2 id="sendwhere">Where</h2><div class="where" role="radiogroup" aria-labelledby="sendwhere"></div><button class="folder" tabindex="0">Another folder…</button></div>
      </div><div class="plan" role="status"></div></div>
      <div class="runs"><div class="job"><span class="cut"></span><small class="cut"></small>${bar()}</div></div>
      <div class="end"></div>
      <footer><p></p></footer></dialog>`, document.body)
    const [head, choice, runs, over, foot] = root.children
    const [boxes, where, folderButton, plan] = ['.ticks', '.where', '.folder', '.plan'].map(name => root.querySelector(name))
    const [title, about] = head.children, note = foot.firstChild, far = runs.querySelector('span'), more = runs.querySelector('small')

    // Which of the three it shows.
    let shows = null, stopButton = null

    // `to` is what is chosen: {id, name} of a stick, or {folder: answer}. `place` is what the program said about it.
    let to = null, place = null, tracks = null, changes = null, folder = null
    let all = false, keys = new Set(), touched = false
    // The owner opened this without a stick, so the first one that comes is meant. `lost` is the name of the chosen one when
    // it was pulled out. Then only the owner can choose another one, because a copy takes the old songs off a stick.
    let waits = false, lost = null
    // The copy that was broken off, when it goes on by itself: {going}, the names that the owner has agreed to.
    let goesOn = null
    // Each look has a number, and an older one never shows its answer.
    let turn = 0, queue = Promise.resolve(), soon = 0

    const isOpen = () => root.open
    const theStick = id => ({ id, name: stick(id).name })

    // The last action is the next thing to do. Each is [name, what it does, why it can't be done now].
    function draw(what, name, words, ...actions) {
      const had = !isOpen() || root.contains(document.activeElement) || document.activeElement === document.body
      shows = what
      choice.hidden = what !== 'choice'
      runs.hidden = what !== 'runs'
      over.hidden = what !== 'end' || !over.childElementCount
      text(title, name)
      text(about, words)
      about.hidden = !words
      text(note, '')
      const buttons = actions.map(([name, act, not]) => {
        const button = app.element('<button tabindex="0"></button>')
        button.textContent = name
        button.onclick = act
        button.disabled = !!not
        button.title = not || ''
        return button
      })
      buttons.at(-1).classList.add('main')
      foot.replaceChildren(note, ...buttons)
      if (isOpen()) calm(foot, 500)
      else root.showModal()
      if (had && what !== 'choice') buttons.filter(one => !one.disabled).at(-1)?.focus()
      return buttons
    }

    // Another button can come to where the hand is. The second click of a double-click must not press it, and neither must a
    // click that was meant for what stood there before an answer came.
    const calms = new Map()
    function calm(part, time) {
      part.classList.add('calm')
      clearTimeout(calms.get(part))
      calms.set(part, setTimeout(() => part.classList.remove('calm'), time))
    }

    function close() { root.close() }

    root.addEventListener('close', () => {
      turn++
      clearTimeout(soon)
      goesOn = null
      // It has been read. What still runs goes on in the sidebar.
      if (shows === 'end' && !copy) last = null
      shows = null
      drawSide()
      ;(box.hidden ? open.disabled ? null : open : words)?.focus()
    })
    root.addEventListener('keydown', event => {
      // Space ticks a box here, and starts no deck.
      if (!event.metaKey && !event.ctrlKey) event.stopPropagation()
    })

    /* the choice */

    let go = null
    // `wish` is what a copy before this one wanted: {id, all, keys, going, inParts}. With `on` it goes on by itself, when nothing
    // else would happen than the owner has seen.
    function choose(id, wish, on) {
      if (copy) return show()
      last = null
      all = wish ? wish.all : app.open === 'all'
      keys = new Set(wish ? wish.keys : all ? [] : [app.open])
      touched = !!wish
      goesOn = on && !wish.inParts && id && stick(id) ? wish : null
      folder = place = null
      to = id && stick(id) ? theStick(id) : !wish && usable().length === 1 ? theStick(usable()[0].id) : null
      waits = !wish && !usable().length
      lost = null
      go = draw('choice', 'Copy to a stick', 'The player reads this stick. Your own files stay as they are.', ['Cancel', close], ['Copy', () => copyNow(false), true])[1]
      // With a longer name it would come to where Cancel was.
      go.classList.add('wide')
      drawWhere()
      drawLists()
      choice.scrollTop = 0
      ;(boxes.querySelector(':checked') ?? boxes.querySelector('input')).focus()
      look(true)
      // Finder can have filled one since it came.
      app.call('sticks').then(takeSticks, () => {})
    }

    function option(name, words, chosen, act) {
      const button = app.element(`<button class="choice" role="radio" tabindex="-1"><b class="cut"></b><small></small>${TICK}</button>`)
      button.children[0].textContent = name
      button.children[1].textContent = words
      button.setAttribute('aria-checked', chosen)
      if (chosen) button.tabIndex = 0
      button.disabled = !act
      button.onclick = act
      return button
    }

    function drawWhere() {
      const had = where.contains(document.activeElement)
      const all = sticks.map(({ id, name, format, free, why }) => {
        const holds = { FAT32: 'FAT32, files up to 4 GB', exFAT: 'exFAT, holds large files' }[format] ?? format
        return option(name, why ?? `${size(free)} free · ${holds}`, to?.id === id, why ? null : () => pick(theStick(id)))
      })
      if (folder) {
        const words = folder.update ? `Updates it. It is in ${folder.folder}` : `A new folder in ${folder.folder}`
        all.push(option(folder.name, words, to?.folder === folder, () => pick({ folder })))
      }
      const free = all.filter(one => !one.disabled)
      if (free.length && !free.some(one => one.tabIndex === 0)) free[0].tabIndex = 0
      if (!sticks.length) all.unshift(app.element('<p class="none">Put a stick in. It appears here by itself.</p>'))
      where.replaceChildren(...all)
      if (had) (free.find(one => one.tabIndex === 0) ?? folderButton).focus()
    }
    // Tab goes to the chosen one, and the arrows go on from there.
    where.onkeydown = event => {
      const way = { ArrowDown: 1, ArrowRight: 1, ArrowUp: -1, ArrowLeft: -1 }[event.key]
      const free = [...where.querySelectorAll('[role=radio]:not(:disabled)')], at = free.indexOf(document.activeElement)
      if (!way || at < 0) return
      event.preventDefault()
      free[(at + way + free.length) % free.length].click()
    }

    function pick(next) {
      to = next
      place = lost = null
      waits = false
      drawWhere()
      look(true)
    }

    folderButton.onclick = async () => {
      folderButton.disabled = true
      try {
        const picked = await app.call('exportTo', { sticks: true })
        // Null when the panel was dismissed. What was chosen before still counts.
        if (picked?.stick) {
          if (!stick(picked.stick)) sticks = await app.call('sticks')
          drawSide()
          if (!stick(picked.stick)) throw Error('This stick isn’t there any more. Put it in again.')
          pick(theStick(picked.stick))
        } else if (picked) pick({ folder: folder = picked })
      } catch (error) {
        to = place = null
        waits = false
        drawWhere()
        turn++
        nothing('', error.message)
      }
      folderButton.disabled = false
    }

    // All music and the playlists take the place of each other.
    function drawLists() {
      const had = boxes.contains(document.activeElement) ? document.activeElement.value : null
      const at = boxes.scrollTop
      keys = new Set([...keys].filter(key => app.playlist(key)))
      boxes.replaceChildren(...[{ key: 'all', name: 'All music', ids: { length: app.songs.size } }, ...app.playlists].map(({ key, name, ids }) => {
        const label = app.element('<label class="tick"><input type="checkbox" tabindex="0"><span class="cut"></span><em></em></label>')
        const input = label.firstElementChild
        input.value = key
        input.checked = key === 'all' ? all : keys.has(key)
        label.children[1].textContent = name
        label.lastElementChild.textContent = count(ids.length)
        input.onchange = () => {
          touched = true
          goesOn = null
          if (key === 'all') { all = input.checked; keys.clear() } else { all = false; keys[input.checked ? 'add' : 'delete'](key) }
          for (const one of boxes.querySelectorAll('input')) one.checked = one.value === 'all' ? all : keys.has(one.value)
          look()
        }
        return label
      }))
      boxes.scrollTop = at
      if (had !== null) (boxes.querySelector(`input[value="${CSS.escape(had)}"]`) ?? boxes.querySelector('input')).focus()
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
      calm(boxes, 250)
    }

    // There is nothing to copy yet, or something is wrong.
    function nothing(words, problem) {
      plan.replaceChildren(...problem ? [alarm(sentence(problem))] : [])
      text(note, words)
      go.disabled = true
      text(go, 'Copy')
    }

    // One look after the other, because the program keeps only the last of each answer. Those between are left out.
    function look(again) {
      const n = ++turn
      clearTimeout(soon)
      tracks = changes = null
      go.disabled = true
      if (again || !plan.childElementCount) nothing('')
      if (to) text(note, 'Looking…')
      queue = queue.then(async () => {
        if (n !== turn) return
        try { await work(n) } catch (error) { if (n === turn) nothing('', error.message) }
      })
    }

    async function work(n) {
      const some = all || keys.size
      if (!to) return nothing((lost ? `${lost} was pulled out. ` : '') + (some ? 'Choose a stick.' : 'Choose playlists and a stick.'))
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
          await app.refresh()
          // That has begun another look.
          if (n !== turn) return
        }
      }
      if (!all && !keys.size) return nothing('Choose playlists.')
      const names = all ? null : app.playlists.filter(one => keys.has(one.key)).map(one => one.name)
      const found = await app.call('exportTracks', { playlists: names })
      if (n !== turn) return
      if (!found.tracks) {
        nothing('There are no songs to copy in it.')
        const out = leftOut(found)
        if (out.length) plan.replaceChildren(table(out))
        return
      }
      const next = await app.call('exportChanges', { tracks: found.number, place: place.number })
      if (n !== turn) return
      tracks = found
      changes = next
      drawPlan()
    }

    const leftOut = ({ missing, tooLong, withoutBeats }) => [
      [missing.length, `${of(missing.length, 'song')} can’t come along: ${of(missing.length, 'its file is missing or has changed', 'their files are missing or have changed')}`, missing],
      [tooLong.length, `${of(tooLong.length, 'song')} can’t come along: longer than 4 GB, which is too much for a stick`, tooLong],
      [withoutBeats, of(withoutBeats, 'song has no beats yet, and comes without them', 'songs have no beats yet, and come without them')],
    ].filter(([n]) => n)

    function drawPlan() {
      const { copy: more, bytes, waiting, stay, going, listsGoing, lost, same, free, short, shortAfter } = changes
      const { name, damaged, update, other, repair, corrections, chosen } = place
      const home = !to.id, thing = home ? 'the folder' : 'the stick'
      const sums = [
        [more, of(more, 'song is new', 'songs are new'), size(bytes) + ' to copy'],
        [waiting, of(waiting, 'song is', 'songs are') + ' there already from the last try'],
        [stay, of(stay, 'song stays', 'songs stay')],
        [going.length, of(going.length, 'song goes', 'songs go') + ' away from ' + thing, going],
        [listsGoing.length, of(listsGoing.length, 'playlist goes', 'playlists go') + ' away from ' + thing, listsGoing],
        [corrections, of(corrections, 'correction') + ' from a player came back to this Mac'],
        ...leftOut(tracks),
      ].filter(([n]) => n)
      if (!more && !waiting && !going.length && !listsGoing.length && !same) sums.unshift(['', 'Only playlists, beats or names have changed'])

      const alarms = []
      if (damaged) alarms.push(['The list on this stick can’t be read', 'So a player finds nothing on it. This writes a new one.'])
      if (update?.older) alarms.push(['The newest list on it is damaged', 'This compares with the one before.'])
      if (other) alarms.push(['Another Mac wrote this stick', 'It gets your music in the place of what it has.'])
      if (lost) alarms.push(sentence(lost))
      if (repair) alarms.push(['Some songs on it were damaged the last time', 'This reads all of it, and repairs them.'])
      const inParts = short > 0 && !home && !shortAfter
      if (inParts) {
        alarms.push(['The old and the new songs don’t fit at once', 'The old ones can go first. If the copy stops in the middle, the stick has only a part until you copy again.'])
      } else if (short) {
        alarms.push([`${home ? 'This Mac' : name} is too full`, `${size(short)} more must be free.` + (home ? '' : ' Choose fewer playlists, or take files off it in Finder.')])
      }
      const warning = alarms.length ? alarm(...alarms) : null
      if (inParts) {
        const button = app.element('<button tabindex="0">Take the old songs off first</button>', warning)
        button.onclick = () => copyNow(true)
      }
      plan.replaceChildren(...[warning, table(sums)].filter(Boolean))

      text(note, same && !repair ? 'Everything is on it already.'
        : `${songs(tracks.tracks)}, ${size(tracks.bytes)} on ${thing}` + (short ? '' : ` · ${size(Math.max(0, free - bytes))} stay free`))
      text(go, repair ? 'Repair' : more + waiting ? `Copy ${songs(more + waiting)}` : 'Update')
      go.disabled = same && !repair || short > 0

      // Two sticks can have the same name. The program knows what this one got the last time.
      const known = goesOn && to.id && (to.id === goesOn.id || JSON.stringify([chosen?.all, chosen?.keys]) === JSON.stringify([all, [...keys]]))
      const agreed = known && !warning && !go.disabled && [...going, ...listsGoing].every(name => goesOn.going.includes(name))
      goesOn = null
      if (agreed) copyNow(false)
    }

    function copyNow(inParts) {
      if (copy || !changes) return
      const wanted = { tracks: tracks.number, place: place.number, changes: changes.number, chosen: { all, keys: [...keys] } }
      turn++
      start({ ...place, id: to.id }, wanted, { id: to.id, all, keys: [...keys], going: [...changes.going, ...changes.listsGoing], inParts })
    }

    // Songs and sticks can come and go while it is open.
    app.on('playlists', () => {
      if (shows !== 'choice') return
      drawLists()
      clearTimeout(soon)
      soon = setTimeout(() => look(), 400)
    })

    /* the copy that runs */

    function show() {
      if (!copy) return last?.draw()
      const { name, id } = copy
      stopButton = draw('runs', `Copying to ${name}`, 'You can close this and play on.' + (id ? ' Leave the stick in.' : ''),
        [act.getAttribute('aria-label'), stop, act.disabled], ['Close', close])[0]
    }

    return {
      isOpen, close, choose, show,
      line: runs.querySelector('.line'),
      far(words, small) {
        text(far, words)
        text(more, small)
      },
      stopper(words, off) {
        if (shows !== 'runs' || !stopButton) return
        text(stopButton, words)
        stopButton.disabled = off
      },
      end(name, words, parts, ...actions) {
        over.replaceChildren(...parts.filter(Boolean))
        draw('end', name, words, ...actions)
      },
      ejecting(on) {
        if (shows !== 'end') return
        for (const button of foot.querySelectorAll('button')) button.disabled = on
        text(about, 'Ejecting…')
      },
      // Whether the dialog could say it.
      said(words) {
        if (!isOpen()) return false
        over.replaceChildren()
        draw('end', words, '', ['Done', close])
        return true
      },
      // The stick that this is about was pulled out.
      gone() { if (shows === 'end' && !ejecting) close() },
      sticks() {
        // The next step can wait for the stick.
        if (shows === 'end' && last && !ejecting) return last.draw()
        if (shows !== 'choice') return
        if (to?.id && !stick(to.id)) {
          const { name } = to
          pick(null)
          lost = name
        } else if (waits && usable().length === 1) pick(theStick(usable()[0].id))
        else {
          waits &&= !usable().length
          drawWhere()
        }
      },
    }
  })()

  app.on('closing', sheet.close)
  app.on('songs', drawSide)
  decks.on({ sticks: takeSticks, copying: takeCopying })
  app.on('ready', () => app.call('sticks').then(takeSticks, () => {}))
  drawSide()
})
