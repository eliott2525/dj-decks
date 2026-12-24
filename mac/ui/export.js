'use strict'

// Copies tracks into a new folder on this Mac, to try what a USB drive would get. The page never sees or sends a
// path to write to: Rust keeps the tracks that were counted and the place that was picked, and gives each a number.
function exportView({ group, notice, lists, saved, begin, end, cancelled }) {
  const $ = id => document.getElementById(id)
  const dialog = $('export')
  let names = [], turn = 0, tracks = null, place = null, picking = false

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
    $('exportStart').disabled = !tracks?.tracks || !place || picking
    $('exportPlace').disabled = picking
  }

  function say(id, text, problem = false) {
    $(id).textContent = text
    $(id).classList.toggle('problem', problem)
  }

  async function look() {
    const n = ++turn
    tracks = null
    ready()
    say('exportScope', 'Counting tracks…')
    $('exportMissing').replaceChildren()
    try {
      const i = $('exportTracks').selectedIndex
      const found = await decks.call('exportTracks', { playlist: i ? names[i - 1] : null })
      if (n !== turn) return
      tracks = found
      const notes = [songs(found.tracks) + (found.tracks ? ', ' + size(found.bytes) : '')]
      if (found.withoutBeats) notes.push(found.withoutBeats.toLocaleString() + ' without beats')
      say('exportScope', notes.join(' · '))
      group('Left out, the file is missing or has changed', found.missing, $('exportMissing'))
    } catch (error) {
      if (n === turn) say('exportScope', error.message, true)
    }
    ready()
  }

  $('exportPlace').onclick = async () => {
    picking = true
    ready()
    try {
      const picked = await decks.call('exportTo')
      // Null when the panel was dismissed. What was picked before still counts.
      if (picked) {
        place = picked
        say('exportFolder', `Creates “${place.name}” in ${place.folder}`)
      }
    } catch (error) {
      place = null
      say('exportFolder', error.message, true)
    }
    picking = false
    ready()
  }

  $('exportStart').onclick = async () => {
    const wanted = { tracks: tracks.number, place: place.number }
    dialog.close()
    if (!begin('Exporting…')) return
    // Both would wait for the same worker.
    $('usb').disabled = true
    let message
    try {
      // A correction that is still being saved belongs in the export too. Without it, the copy would be a surprise.
      const lost = await saved()
      if (lost) throw Error(lost + ' So the export was not started, and nothing was created.')
      const done = cancelled() ? { stopped: true } : await decks.call('exportStart', wanted)
      message = done.stopped ? 'Export cancelled. Nothing was created.'
        : `${songs(done.tracks)} exported to ${done.folder}`
      if (done.failed?.length) message += `. ${songs(done.failed.length)} left out: ${done.failed.join(' ')}`
    } catch (error) {
      message = error.message
    }
    $('usb').disabled = false
    end()
    notice(message)
  }

  $('exportTracks').onchange = look
  $('exportClose').onclick = () => dialog.close()
  dialog.onclose = () => { turn++ }

  // Each export asks for its place again. The last one has used it.
  return function open() {
    const { all, chosen } = lists()
    names = all
    place = null
    $('exportTracks').replaceChildren(new Option('All music'), ...names.map(name => new Option(name)))
    $('exportTracks').selectedIndex = names.indexOf(chosen) + 1
    say('exportFolder', '')
    dialog.showModal()
    dialog.querySelector('.body').scrollTop = 0
    look()
  }
}
