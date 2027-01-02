// Orthographic triangle renderer for the offline viewer. Works in embedded
// windows without WebGL. The depth buffer doubles as a picking buffer.
export function createViewer(canvas, parts, state, pick) {
  const ctx = canvas.getContext('2d')
  canvas.dataset.renderer = 'cpu'
  const decode = (s) => Uint8Array.from(atob(s), (c) => c.charCodeAt(0)).buffer
  for (const p of parts) {
    p.v = Float32Array.from(new Int16Array(decode(p.xyz)), (n) => n / 200)
    p.t = new Uint16Array(decode(p.tri))
    p.screen = new Float32Array(p.v.length)
  }
  let yaw = 0.3,
    elevation = 0.25,
    zoom = 1,
    angle = 0,
    depth,
    keys,
    data,
    img,
    width,
    height,
    last
  const side = Math.min(2, Math.max(1.5, devicePixelRatio))
  function fit(reset = false, under) {
    if (canvas.hidden) return
    const { solo, amount, selected } = state()
    if (reset) {
      zoom = 1
      yaw = 0.3
      const underside = under ?? (solo && ['02', '03', '05'].includes(selected.id))
      elevation = (underside ? -1 : 1) * (solo ? 0.55 : 0.8 - 0.61 * amount)
    }
    const w = Math.round(canvas.clientWidth * side),
      h = Math.round(canvas.clientHeight * side)
    if (!w || !h) return
    if (width !== w || height !== h) {
      width = canvas.width = w
      height = canvas.height = h
      img = ctx.createImageData(w, h)
      data = new Uint32Array(img.data.buffer)
      depth = new Float32Array(w * h)
      keys = new Int8Array(w * h)
    }
    draw()
  }

  function triangle(v, a, b, c, r, g, blue, id, metal, dim) {
    const x = v[a],
      y = v[a + 1],
      z = v[a + 2]
    const dx = v[b] - x,
      dy = v[b + 1] - y,
      dz = v[b + 2] - z
    const ex = v[c] - x,
      ey = v[c + 1] - y,
      ez = v[c + 2] - z
    const det = dx * ey - dy * ex
    if (det >= -1e-6) return
    const left = Math.max(0, Math.ceil(Math.min(x, x + dx, x + ex)))
    const right = Math.min(width - 1, Math.floor(Math.max(x, x + dx, x + ex)))
    const top = Math.max(0, Math.ceil(Math.min(y, y + dy, y + ey)))
    const bottom = Math.min(height - 1, Math.floor(Math.max(y, y + dy, y + ey)))
    if (left > right || top > bottom) return
    const nx = dy * ez - dz * ey,
      ny = dz * ex - dx * ez
    const m = 1 / Math.sqrt(nx * nx + ny * ny + det * det)
    const light = Math.max(0, (nx * 0.4 + ny * 0.75 - det * 0.52) * m)
    const shine = metal ? 40 * Math.pow(Math.max(0, (nx * 0.24 + ny * 0.45 - det * 0.86) * m), 16) : 0
    const k = 0.58 + 0.5 * light + 0.07 * Math.max(0, -nx * m)
    const color = dim
      ? 0xffe6dcd5
      : 0xff000000 |
        Math.min(255, r * k + shine) |
        (Math.min(255, g * k + shine) << 8) |
        (Math.min(255, blue * k + shine) << 16)
    const du = ey / det,
      dv = -dy / det
    for (let cy = top; cy <= bottom; cy++) {
      let u = du * (left - x) - (ex * (cy - y)) / det
      let v = dv * (left - x) + (dx * (cy - y)) / det
      let index = cy * width + left
      for (let cx = left; cx <= right; cx++, index++, u += du, v += dv) {
        if (u < -0.00001 || v < -0.00001 || u + v > 1.00001) continue
        const d = z + u * dz + v * ez + (dim ? -1000 : 0)
        if (d > depth[index]) {
          depth[index] = d
          data[index] = color
          keys[index] = id
        }
      }
    }
  }

  function draw() {
    if (canvas.hidden || !width) return
    const { amount, solo, selected, movement, turning } = state()
    document.getElementById('flip').textContent = elevation < 0 ? 'Dessus' : 'Dessous'
    const se = Math.sin(elevation),
      ce = Math.cos(elevation)
    let size = Math.max((232 * height) / width, 193 + amount * 171),
      tx = 0,
      ty = 0,
      tz = -15
    if (solo) {
      const [x, y, z, X, Y, Z] = selected.box
      tx = (x + X) / 2
      ty = (y + Y) / 2
      tz = (z + Z) / 2
      size = Math.max(12, Math.hypot(X - x, Y - y, Z - z) * 0.92) * Math.max(1, height / width)
    }
    const scale = (zoom * height) / size
    keys.fill(-1)
    depth.fill(-Infinity)
    data.fill(0)
    for (let id = 0; id < parts.length; id++) {
      const p = parts[id]
      if (solo && selected !== p) continue
      const { v, t, screen: s } = p,
        rot = yaw + (p.rot ? angle : 0)
      const cs = Math.cos(rot),
        sn = Math.sin(rot)
      for (let i = 0; i < v.length; i += 3) {
        const x = v[i] - tx + (solo ? 0 : p.offset * amount),
          y = v[i + 1] - ty,
          z = v[i + 2] - tz + (solo ? 0 : p.explode * amount)
        const away = sn * x + cs * y
        s[i] = width / 2 + scale * (cs * x - sn * y)
        s[i + 1] = height / 2 - scale * (ce * z + se * away)
        s[i + 2] = se * z - ce * away
      }
      const col = parseInt(movement ? (p.rot ? 'd07524' : '427598') : p.color, 16)
      const dim = selected && p !== selected
      for (let i = 0; i < t.length; i += 3) {
        triangle(
          s,
          t[i] * 3,
          t[i + 1] * 3,
          t[i + 2] * 3,
          col >> 16,
          (col >> 8) & 255,
          col & 255,
          id,
          !p.file,
          dim,
        )
      }
    }
    // A very fine contact line separates neighbouring solids and sharp ledges.
    for (let j = width + 1; j < keys.length; j++) {
      if (keys[j] === -1) continue
      if (
        keys[j] !== keys[j - 1] ||
        keys[j] !== keys[j - width] ||
        Math.abs(depth[j] - depth[j - width]) > 3 ||
        Math.abs(depth[j] - depth[j - 1]) > 3
      ) {
        data[j] = (((data[j] >>> 1) & 0x7f7f7f7f) + ((data[j] >>> 2) & 0x3f3f3f3f)) | 0xff000000
      }
    }
    ctx.putImageData(img, 0, 0)
    // An on-screen azimuth indicator, only while the demonstration is running.
    delete canvas.dataset.marker
    if (turning && (!selected || ['01', '02'].includes(selected.id))) {
      const theta = yaw + angle - Math.PI / 2
      const mark = selected || parts[0]
      const radius = mark.id === '02' ? 83 : 62
      const face = mark.id === '02' && elevation < 0 ? 1.6 : mark.box[elevation >= 0 ? 5 : 2]
      const surface = face + (solo ? 0 : mark.explode * amount) - tz
      const x = width / 2 + scale * radius * Math.cos(theta)
      const y = height / 2 - scale * (ce * surface + se * radius * Math.sin(theta))
      if (keys[Math.round(y) * width + Math.round(x)] === parts.indexOf(mark)) {
        canvas.dataset.marker = mark.id
        ctx.save()
        ctx.fillStyle = '#ff632e'
        ctx.strokeStyle = '#ffffff'
        ctx.lineWidth = side
        ctx.beginPath()
        ctx.ellipse(x, y, scale * 4, scale * 4 * Math.abs(se), 0, 0, Math.PI * 2)
        ctx.fill()
        ctx.stroke()
        ctx.restore()
      }
    }
    if (
      !solo &&
      !turning &&
      !selected &&
      zoom === 1 &&
      amount > 0.95 &&
      yaw === 0.3 &&
      Math.abs(elevation - 0.19) < 0.001
    ) {
      // Anchor every callout to an actual visible pixel of the corresponding part.
      ctx.save()
      ctx.font = '600 ' + Math.round(side * 11) + 'px system-ui, sans-serif'
      ctx.textBaseline = 'middle'
      for (const [id, title, right] of [
        ['01', 'Alu'],
        ['02', 'Roue'],
        ['11', 'Cuivre'],
        ['03', 'Socle'],
        ['04b', 'Roulement'],
        ['06', 'Aimant'],
        ['09', 'Support'],
        ['12', 'Tactile'],
        ['13', 'Feutre', true],
        ['18', 'Ressort', true],
        ['17', 'Frein', true],
        ['05', 'Flasque', true],
        ['08', 'Capteur', true],
      ]) {
        let px = right ? 0 : width,
          py
        const n = parts.findIndex((p) => p.id === id)
        for (let y = 0; y < height; y += 2)
          for (let x = right ? width - 1 : 0; right ? x > px : x < px; right ? x-- : x++) {
            if (keys[y * width + x] === n) {
              px = x
              py = y
              break
            }
          }
        if (py == null) continue
        const label = (id === '04b' ? '04' : id) + (width / side >= 580 ? '  ' + title : '')
        const end = right ? width - side * 14 : side * 14
        const tick = end + (right ? -1 : 1) * (ctx.measureText(label).width + side * 6)
        if (right ? tick <= px + 8 : tick >= px - 8) continue
        ctx.textAlign = right ? 'right' : 'left'
        ctx.fillStyle = '#445870'
        ctx.fillText(label, end, py)
        ctx.beginPath()
        ctx.moveTo(tick, py)
        ctx.lineTo(px, py)
        ctx.strokeStyle = '#879aad'
        ctx.lineWidth = side * 0.85
        ctx.stroke()
        ctx.beginPath()
        ctx.arc(px, py, side * 2, 0, Math.PI * 2)
        ctx.fill()
      }
      ctx.restore()
    }
  }
  let drag, request
  function redraw() {
    if (!request)
      request = requestAnimationFrame(() => {
        request = 0
        draw()
      })
  }
  function magnify(ratio) {
    zoom = Math.min(9, Math.max(0.4, zoom * ratio))
    redraw()
  }
  canvas.onpointerdown = (e) => {
    canvas.setPointerCapture(e.pointerId)
    drag = { x: e.clientX, y: e.clientY, yaw, elevation }
  }
  canvas.onpointermove = (e) => {
    if (!drag) return
    const dx = e.clientX - drag.x,
      dy = e.clientY - drag.y
    if (Math.hypot(dx, dy) < 4) return
    yaw = drag.yaw + dx * 0.012
    elevation = Math.max(-1.57, Math.min(1.57, drag.elevation + dy * 0.01))
    redraw()
  }
  canvas.onpointerup = (e) => {
    if (drag && Math.hypot(e.clientX - drag.x, e.clientY - drag.y) < 4) {
      const rect = canvas.getBoundingClientRect()
      const i = Math.floor((e.clientX - rect.x) * side) + width * Math.floor((e.clientY - rect.y) * side)
      pick(parts[keys[i]])
    }
    drag = null
  }
  canvas.onpointercancel = () => (drag = null)
  canvas.onwheel = (e) => {
    if (e.ctrlKey || e.metaKey) {
      e.preventDefault()
      magnify(Math.exp(-e.deltaY * 0.01))
    }
  }
  let spinFrame, savedCamera
  function animate(t) {
    if (!state().turning) return
    if (last) angle -= Math.min(0.028, (t - last) * 0.00072)
    last = t
    draw()
    spinFrame = requestAnimationFrame(animate)
  }
  new ResizeObserver(() => fit()).observe(canvas)
  return {
    fit,
    saveCamera: () => {
      savedCamera = { yaw, elevation, zoom }
    },
    restoreCamera: () => {
      if (savedCamera) ({ yaw, elevation, zoom } = savedCamera)
    },
    flip: () => fit(true, elevation >= 0),
    update: fit,
    zoom: magnify,
    play: () => {
      last = 0
      cancelAnimationFrame(spinFrame)
      spinFrame = requestAnimationFrame(animate)
    },
  }
}
