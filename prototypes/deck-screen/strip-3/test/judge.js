// Runs inside the page, before its own scripts. After each picture that a player's screen draws, it reads a few rows of the
// canvas and judges them. The colours decide what it sees. The player's `view` only says what should be seen.
//
// A column of the picture is amber, plain (you see the background, without amber) or unknown (a wave, a tick, the line).
// So a loud wave or a tick inside the loop never cuts the zone in two, and a change of the look doesn't break the test.
{
  const ROWS = [.16, .24, .32, .4, .46, .6, .72, .84], WHOLE_ROWS = [.12, .3, .5, .7, .88]
  /** Millimetres around the line, and around the edges of the loop, where marks may lie over the picture. EDGE: how wide a drawn edge is. */
  const LINE = 1, MARK = 2.9, EDGE = .8
  const light = (r, g, b) => .3 * r + .59 * g + .11 * b
  /** 1 amber, -1 background, 0 anything else. Red (a first beat) has a lower hue than amber. */
  function kind(r, g, b) {
    if (r - b >= 14 && r > g && g > b) { const hue = 60 * (g - b) / (r - b); return hue > 24 && hue < 58 ? 1 : 0 }
    return Math.max(r, g, b) < 48 ? -1 : 0
  }
  const isRed = (r, g, b) => r - b > 90 && r > g && 60 * (g - b) / (r - b) < 22

  /** The rows of a canvas, one after the other. */
  function read(canvas, rows) {
    const W = canvas.width, ctx = canvas.getContext('2d'), out = []
    for (const y of rows) out.push(ctx.getImageData(0, Math.min(canvas.height - 1, Math.round(y * canvas.height)), W, 1).data)
    return out
  }
  /** For each column: 1 amber, 2 the strong amber of an edge, 3 amber in some rows and plain in others: a broken line (the end that Loop out would make), -1 plain, 0 unknown. */
  function columns(rows, W) {
    const out = new Int8Array(W)
    for (let x = 0; x < W; x++) {
      let amber = 0, plain = 0, strong = 0
      for (const d of rows) { const r = d[x * 4], b = d[x * 4 + 2], k = kind(r, d[x * 4 + 1], b); if (k > 0) { amber++; if (r > 225 && b < 60) strong++ } else if (k < 0) plain++ }
      out[x] = amber && plain > 1 ? 3 : amber > plain ? strong * 2 > amber ? 2 : 1 : plain ? -1 : 0
    }
    return out
  }
  /**
   * Connected amber zones. `from` and `to` are the first and last amber column. The true edge lies between `low` and `from`, `to` and
   * `high`. A drawn edge of strong amber may stand on either side of the true one: `inFrom` and `inTo` are where it ends.
   */
  function zones(cols, hidden) {
    const out = [], W = cols.length
    let last = null, gap = false
    for (let x = 0; x < W; x++) {
      if (cols[x] === 1 || cols[x] === 2) {
        if (last && !gap) last.to = x + 1
        else { let low = x; while (low > 0 && cols[low - 1] === 0) low--; last = { from: x, to: x + 1, low }; out.push(last) }
        gap = false
      } else if (cols[x] === -1 && !hidden(x)) gap = true
    }
    for (const z of out) {
      z.high = z.to; while (z.high < W && cols[z.high] === 0) z.high++
      // The outermost column is only partly covered, so it can look weaker. A broken line is an edge too.
      const drawn = (x) => cols[x] === 2 || cols[x] === 3
      z.inFrom = z.from; if (drawn(z.inFrom + 1)) z.inFrom++; while (z.inFrom < z.to && drawn(z.inFrom)) z.inFrom++
      z.inTo = z.to; if (drawn(z.inTo - 2)) z.inTo--; while (z.inTo > z.from && drawn(z.inTo - 1)) z.inTo--
      // A zone of strong amber alone, or an edge wider than an edge can be.
      if (z.inFrom - z.from > 10 || z.inFrom >= z.to) z.inFrom = z.from
      if (z.to - z.inTo > 10 || z.inTo <= z.from) z.inTo = z.to
    }
    return out
  }
  /** How far the seen edge is from the true one, in pixels. Nothing when something lies over it, or when it is off the picture. */
  function edge(a, b, inner, at, W, hidden) {
    if (at < 2 || at > W - 2 || hidden(Math.round(at)) || hidden(Math.round(a)) || hidden(Math.round(b)) || b - a > 8) return null
    return Math.min(at < a ? a - at : at > b ? at - b : 0, Math.abs(at - inner))
  }
  /** Ticks in one row: what is red, or brighter than both sides. */
  function ticks(d, W, mm) {
    const g = Math.max(3, Math.round(1.2 * mm)), out = [], L = (x) => light(d[x * 4], d[x * 4 + 1], d[x * 4 + 2])
    let run = null
    for (let x = g; x < W - g; x++) {
      const red = isRed(d[x * 4], d[x * 4 + 1], d[x * 4 + 2])
      if (red || L(x) - Math.max(L(x - g), L(x + g)) > 35) { if (!run) out.push(run = { a: x, b: x, red: 0 }); run.b = x; run.red ||= red } else run = null
    }
    return out.filter((r) => r.b - r.a < 1.5 * mm).map((r) => ({ at: (r.a + r.b + 1) / 2, red: Boolean(r.red) }))
  }
  /** The ticks that one unbroken stretch of track has: each beat once, evenly spaced, red on the first of each bar. */
  function due(player, place, line, scale, W) {
    const out = [], a = Math.max(0, Math.ceil(player.beatAt(place - line / scale))), b = player.beatAt(Math.min(player.track.seconds, place + (W - line) / scale))
    for (let n = a; n <= b; n++) out.push({ at: line + (player.placeOf(n) - place) * scale, red: player.barOf(n).beat === 1 })
    return out
  }
  function compare(seen, want, away, W) {
    let worst = 0, lost = 0, extra = 0, wrong = 0, count = 0
    const far = (x) => x < 14 || x > W - 14 || away(x)
    for (const w of want) {
      if (far(w.at)) continue
      count++
      const near = seen.reduce((m, s) => Math.abs(s.at - w.at) < Math.abs((m?.at ?? 1e9) - w.at) ? s : m, null), d = near ? Math.abs(near.at - w.at) : 1e9
      if (d > 2.5) lost++; else { worst = Math.max(worst, d); if (near.red !== w.red) wrong++ }
    }
    for (const s of seen) if (!far(s.at) && !want.some((w) => Math.abs(w.at - s.at) <= 2.5)) extra++
    return { worst, lost, extra, wrong, count }
  }
  /** The row where the ticks can be seen best. The look may change, so it is looked for and not written down. */
  function tickRow(canvas, want, away, mm, parts) {
    const W = canvas.width, H = canvas.height, all = canvas.getContext('2d').getImageData(0, 0, W, H).data, good = []
    for (let y = 1; y < H - 1; y += 1) {
      if (!parts(y / H)) continue
      const c = compare(ticks(all.subarray(y * W * 4, (y + 1) * W * 4), W, mm), want, away, W)
      if (c.count > 2 && !c.lost && !c.extra && !c.wrong) good.push(y)
    }
    // The middle of the longest run of good rows.
    let best = null
    for (let i = 0, j; i < good.length; i = j) { for (j = i + 1; j < good.length && good[j] === good[j - 1] + 1; j++); if (!best || j - i > best[1] - best[0]) best = [i, j] }
    return best && (good[(best[0] + best[1]) >> 1] + .5) / H
  }

  const judge = window.judge = {
    on: false, records: [], real: null, realOn: false, frozen: false, faults: [],
    /** `tape`, `whole`, `meter`: selectors. `head`: where the line is. `seconds`: how much time the picture holds. */
    setup(options) {
      judge.o = { head: .5, seconds: 12, ...options }
      judge.decks = deck.players.map((player, i) => {
        const box = document.querySelectorAll('.screen')[i], face = deck.faces[i], draw = face.frame.bind(face), find = (s) => s && box.querySelector(s)
        const d = { i, player, draw, tape: find(options.tape), whole: find(options.whole), meter: find(options.meter), n: 0, last: null }
        face.frame = (v, t) => {
          if (judge.frozen) { d.cut = true; return }
          draw(v, t)
          try { if (judge.on) sample(d, v, t) } catch (e) { judge.faults.push(String(e.stack || e)); judge.on = false }
          const w = judge.want
          if (w && w.i === i && v.loop) { const p = (v.place - v.loop.start) / v.loop.length; if (p >= w.low && p <= w.high) { judge.want = null; judge.frozen = true; w.done(p) } }
        }
        return d
      })
    },
    start() { judge.records = []; for (const d of judge.decks) { d.cut = true; d.row = d.meterRow = undefined; d.n = 0 } judge.on = true },
    take() { judge.on = false; const r = judge.records; judge.records = []; return { records: r, faults: judge.faults.splice(0), rows: judge.decks.map((d) => [d.row, d.meterRow]) } },
    /** Stops the picture (not the sound) when the line is in this part of the loop, so that a photo shows exactly that moment. */
    freeze: (i, low, high) => new Promise((done) => { judge.want = { i, low, high, done } }),
    stop() { judge.frozen = true }, go() { judge.frozen = false },
    /** A beat where the music after it differs from the four beats before it. Only there can you see whether the next lap is drawn. */
    where(player) {
      const { data } = player.bands, per = 44100 / 110, at = (n) => Math.round(player.placeOf(n) * per), len = Math.round(player.beat * per)
      let best = null
      for (let n = 32; n < player.beatAt(player.track.seconds) - 72; n += 4) {
        let sum = 0
        for (let k = 0; k < 4 * len * 3; k += 3) sum += Math.abs(data[at(n) * 3 + k] - data[at(n - 4) * 3 + k])
        sum /= 4 * len
        if (!best || sum > best.sum) best = { n, sum }
      }
      return best
    },
  }

  function sample(d, v, t) {
    const { o } = judge, c = d.tape, W = c.width, H = c.height, mm = parseFloat(getComputedStyle(c).getPropertyValue('--mm')) || 4
    const line = W * o.head, scale = W / o.seconds / (1 + v.tempo), hidden = (x) => Math.abs(x - line) <= LINE * mm
    const rows = read(c, ROWS), cols = columns(rows, W), seen = zones(cols, hidden), r = { i: d.i, t, cut: Boolean(d.cut), n: seen.length, place: v.place, tempo: v.tempo, loop: v.loop && [v.loop.start, v.loop.length], hand: v.hand, playing: v.playing, ghost: v.ghost, scale, W, mm }
    d.cut = false
    const L = v.loop ?? (v.would && { start: v.would.start, length: v.would.end - v.would.start }), k = d.n++
    r.would = !v.loop && Boolean(L)
    if (seen.length > 1) r.zones = seen.map((z) => [z.from, z.to])
    let xf = null, xt = null
    // The mark of slip (where the track would be) can lie over an edge. Then the edge can't be measured.
    const ghost = v.ghost === null ? -1e4 : line + (v.ghost - v.place) * scale, over = (x) => hidden(x) || Math.abs(x - ghost) < 1.8 * mm
    if (L) {
      xf = line + (L.start - v.place) * scale; xt = xf + L.length * scale
      r.shown = Math.max(0, Math.min(W, xt) - Math.max(0, xf))
      const a = seen[0], b = seen.at(-1)
      if (a) {
        // An edge stands outside the loop. The line covers a part of it when the true end is just beside the line. Then nobody can measure it.
        const part = (from) => from < line + LINE * mm && from + EDGE * mm > line - LINE * mm
        r.ef = part(xf - EDGE * mm) ? null : edge(a.low, a.from, a.inFrom, xf, W, over); r.et = part(xt) ? null : edge(b.to, b.high, b.inTo, xt, W, over)
        // The width counts only when both ends can be seen. Without quantize the open end always stands beside the line.
        const beside = !v.loop && v.would?.beats === null
        r.wide = part(xf - EDGE * mm) || part(xt) && !beside ? null : b.to - a.from
        // The start of the zone hides behind the line: at most 2 mm away.
        r.hides = Math.abs(a.from - line) <= 2 * mm
        // Where the line is in the loop, from the picture alone: by the left edge, or by the right one when the left one can't be seen.
        if (r.ef !== null) r.pos = (line - a.inFrom) / scale; else if (r.et !== null) r.pos = L.length - (b.inTo - line) / scale
      }
    }
    // The line itself: white from top to bottom, in the same place for ever.
    r.line = rows.filter((p) => { for (let x = Math.floor(line - 1.5); x <= line + 1.5; x++) if (Math.min(p[x * 4], p[x * 4 + 1], p[x * 4 + 2]) > 245) return true }).length === rows.length

    const mark = (x) => Math.abs(x - line) < MARK * mm || xf !== null && (Math.abs(x - xf) < MARK * mm || Math.abs(x - xt) < MARK * mm)
    const jumped = d.last && (d.last.place - v.place > .002 || !d.last.L !== !L); d.fresh = jumped ? 2 : Math.max(0, (d.fresh ?? 0) - 1)
    d.last = { place: v.place, L }
    // The same stretch of track without a loop: the page's own drawing, told that no loop is on. Not for each picture, it costs time.
    if (d.row === undefined || d.fresh || k % 6 === 0) {
      d.draw({ ...v, loop: null, would: undefined, mark: null }, t)
      const plain = read(c, ROWS)
      if (d.row === undefined) d.row = tickRow(c, due(d.player, v.place, line, scale, W), (x) => Math.abs(x - line) < MARK * mm, mm, (y) => y < .2 || y > .8)
      d.draw(v, t)
      // A loop may hide the mark of the cue point, so nobody looks there.
      const cue = line + (v.cue - v.place) * scale
      Object.assign(r, against(rows, plain, W, (x) => Math.abs(x - line) < MARK * mm || Math.abs(x - cue) < MARK * mm, xf, xt, MARK * mm, d, L, v, scale, line))
      if (judge.real && !d.i) again(r, rows, v, W, scale, line, xt, mm)
    }
    if (judge.realOn && !d.i) (judge.real ??= []).push({ place: v.place, rows: rows.map((p) => grey(p, W)) })
    if (d.row) { const e = compare(ticks(read(c, [d.row])[0], W, mm), due(d.player, v.place, line, scale, W), mark, W); r.tick = [e.worst, e.lost, e.extra, e.wrong, e.count] }

    if (d.whole?.width > 20 && d.whole.getBoundingClientRect().width > 20) {
      const w = d.whole, w2 = w.width, u = (s) => s / d.player.track.seconds * w2, now = u(v.place), under = (x) => Math.abs(x - now) <= .8 * mm, wr = read(w, WHOLE_ROWS), z = zones(columns(wr, w2), under)
      r.wn = z.length; r.perWhole = d.player.track.seconds / w2
      // Too small a loop is drawn wider, so that it can be seen. Its right edge may be up to 2 mm from its start.
      if (L && z.length) { const a = u(L.start), b = u(L.start + L.length); r.wf = edge(z[0].low, z[0].from, z[0].inFrom, a, w2, under); const e = edge(z.at(-1).to, z.at(-1).high, z.at(-1).inTo, b, w2, under); r.wt = e !== null && z.at(-1).to > b && z.at(-1).to <= a + 2 * mm ? 0 : e }
      let best = null
      for (let x = 0; x < w2; x++) if (wr.every((p) => Math.min(p[x * 4], p[x * 4 + 1], p[x * 4 + 2]) > 250)) (best ??= []).push(x)
      r.white = best && (best[0] + best.at(-1) + 1) / 2 * r.perWhole
    }
    if (d.meter && d.meter.width > 20) {
      // The beats of the other player: one unbroken stretch of its track too, on the same scale.
      const m = d.meter, mate = judge.decks[1 - d.i].player, mv = mate.view(t), w = m.width, at = w * o.head, s = w / o.seconds / (1 + mv.tempo), want = due(mate, mv.place, at, s, w)
      const words = [...m.parentElement.querySelectorAll('span')].map((e) => { const b = e.getBoundingClientRect(), p = m.getBoundingClientRect(), z = w / p.width; return [(b.left - p.left) * z, (b.right - p.left) * z] })
      const loop = mv.loop, ends = loop ? [at + (loop.start - mv.place) * s, at + (loop.start + loop.length - mv.place) * s] : []
      const away = (x) => Math.abs(x - at) < MARK * mm || words.some(([a, b]) => x > a - 3 && x < b + 3) || ends.some((e) => Math.abs(x - e) < MARK * mm)
      if (!d.meterRow) d.meterRow = tickRow(m, want, away, mm, () => true)
      const e = compare(ticks(read(m, [d.meterRow || .75])[0], w, mm), want, away, w); r.meter = [e.worst, e.lost, e.extra, e.wrong, e.count]
    }
    judge.records.push(r)
  }

  const grey = (d, W) => { const out = new Uint8Array(W); for (let x = 0; x < W; x++) out[x] = light(d[x * 4], d[x * 4 + 1], d[x * 4 + 2]); return out }

  /**
   * Compares a picture with the one of the same stretch without a loop. `right` and `left` of the zone: the mean difference in
   * brightness (0 to 255). `next`: the same difference if the next laps stood on the right, so that we know the test can tell.
   * `inside`: in the zone the colour is different, so only the shape counts, as a correlation from -1 to 1.
   */
  function against(a, b, W, away, xf, xt, m, d, L, v, scale, line) {
    const A = a.map((d) => grey(d, W)), B = b.map((d) => grey(d, W)), out = {}
    const mean = (from, to, other) => { let s = 0, n = 0; for (let x = Math.max(0, Math.ceil(from)); x < Math.min(W, to); x++) { if (away(x)) continue; const y = other ? other(x) : x; if (y < 0 || y >= W) continue; for (let k = 0; k < A.length; k++) s += Math.abs((other ? B[k][x] - B[k][y] : A[k][x] - B[k][x])); n++ } return n > 12 ? s / n / A.length : null }
    if (xf === null) { out.right = mean(0, W); return out }
    out.right = mean(xt + m, W); out.left = mean(0, xf - m)
    if (xt < W) out.next = mean(xt + m, W, (x) => Math.round(xf + (x - xt) % (xt - xf)))
    // The start of a long loop isn't in the picture any more. Then a picture from the start of the lap is remembered.
    const key = L.start + '/' + L.length + '/' + scale
    if (Math.abs(v.place - L.start) < .3 && L.length * scale > W / 2) d.first = { key, place: v.place, B }
    if (xt < W && out.next === null && d.first?.key === key) {
      let s = 0, n = 0
      for (let x = Math.ceil(xt + m); x < W; x++) { const y = Math.round(line + (L.start + (x - xt) / scale - d.first.place) * scale); if (away(x) || away(y) || y < 0 || y >= W) continue; n++; for (let k = 0; k < B.length; k++) s += Math.abs(B[k][x] - d.first.B[k][y]) }
      if (n > 12) out.next = s / n / B.length
    }
    let n = 0, sa = 0, sb = 0, aa = 0, bb = 0, ab = 0
    for (let x = Math.max(0, Math.ceil(xf + m)); x < Math.min(W, xt - m); x++) if (!away(x)) for (let k = 0; k < A.length; k++) { const p = A[k][x], q = B[k][x]; n++; sa += p; sb += q; aa += p * p; bb += q * q; ab += p * q }
    const va = aa / n - (sa / n) ** 2, vb = bb / n - (sb / n) ** 2
    if (n > 20 * A.length && vb > 30) out.inside = va > 0 ? (ab / n - sa / n * sb / n) / Math.sqrt(va * vb) : 0
    return out
  }
  /** The same comparison with real pictures, taken while the track played through this stretch with no loop on. */
  function again(r, rows, v, W, scale, line, xt, mm) {
    let best = null
    for (const p of judge.real) { const move = (v.place - p.place) * scale, off = Math.abs(move - Math.round(move)); if (Math.abs(move) < 40 && (!best || off < best.off)) best = { p, off, move: Math.round(move) } }
    if (!best || best.off > .12 || xt === null) return
    let s = 0, n = 0
    // The part that has been heard can be darker, and the line is somewhere else: look only at what comes.
    for (let x = Math.ceil(Math.max(xt, line) + MARK * mm + 40); x < W; x++) { const y = x + best.move; if (y < line + MARK * mm + 40 || y >= W) continue; n++; for (let k = 0; k < rows.length; k++) s += Math.abs(light(rows[k][x * 4], rows[k][x * 4 + 1], rows[k][x * 4 + 2]) - best.p.rows[k][y]) }
    if (n > 40) r.real = s / n / rows.length
  }

  // The test reads the canvas all the time. With this, the browser keeps the picture where reading is cheap.
  const get = HTMLCanvasElement.prototype.getContext
  HTMLCanvasElement.prototype.getContext = function (kind, options) { return get.call(this, kind, kind === '2d' ? { ...options, willReadFrequently: true } : options) }
}
