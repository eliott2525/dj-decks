'use strict'

window.decks = (() => {
  const pending = new Map()
  // The native workers outlive a WebKit process restart.
  const session = crypto.getRandomValues(new Uint32Array(1))[0] || 1
  let serial = 0, notify = () => {}
  // What the program tells without being asked, by name.
  const news = { progress() {}, song() {}, listening() {}, sticks() {}, copying() {} }

  function call(op, args = {}) {
    return new Promise((resolve, reject) => {
      const number = ++serial
      const handler = window.webkit?.messageHandlers?.[['choose', 'exportTo'].includes(op) ? op : 'library']
      if (!handler) throw Error('Open Decks on your Mac to connect to the music library.')
      pending.set(number, { resolve, reject })
      try {
        handler.postMessage(JSON.stringify({ session, number, op, args }))
      } catch (error) {
        pending.delete(number)
        reject(error)
      }
    })
  }

  function receive(message) {
    if (message.session !== session) return
    for (const name in news) if (message[name]) return news[name](message[name])
    const request = pending.get(message.number)
    if (!request) return
    pending.delete(message.number)
    if (message.error) request.reject(Error(message.error))
    else request.resolve(message.result)
  }

  // At most three scheduled buffers. Rust uses the deck decoder, so seeking to
  // a marker includes exactly the same MP3/AAC delay adjustment as analysis.
  let context, current, generation = session * 1048576
  let reading = Promise.resolve()

  function position(session) {
    const now = context.currentTime
    let time = session.last
    for (const piece of session.queue) {
      if (now < piece.when) break
      time = piece.offset + Math.min(piece.source.buffer.duration, now - piece.when)
    }
    return time
  }

  function silence(session) {
    cancelAnimationFrame(session.animation)
    for (const { source } of session.queue) {
      source.onended = null
      source.stop()
      source.disconnect()
    }
  }

  function stop() {
    const session = current
    if (!session) return
    const time = position(session)
    current = null
    silence(session)
    call('stop').catch(() => {})
    notify({ id: session.id, time, playing: false })
  }

  function update(session) {
    if (session !== current) return
    notify({ id: session.id, time: position(session), playing: true })
    session.animation = requestAnimationFrame(() => update(session))
  }

  function buffer(data, rate) {
    const raw = atob(data)
    if (!raw.length) return null
    const bytes = new Uint8Array(raw.length)
    for (let i = 0; i < bytes.length; i++) bytes[i] = raw.charCodeAt(i)
    // All supported hosts are little endian.
    const frames = new Float32Array(bytes.buffer)
    const audio = context.createBuffer(2, frames.length / 2, rate)
    const left = audio.getChannelData(0), right = audio.getChannelData(1)
    for (let i = 0; i < left.length; i++) {
      left[i] = frames[2 * i]
      right[i] = frames[2 * i + 1]
    }
    return audio
  }

  // One question at a time. A hand that looks for a place passes many, and only the last one is worth reading.
  function frames(s, args) {
    const answer = reading.then(() => s === current ? call('frames', args) : null)
    reading = answer.catch(() => {})
    return answer
  }

  async function fill(s) {
    if (s.filling || s !== current) return
    s.filling = true
    try {
      while (s === current && s.queue.length < 3 && s.next < s.end) {
        const first = s.next
        const count = Math.min(s.rate, s.end - first)
        const result = await frames(s, { token: s.token, first, count })
        if (s !== current) return
        // It is still being decoded. Ask again, unless the hand has chosen another place meanwhile.
        if (result.later) continue
        const audio = buffer(result.data, s.rate)
        if (!audio) {
          if (!s.queue.length) throw Error('No sound is available at this position.')
          s.next = s.end
          break
        }
        if (result.last && s.loop && first + audio.length < s.end) {
          throw Error('The loop extends past the audio.')
        }
        const source = context.createBufferSource()
        source.buffer = audio
        source.connect(context.destination)
        const offset = first / s.rate
        const when = Math.max(s.tail, context.currentTime + .012)
        s.tail = when + audio.duration
        s.next += audio.length
        if (result.last) s.next = s.end
        if (s.next === s.end && s.loop) s.next = s.first
        source.onended = () => {
          if (current !== s) return
          source.disconnect()
          s.last = offset + audio.duration
          s.queue = s.queue.filter(piece => piece.source !== source)
          if (s.next === s.end && !s.queue.length) stop()
          else refill(s)
        }
        source.start(when)
        s.queue.push({ source, offset, when })
      }
    } finally {
      s.filling = false
    }
  }

  function refill(s) {
    fill(s).catch(error => {
      if (s !== current) return
      stop()
      window.dispatchEvent(new CustomEvent('decks-audio-error', { detail: error.message }))
    })
  }

  async function play(id, start, end, loop) {
    stop()
    if (!(Number.isFinite(start) && Number.isFinite(end) && end > start && start >= 0)) {
      throw Error('Choose a position within the track.')
    }
    context ??= new AudioContext()
    const token = ++generation
    const session = { id, token, last: start, queue: [], tail: 0, loop }
    current = session
    try {
      // Resume during the user gesture, before waiting for the file.
      const [, { rate }] = await Promise.all([context.resume(), call('audio', { id, token })])
      if (current !== session) return
      session.rate = rate
      // It is another place when `seek` came first.
      session.next = session.first = Math.round(session.last * rate)
      session.end = Math.round(end * rate)
      if (session.next >= session.end) throw Error('Choose a position within the track.')
      // The playhead goes with the first piece of sound. The others come while it plays.
      update(session)
      await fill(session)
    } catch (error) {
      if (current !== session) return
      stop()
      throw error
    }
  }

  // Another place in the track that plays. The program keeps it open, so nothing is decoded again.
  async function seek(time) {
    const old = current
    if (!old) return
    if (!old.rate) {
      old.last = time
      return
    }
    // The Mac can have put the output to sleep, or changed it.
    context.resume().catch(() => {})
    silence(old)
    // What is still on its way for the old place finds that it is no longer the current one.
    const session = { ...old, last: time, next: Math.round(time * old.rate), queue: [], tail: 0, filling: false }
    current = session
    try {
      if (!(session.next >= 0 && session.next < session.end)) throw Error('Choose a position within the track.')
      update(session)
      await fill(session)
    } catch (error) {
      if (current !== session) return
      stop()
      throw error
    }
  }

  return { call, receive, on: listeners => Object.assign(news, listeners), player: { play, seek, stop, onTime(fn) { notify = fn } } }
})()
