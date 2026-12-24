'use strict'

// Copies tracks into a folder on this Mac, to try what a USB drive would get: a new folder, or an earlier export that is
// brought up to date. The page never sees or sends a path to write to: Rust keeps the tracks that were counted, the
// place that was picked and the changes that were shown, and gives each a number.
function exportView({ group, notice, lists, saved, begin, end, cancelled, refresh }) {
  const $ = id => document.getElementById(id)
  const dialog = $('export')
  let turn = 0, tracks = null, place = null, changes = null, picking = false

  const songs = n => n.toLocaleString() + (n === 1 ? ' track' : ' tracks')

  // As the Finder counts.
  function size(bytes) {
    const units = ['KB', 'MB', 'GB', 'TB']
    let n = bytes / 1000, i = 0
    while (n >= 999.5 && i < 3) {
      n /= 1000
      i++
    }
    return (n < 10 && i ? n.toFixed(1) : Math.ceil(n)) + ' ' + units[i]
  }

  function ready() {
    $('exportStart').disabled = !tracks?.tracks || !place || picking || (place.update && !changes)
    $('exportStart').textContent = place?.update ? 'Update' : 'Create folder'
    $('exportPlace').disabled = picking
  }

  function say(id, text, problem = false) {
    $(id).textContent = text
    $(id).classList.toggle('problem', problem)
  }

  const boxes = () => Array.from($('exportTracks').querySelectorAll('input'))

  // The first box is all music. It and the playlists take the place of each other.
  function tick(event) {
    const [all, ...rest] = boxes()
    if (event.target === all) rest.forEach(box => { box.checked = false })
    else all.checked = false
    look()
  }

  async function look() {
    const n = ++turn
    const [all, ...rest] = boxes()
    const chosen = rest.filter(box => box.checked).map(box => box.value)
    tracks = changes = null
    ready()
    $('exportMissing').replaceChildren()
    $('exportGoing').replaceChildren()
    if (!all.checked && !chosen.length) {
      say('exportScope', 'Choose all music, or one playlist or more.')
      if (place) where()
      return
    }
    say('exportScope', 'Counting tracks…')
    try {
      const found = await decks.call('exportTracks', { playlists: all.checked ? null : chosen })
      if (n !== turn) return
      tracks = found
      const notes = [songs(found.tracks) + (found.tracks ? ', ' + size(found.bytes) : '')]
      if (chosen.length > 1) notes.push(chosen.length.toLocaleString() + ' playlists')
      if (found.withoutBeats) notes.push(found.withoutBeats.toLocaleString() + ' without beats')
      say('exportScope', notes.join(' · '))
      group('Left out, the file is missing or has changed', found.missing, $('exportMissing'))
      group('Left out, longer than 4 GB and too long for a USB drive', found.tooLong, $('exportMissing'))
    } catch (error) {
      if (n === turn) say('exportScope', error.message, true)
    }
    if (n === turn) await compare()
  }

  // What it does comes first, because a path can be long.
  function where(what = '') {
    say('exportFolder', place.update ? `Updates “${place.name}”${what && ': ' + what}. It is in ${place.folder}`
      : `Creates “${place.name}” in ${place.folder}`)
  }

  // What an earlier export gets and loses. Nothing starts before the owner has seen it.
  async function compare() {
    const n = turn, at = place
    changes = null
    $('exportGoing').replaceChildren()
    ready()
    if (!place?.update || !tracks?.tracks) {
      if (place) where()
      return
    }
    where('comparing…')
    try {
      const found = await decks.call('exportChanges', { tracks: tracks.number, place: place.number })
      if (n !== turn || at !== place) return
      changes = found
      const parts = [found.copy ? songs(found.copy) + ' to copy, ' + size(found.bytes) : found.waiting ? 'nothing to copy' : 'no new tracks']
      if (found.waiting) parts.push(found.waiting.toLocaleString() + ' copied already')
      parts.push(found.stay.toLocaleString() + (found.stay === 1 ? ' stays' : ' stay'))
      const lists = found.listsGoing.length, gone = found.going.length ? [songs(found.going.length)] : []
      if (lists) gone.push(lists.toLocaleString() + (lists === 1 ? ' playlist' : ' playlists'))
      if (gone.length) parts.push(gone.join(' and ') + ' will be removed')
      where(parts.join(' · '))
      const older = at.update.older && 'The newest list in this export is damaged, so this compares with the one before it. Tracks that only the damaged one had aren’t named here.'
      for (const text of [found.lost, older].filter(Boolean)) {
        const problem = document.createElement('p')
        problem.className = 'problem'
        problem.textContent = text
        $('exportGoing').append(problem)
      }
      group('Playlists that will be removed from this export', found.listsGoing, $('exportGoing'))
      group('Tracks that will be removed from this export', found.going, $('exportGoing'))
    } catch (error) {
      if (n === turn && at === place) say('exportFolder', error.message, true)
    }
    ready()
  }

  $('exportPlace').onclick = async () => {
    const n = turn
    picking = true
    ready()
    let picked = null
    try {
      picked = await decks.call('exportTo')
      // Null when the panel was dismissed. What was picked before still counts.
      if (picked) place = picked
    } catch (error) {
      place = changes = null
      $('exportGoing').replaceChildren()
      say('exportFolder', error.message, true)
    }
    picking = false
    ready()
    // While the tracks are still counted, that compares them at its end.
    if (picked && (n === turn || tracks)) await compare()
    else if (picked) where()
  }

  $('exportStart').onclick = async () => {
    const wanted = { tracks: tracks.number, place: place.number, changes: changes?.number }
    const kept = place.update && place.name
    dialog.close()
    if (!begin(kept ? 'Updating…' : 'Exporting…')) return
    // Both would wait for the same worker.
    $('usb').disabled = true
    let message
    try {
      // A correction that is still being saved belongs in the export too. Without it, the copy would be a surprise.
      const lost = await saved()
      if (lost) throw Error(lost + ' So the export was not started, and nothing was created.')
      const done = cancelled() ? { stopped: true, kept } : await decks.call('exportStart', wanted)
      message = done.stopped ? 'Export cancelled. ' + (done.kept ? `“${done.kept}” still has what it had before.` : 'Nothing was created.')
        : done.updated ? `${done.folder} is up to date: ${songs(done.tracks)}, ${done.new.toLocaleString()} new, ${done.went.toLocaleString()} removed`
        : `${songs(done.tracks)} exported to ${done.folder}`
      if (done.unchecked) message += '. You cancelled while it was read again, so not all of it was compared'
      const taken = done.corrections
      if (taken) message += `. ${taken.toLocaleString()} ${taken === 1 ? 'correction' : 'corrections'} from a player came back to this Mac`
      if (done.failed?.length) message += `. ${songs(done.failed.length)} left out: ${done.failed.join(' ')}`
      if (done.lost) message += (message.endsWith('.') ? ' ' : '. ') + done.lost
    } catch (error) {
      message = error.message
    }
    // What players had corrected in it is in the library by now, also after a cancel or an error.
    if (kept && !await refresh()) message += '. The list of your tracks could not be read again, so it can show old beats. Open Decks again'
    $('usb').disabled = false
    end()
    notice(message)
  }

  $('exportClose').onclick = () => dialog.close()
  dialog.onclose = () => { turn++ }

  function box(name, value, checked) {
    const label = document.createElement('label'), input = document.createElement('input')
    const text = document.createElement('span')
    input.type = 'checkbox'
    input.value = value
    input.checked = checked
    input.onchange = tick
    text.textContent = text.title = name
    label.append(input, text)
    return label
  }

  // Each export asks for its place again. The last one has used it.
  return function open() {
    const { all, chosen } = lists()
    // Two playlists with one name come along together.
    const names = Array.from(new Set(all))
    place = changes = null
    $('exportTracks').replaceChildren(box('All music', '', !names.includes(chosen)),
      ...names.map(name => box(name, name, name === chosen)))
    say('exportFolder', '')
    dialog.showModal()
    dialog.querySelector('.body').scrollTop = 0
    $('exportTracks').querySelector(':checked').scrollIntoView({ block: 'nearest' })
    look()
  }
}
