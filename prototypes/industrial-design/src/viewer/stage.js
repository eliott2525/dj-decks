// Shows one direction: builds the boxes, gives them materials, light and shade, and lets you touch the controls.
import {
  NeutralToneMapping, Float32BufferAttribute, Box3, BoxGeometry, CanvasTexture, Color, CylinderGeometry, DirectionalLight, Group, HemisphereLight, LinearFilter, LinearMipmapLinearFilter,
  Mesh, MeshBasicMaterial, PCFShadowMap, PerspectiveCamera, PlaneGeometry, PMREMGenerator, Raycaster, Scene, ShadowMaterial, SRGBColorSpace,
  Vector2, Vector3, WebGLRenderer, DoubleSide, BackSide, AdditiveBlending, SphereGeometry,
} from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { palette, STUDIO } from '../kit/finishes.js'
import { drawRound, drawStandIn } from '../kit/standin.js'
import { TURN } from '../kit/face.js'
import { text } from '../kit/text.js'
import { ring4 } from '../kit/solid.js'
import { SIZES } from '../sizes.js'
import { makeMaterial } from './materials.js'

const clamp = (v, a, b) => Math.max(a, Math.min(b, v))
const ease = (t) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2)

/** Views that always show a whole box, or all of them, whatever the shape of the window. */
export const FIT = { setup: 'all', top: 'all', back: 'all', player: 'A', mixer: 'M' }

export class Stage {
  constructor(canvas, { onHover, onChange, small = false } = {}) {
    this.small = small; this.canvas = canvas; this.onHover = onHover; this.onChange = onChange
    const renderer = (this.renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' }))
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, small ? 2 : 2))
    renderer.toneMapping = NeutralToneMapping
    renderer.shadowMap.enabled = true; renderer.shadowMap.type = PCFShadowMap; renderer.shadowMap.autoUpdate = false
    this.scene = new Scene()
    this.camera = new PerspectiveCamera(24, 1, 60, 8000)
    this.orbit = new OrbitControls(this.camera, canvas)
    Object.assign(this.orbit, { enableDamping: true, dampingFactor: 0.09, minDistance: 160, maxDistance: 4200, maxPolarAngle: Math.PI * 0.497, zoomSpeed: 0.8, rotateSpeed: 0.75 })
    this.orbit.addEventListener('change', () => this.draw())
    this.orbit.addEventListener('start', () => { this.tween = null })

    this.sun = new DirectionalLight('#fff6ea', 1.5)
    this.sun.position.set(-520, 1150, -420); this.sun.castShadow = true
    Object.assign(this.sun.shadow, { bias: -0.0004, normalBias: 0.5, radius: 5 }); this.sun.shadow.mapSize.set(small ? 1536 : 3072, small ? 1536 : 3072)
    const c = this.sun.shadow.camera; Object.assign(c, { left: -560, right: 560, top: 420, bottom: -420, near: 300, far: 2400 })
    this.sky = new HemisphereLight('#ffffff', '#c9c9c9', 0.35)
    this.scene.add(this.sun, this.sky)

    this.floor = new Mesh(new PlaneGeometry(6000, 6000).rotateX(-Math.PI / 2), new ShadowMaterial({ opacity: 0.2 }))
    this.floor.receiveShadow = true
    this.scene.add(this.floor)
    this.ground = new Mesh(new PlaneGeometry(1, 1).rotateX(-Math.PI / 2), new MeshBasicMaterial({ transparent: true, depthWrite: false, color: '#000000' }))
    this.ground.position.y = 0.2; this.ground.renderOrder = 1
    this.scene.add(this.ground)

    this.materials = new Map(); this.mood = 'day'; this.moodMix = 0
    this.envs = { day: this.studio(false), club: this.studio(true) }
    this.ray = new Raycaster(); this.dirty = true; this.moving = new Set()
    this.touch()
    this.resize = this.resize.bind(this); new ResizeObserver(this.resize).observe(canvas.parentElement); this.resize()
    this.clock = performance.now()
    const loop = (now) => { this.frame = requestAnimationFrame(loop); this.tick(now) }
    this.frame = requestAnimationFrame(loop)
  }

  /** A dark room with soft lights, seen only in the reflections. The lights fade towards their edges, so flat metal shows a slow change of grey. */
  studio(club) {
    const room = new Scene(), k = club ? 0.04 : 1
    const card = (w, h, color, power, soft = 1.6) => {
      const g = new PlaneGeometry(w, h, 24, 24), uv = g.attributes.uv, c = new Color(color), out = []
      for (let i = 0; i < uv.count; i++) { const e = (t) => Math.max(0, 1 - Math.abs(t * 2 - 1) ** soft), f = power * (e(uv.getX(i)) * e(uv.getY(i))) ** 0.8; out.push(c.r * f, c.g * f, c.b * f) }
      g.setAttribute('color', new Float32BufferAttribute(out, 3))
      return new Mesh(g, new MeshBasicMaterial({ vertexColors: true, side: DoubleSide, transparent: true, blending: AdditiveBlending, depthWrite: false }))
    }
    const shell = new SphereGeometry(4500, 32, 24), p = shell.attributes.position, tone = []
    for (let i = 0; i < p.count; i++) { const up = p.getY(i) / 4500, side = Math.atan2(p.getZ(i), p.getX(i)), walls = 1 + 0.42 * Math.sin(side * 3 + 0.6) * (1 - Math.abs(up)) ** 1.5, v = club ? 0.035 + 0.12 * Math.max(0, up) : (up < 0 ? 0.46 : 0.32 + 0.3 * (1 - up) ** 2) * walls; tone.push(v, v, v * 1.02) }
    shell.setAttribute('color', new Float32BufferAttribute(tone, 3))
    room.add(new Mesh(shell, new MeshBasicMaterial({ vertexColors: true, side: BackSide })))
    for (const l of STUDIO.lights) { const m = card(...l.size, l.color, l.power * 2 * k); m.position.set(...l.at); m.lookAt(...l.to); room.add(m) }
    if (club) for (const [x, color, power] of [[-1700, '#ff3d6e', 5], [1700, '#3d6bff', 6]]) { const m = card(900, 1500, color, power); m.position.set(x, 1100, -900); m.lookAt(0, 0, 0); room.add(m) }
    const gen = new PMREMGenerator(this.renderer), map = gen.fromScene(room, 0.01, 10, 9000, { position: new Vector3(0, 60, 0) }).texture
    gen.dispose()
    return map
  }

  /** Lines on the table that show how large everything is: a club player around player A, and the size of every box. */
  compare(on) {
    if (this.sizes) { this.scene.remove(this.sizes); this.sizes.traverse((o) => o.geometry?.dispose()); this.sizes = null }
    this.comparing = on
    if (on && this.root) {
      const g = (this.sizes = new Group()), ink = new MeshBasicMaterial({ color: this.mood === 'club' ? '#8b8f94' : '#33363a' }), put = (geometry, x, z) => { const m = new Mesh(geometry, ink); m.position.set(x, 0.8, z); g.add(m) }
      const club = SIZES.wheel.cdj3000Box
      for (const b of this.root.children) {
        const box = this.bounds.get(b.name), s = box.getSize(new Vector3()), x = (box.min.x + box.max.x) / 2
        put(text(`${Math.round(s.x)} × ${Math.round(s.z)} × ${Math.round(s.y)} mm`, { size: 9, font: 'hanken' }), x, box.max.z + 26)
        if (b.name !== 'A') continue
        put(ring4(club.width, club.depth, 1.6), x, box.max.z - club.depth / 2)
        put(text(`A big club player: ${club.width} × ${club.depth} × ${club.height} mm`, { size: 9, font: 'hanken' }), x, box.max.z - club.depth - 14)
      }
      this.scene.add(g)
    }
    this.update()
  }

  // ---- building
  show(design, finishId) {
    if (this.root) { this.scene.remove(this.root); this.root.traverse((o) => { if (o.isMesh && !o.userData.shared) o.geometry.dispose() }); for (const m of this.materials.values()) m.dispose() }
    this.design = design; this.materials.clear(); this.controls = new Map(); this.proxies = []; this.screens = []; this.moving.clear(); this.shades = []
    const { boxes, size } = design.build()
    this.size = size
    this.root = new Group()
    const made = new Map(); this.bounds = new Map() // How much room each box takes, measured before anything moves.
    for (const b of boxes) {
      const group = b.copyOf ? this.copy(made.get(b.copyOf)) : b.group
      made.set(b.id, group); group.position.x = b.x; group.name = b.id
      this.root.add(group); group.updateMatrixWorld(true); this.bounds.set(b.id, new Box3().setFromObject(group)); this.wire(group, b.id)
    }
    this.scene.add(this.root)
    this.finish(finishId ?? design.finishes[0].id)
    this.shadeAll()
    this.compare(this.comparing)
    this.update()
  }
  copy(group) { const g = group.clone(true); g.traverse((o) => { if (o.isMesh) o.userData = { ...o.userData, shared: true }; if (o.userData.control) o.userData = { ...o.userData, control: { ...o.userData.control } } }); return g }

  /** Finds the controls of a box and gives each one an invisible simple shape to catch the pointer. */
  wire(group, box) {
    group.updateMatrixWorld(true)
    group.traverse((o) => {
      const c = o.userData.control
      if (!c || o.userData.proxy) return
      const key = `${box}/${c.id}`
      o.userData.key = key; c.box = box; c.turned = 0; c.speed = 0; c.base = o.position.clone()
      this.controls.set(key, o)
      if (c.type === 'screen') this.screens.push(o)
    })
    for (const o of this.controls.values()) {
      const c = o.userData.control
      if (c.box !== box) continue
      const b = new Box3()
      for (const m of o.children) { if (!m.geometry) continue; m.geometry.computeBoundingBox(); b.union(m.geometry.boundingBox) }
      const s = b.getSize(new Vector3()), mid = b.getCenter(new Vector3()), low = Math.max(b.min.y, -1)
      const round = c.type === 'spin' || c.type === 'turn'
      const p = new Mesh(round ? new CylinderGeometry(s.x / 2, s.x / 2, b.max.y - low, 32) : new BoxGeometry(s.x, Math.max(1, b.max.y - low), s.z), new MeshBasicMaterial())
      p.position.set(round ? 0 : mid.x, (b.max.y + low) / 2, round ? 0 : mid.z); p.visible = false; p.userData = { proxy: true, key: o.userData.key }
      o.add(p); this.proxies.push(p)
    }
  }

  finish(id) {
    this.finishId = id
    const table = palette(this.design, id)
    for (const m of this.materials.values()) m.dispose()
    this.materials.clear()
    if (!this.pictures) this.pictures = new Map()
    this.root.traverse((o) => {
      if (!o.isMesh || o.userData.proxy) return
      const role = o.userData.role, spec = table[role]
      if (!spec) { console.warn('No material for', role); return }
      const own = spec.glow || spec.picture ? `${role}@${this.ownerOf(o)}` : role
      const shade = o.userData.shade
      const key = shade ? `${own}#${shade.id}` : own
      if (!this.materials.has(key)) {
        const m = makeMaterial(spec, spec.picture ? this.picture(o) : null)
        if (shade) Object.assign(m.userData.uniforms, { uShade: { value: shade.texture }, uShadeBox: { value: shade.box }, uShadeOn: { value: 1 } })
        this.materials.set(key, m)
      }
      o.material = this.materials.get(key)
      const thin = /^mark|^led|^lamp|screen|gap|dark/.test(role)
      o.castShadow = !thin; o.receiveShadow = !/^led|^lamp|screen/.test(role)
    })
    this.setMood(this.mood, true); this.lamps(); this.update()
  }
  ownerOf(o) { let p = o; while (p && !p.userData.control) p = p.parent; let b = o; while (b.parent && b.parent !== this.root) b = b.parent; return p ? p.userData.key : `${b.name}/still` }

  picture(o) {
    const c = o.parent.userData.control, key = o.parent.userData.key
    if (this.pictures.has(key) && this.pictures.get(key).design === this.design.id) return this.pictures.get(key).texture
    const canvas = document.createElement('canvas'), k = (this.small ? 860 : 1180) / Math.max(c.aw, c.ah)
    canvas.width = Math.round(c.aw * k); canvas.height = Math.round(c.ah * k)
    const texture = new CanvasTexture(canvas); texture.colorSpace = SRGBColorSpace; texture.anisotropy = 8; texture.minFilter = LinearMipmapLinearFilter; texture.magFilter = LinearFilter
    const p = { design: this.design.id, canvas, texture, c }
    this.pictures.set(key, p); this.paint(p, c.box)
    return texture
  }
  state(box) { this.states ??= {}; return (this.states[box] ??= { beat: box === 'B' ? 32.4 : 65.35, playing: false, loop: box === 'B' ? null : [64, 68], tempo: box === 'B' ? 127.0 : 126.4, title: box === 'B' ? 'Second Floor' : 'Night Bus', artist: 'Test track', key: box === 'B' ? '9A' : '8A' }) }
  paint(p, box) {
    const ctx = p.canvas.getContext('2d'), look = this.design.screen, s = this.state(box)
    p.c.round ? drawRound(ctx, p.canvas.width, look, s) : drawStandIn(ctx, p.canvas.width, p.canvas.height, look, s)
    p.texture.needsUpdate = true
  }

  // ---- shade
  /** Draws the soft shade that every control throws on its face, and the one the boxes throw on the table. */
  shadeAll() {
    const seen = new Map()
    this.root.traverse((o) => {
      if (!o.isMesh || !o.parent || o.userData.role !== (o.parent.userData.faceRole ?? 'body') || !o.parent.userData.fit?.length) return
      const face = o.parent, id = face.name
      let shade = seen.get(o.geometry)
      if (!shade) {
        const [cx, cz, w, d] = face.userData.plan, k = Math.min(3, 1280 / Math.max(w, d))
        const canvas = document.createElement('canvas'); canvas.width = Math.round(w * k); canvas.height = Math.round(d * k)
        const texture = new CanvasTexture(canvas)
        shade = { id, canvas, texture, box: [cx, cz, w, d], k, face }
        seen.set(o.geometry, shade); this.shades.push(shade); this.drawShade(shade)
      }
      o.userData.shade = shade
    })
    this.drawGround(); this.finish(this.finishId)
  }
  drawShade({ canvas, texture, box: [cx, cz], k, face }) {
    const ctx = canvas.getContext('2d'), W = canvas.width, H = canvas.height
    ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.fillStyle = '#fff'; ctx.fillRect(0, 0, W, H)
    const far = 4000
    const blob = (f, x, z, grow, blur, dx, dz, dark) => { // Only the shadow lands on the canvas: the shape itself is drawn far outside it.
      ctx.shadowColor = `rgba(0,0,0,${dark})`; ctx.shadowBlur = blur * k; ctx.shadowOffsetX = far + dx * k; ctx.shadowOffsetY = dz * k; ctx.fillStyle = '#000'
      ctx.beginPath()
      const X = (x - cx) * k + W / 2 - far, Z = (z - cz) * k + H / 2
      if (f.r) ctx.arc(X, Z, (f.r + grow) * k, 0, 7)
      else ctx.roundRect(X - (f.sw / 2 + grow) * k, Z - (f.sd / 2 + grow) * k, (f.sw + 2 * grow) * k, (f.sd + 2 * grow) * k, 3 * k)
      ctx.fill()
    }
    for (const f of face.userData.fit) {
      if (!f.high || f.kind === 'port') continue
      const part = face.getObjectByName(f.id), c = part?.userData.control
      const x = part ? part.position.x : f.x, z = part ? part.position.z : f.z
      const s = { r: f.shape === 'round' ? f.r : 0, sw: f.w ?? 0, sd: f.d ?? 0 }
      if (c?.type === 'slide') c.along === 'z' ? (s.sd = f.d - c.travel) : (s.sw = f.w - c.travel)
      const h = Math.min(f.high, 18)
      blob(s, x, z, 0.4, 2 + h * 0.35, 0, 0, 0.55)
      blob(s, x, z, -0.5, 4 + h * 1.6, h * 0.42, h * 0.5, 0.34)
    }
    ctx.shadowColor = 'transparent'; texture.needsUpdate = true
  }
  drawGround() {
    const { w, d } = this.size, W = w + 500, D = d + 500, k = 1024 / W
    const canvas = document.createElement('canvas'); canvas.width = 1024; canvas.height = Math.round(D * k)
    const ctx = canvas.getContext('2d'), far = 4000
    for (const box of this.root.children) {
      const b = this.bounds.get(box.name), s = b.getSize(new Vector3()), m = b.getCenter(new Vector3())
      for (const [blur, dark, dx, dz, grow] of [[14, 0.55, 0, 0, -10], [46, 0.34, 8, 10, -8], [150, 0.2, 26, 30, 0]]) {
        ctx.shadowColor = `rgba(0,0,0,${dark})`; ctx.shadowBlur = blur * k; ctx.shadowOffsetX = far; ctx.shadowOffsetY = 0; ctx.fillStyle = '#000'
        ctx.beginPath(); ctx.roundRect((m.x + dx - s.x / 2 - grow + W / 2) * k - far, (m.z + dz - s.z / 2 - grow + D / 2) * k, (s.x + grow * 2) * k, (s.z + grow * 2) * k, 14 * k); ctx.fill()
      }
    }
    this.ground.material.map?.dispose(); this.ground.material.map = new CanvasTexture(canvas); this.ground.material.needsUpdate = true
    this.ground.material.color.set('#ffffff')
    this.ground.scale.set(W, 1, D)
  }

  // ---- light
  setMood(mood, now) {
    this.mood = mood
    const club = mood === 'club'
    this.scene.environment = this.envs[mood]
    this.scene.environmentIntensity = club ? 1 : 1.0
    this.sun.intensity = club ? 0.05 : 0.7; this.sky.intensity = club ? 0.12 : 0.6
    this.renderer.toneMappingExposure = club ? 1.1 : 1.0
    this.floor.material.opacity = club ? 0.05 : 0.2
    this.ground.material.opacity = club ? 0.9 : 1
    if (!now) { this.lamps(); this.compare(this.comparing) }
    this.update()
  }
  lamps() {
    const club = this.mood === 'club'
    for (const [key, m] of this.materials) {
      const spec = m.userData.spec
      if (spec.picture) { m.emissiveIntensity = club ? 0.75 : 1.15; continue }
      if (!spec.glow) continue
      const owner = this.controls.get(key.split('@')[1]), c = owner?.userData.control
      let on = true
      if (c?.type === 'push') on = c.on
      else if (key.includes('/still')) { // A halo lies in the face, so it belongs to the key with that lamp.
        const role = key.split('@')[0], box = key.split('@')[1].split('/')[0]
        const mine = [...this.controls.values()].find((o) => o.userData.control.box === box && o.userData.control.lamp === role && !o.children.some((x) => x.userData.role === role))
        if (mine) on = mine.userData.control.on
      }
      m.emissiveIntensity = on ? spec.glow[1] * (club ? 1.5 : 1.9) : 0
      m.color.set(spec.color); if (!on) m.color.multiplyScalar(0.75)
    }
    this.draw()
  }

  // ---- touching
  pick(e) {
    const r = this.canvas.getBoundingClientRect()
    this.ray.setFromCamera(new Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1), this.camera)
    const hit = this.ray.intersectObjects(this.proxies, false)[0]
    return hit ? { part: this.controls.get(hit.object.userData.key), point: hit.point } : null
  }
  /** Where the pointer is on the face of a control, in the control's own millimetres. */
  onFace(part, e) {
    const r = this.canvas.getBoundingClientRect()
    this.ray.setFromCamera(new Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1), this.camera)
    const inv = part.parent.matrixWorld.clone().invert(), o = this.ray.ray.origin.clone().applyMatrix4(inv), d = this.ray.ray.direction.clone().transformDirection(inv)
    const t = -o.y / d.y
    return new Vector3(o.x + d.x * t, 0, o.z + d.z * t)
  }
  touch() {
    const el = this.canvas
    // Two fingers on a trackpad scroll the page. Pinching, or full screen, zooms the model.
    el.addEventListener('wheel', (e) => { if (!e.ctrlKey && !document.fullscreenElement) e.stopImmediatePropagation() }, { capture: true, passive: true })
    el.addEventListener('pointerdown', (e) => {
      const hit = this.pick(e)
      this.hover(hit?.part)
      if (!hit || hit.part.userData.control.type === 'screen') return
      e.stopImmediatePropagation(); el.setPointerCapture(e.pointerId)
      const part = hit.part, c = part.userData.control, p = this.onFace(part, e)
      this.held = { part, c, from: p, y: e.clientY, x: e.clientX, value: c.value ?? 0, angle: Math.atan2(p.z - part.position.z, p.x - part.position.x), at: performance.now(), moved: 0 }
      c.held = true; c.speed = 0
      if (c.type === 'push') this.press(part)
      if (c.type === 'spin' && Math.hypot(p.x - part.position.x, p.z - part.position.z) < c.r * 0.84) c.down = true
      this.moving.add(part); this.draw()
    }, { capture: true })
    el.addEventListener('pointermove', (e) => {
      const h = this.held
      if (!h) { if (e.pointerType === 'mouse' && e.buttons === 0) { const hit = this.pick(e); this.hover(hit?.part); el.style.cursor = hit && hit.part.userData.control.type !== 'screen' ? 'pointer' : 'grab' } return }
      e.stopImmediatePropagation()
      const { c, part } = h, p = this.onFace(part, e)
      h.moved += Math.abs(e.clientX - h.x) + Math.abs(e.clientY - h.y)
      if (c.type === 'spin') {
        const a = Math.atan2(p.z - part.position.z, p.x - part.position.x); let step = a - h.angle
        if (step > Math.PI) step -= 2 * Math.PI; if (step < -Math.PI) step += 2 * Math.PI
        const now = performance.now(), dt = Math.max(4, now - h.at) / 1000
        c.turned += step; c.speed = c.speed * 0.6 + (step / dt) * 0.4; h.angle = a; h.at = now
        const s = this.state(c.box); if (part.userData.control.id === 'wheel') s.beat = Math.max(0, s.beat + (step / (2 * Math.PI)) * 3.8)
      }
      if (c.type === 'turn') this.set(part, c.endless ? (c.value ?? 0) + (h.y - e.clientY + (e.clientX - h.x)) / 160 : clamp(c.value + (h.y - e.clientY + (e.clientX - h.x)) / 130, -1, 1))
      if (c.type === 'slide') this.set(part, clamp(h.value + (c.along === 'x' ? p.x - h.from.x : h.from.z - p.z) / c.travel, 0, 1))
      h.x = e.clientX; h.y = e.clientY
      this.draw()
    }, { capture: true })
    const up = (e) => {
      const h = this.held
      if (!h) return
      e.stopImmediatePropagation()
      h.c.held = false; h.c.down = false
      if (h.c.type === 'push') this.release(h.part)
      if (h.c.type === 'spin' && performance.now() - h.at > 80) h.c.speed = 0
      if (h.c.type === 'slide') { for (const s of this.shades) if (`${h.part.parent.name}`.startsWith(s.face.name)) this.drawShade(s) }
      this.moving.add(h.part); this.held = null; this.update()
    }
    el.addEventListener('pointerup', up, { capture: true }); el.addEventListener('pointercancel', up, { capture: true })
    el.addEventListener('pointerleave', (e) => { if (!this.held && e.pointerType === 'mouse') this.hover(null) }) // A finger has no hover: the last help text stays.
  }
  hover(part) {
    if (this.hovered === part) return
    this.hovered = part
    this.onHover?.(part ? { ...part.userData.control, part } : null)
  }
  set(part, value) {
    const c = part.userData.control
    c.value = value
    if (c.type === 'turn') part.rotation.y = -value * TURN
    if (c.type === 'slide') {
      const p = (value - 0.5) * c.travel
      if (c.along === 'x') part.position.x = c.x + p; else part.position.z = c.z - p
      if (c.id === 'tempo') { this.state(c.box).tempo = (c.box === 'B' ? 127 : 126) * (1 + (c.along === 'x' ? 1 : -1) * (value - 0.5) * 0.16); this.repaint(c.box) }
    }
    this.moving.add(part)
    this.onChange?.(c)
  }
  press(part) {
    const c = part.userData.control, s = this.state(c.box), box = [...this.controls.values()].filter((o) => o.userData.control.box === c.box).map((o) => o.userData.control), other = (id) => box.find((o) => o.id === id) ?? {}
    if (c.latch) c.on = !c.on
    if (c.id === 'play') { s.playing = !s.playing; c.on = s.playing; other('cue').on = !s.playing }
    if (c.id === 'cue') { s.playing = false; s.beat = 64; c.on = true; other('play').on = false }
    if (c.id === 'loop-in') { if (s.loop) { const l = s.loop[1] - s.loop[0]; if (l > 1) s.loop = [s.loop[0], s.loop[0] + l / 2] } else s.from = Math.round(s.beat) }
    if (c.id === 'loop-out') { if (s.loop) { const l = s.loop[1] - s.loop[0]; if (l < 32) s.loop = [s.loop[0], s.loop[0] + l * 2] } else if (s.from !== undefined && s.beat > s.from) s.loop = [s.from, Math.max(s.from + 1, Math.round(s.beat))] }
    if (c.id === 'loop-auto' || c.id === 'loop-size') s.loop = s.loop ? null : [Math.round(s.beat), Math.round(s.beat) + 4]
    if (c.id === 'loop-exit') { s.loop = null; s.from = undefined }
    if (c.id === 'jump-back') s.beat = Math.max(0, s.beat - 4)
    if (c.id === 'jump-forward') s.beat += 4
    for (const id of ['loop-auto', 'loop-in', 'loop-out', 'loop-size']) if (other(id).id) other(id).on = !!s.loop
    this.repaint(c.box); this.lamps(); this.onChange?.(c)
  }
  release() {}
  repaint(box) { for (const [key, p] of this.pictures) if (p.c.box === box && p.design === this.design.id && key.startsWith(`${box}/`)) this.paint(p, box) }

  // ---- camera
  /** Looks at a point from a direction. `turn` and `tilt` in degrees, `width` is how many mm must fit across. */
  look({ at = [0, 0, 0], turn = 0, tilt = 40, width = 1000, depth = 0, fov = 24, fit = false }, seconds = 0.9) {
    const a = (turn * Math.PI) / 180, b = (tilt * Math.PI) / 180, aspect = this.camera.aspect, half = Math.tan((fov * Math.PI) / 360)
    let distance = Math.max(width / 2 / (half * aspect), depth / 2 / half), target = new Vector3(...at)
    if (fit) [target, distance] = this.around(a, b, half, aspect, fit)
    const dir = new Vector3(Math.sin(a) * Math.cos(b), Math.sin(b), Math.cos(a) * Math.cos(b)), to = target.clone().addScaledVector(dir, distance)
    this.last = { at, turn, tilt, width, depth, fov, fit }
    this.camera.fov = fov; this.camera.updateProjectionMatrix()
    if (!seconds || matchMedia('(prefers-reduced-motion: reduce)').matches) { this.camera.position.copy(to); this.orbit.target.copy(target); this.orbit.update(); this.tween = null; return this.draw() }
    const s0 = this.camera.position.clone().sub(this.orbit.target), s1 = to.clone().sub(target)
    this.tween = { t: 0, seconds, a: { target: this.orbit.target.clone(), dir: s0.clone().normalize(), r: s0.length() }, b: { target, dir: s1.clone().normalize(), r: s1.length() } }
  }
  /** The nearest place from which the boxes are in the picture, seen from a direction. `which`: 'all', or the id of one box. Leaves some room at the bottom for the help text. */
  around(turn, tilt, half, aspect, which) {
    const all = new Box3(); for (const [id, b] of this.bounds) if (which === 'all' || which === id) all.union(b)
    if (this.comparing) { const front = this.bounds.get('A').max.z; all.max.z += 40; all.min.z = Math.min(all.min.z, front - SIZES.wheel.cdj3000Box.depth - 26) }
    const back = new Vector3(Math.sin(turn) * Math.cos(tilt), Math.sin(tilt), Math.cos(turn) * Math.cos(tilt)), right = new Vector3(Math.cos(turn), 0, -Math.sin(turn)), up = new Vector3().crossVectors(back, right)
    const height = this.canvas.clientHeight || 600, corners = [], target = all.getCenter(new Vector3()), low = this.margin?.bottom ?? 20, high = this.margin?.top ?? 10
    for (const x of [all.min.x, all.max.x]) for (const y of [all.min.y, all.max.y]) for (const z of [all.min.z, all.max.z]) corners.push(new Vector3(x, y, z))
    const X = 0.95, top = 1 - (2 * high) / height, bottom = -1 + (2 * low) / height
    let near = 100, far = 9000
    const spread = (d) => { let l = 9, r = -9, t = -9, b = 9; for (const c of corners) { const v = c.clone().sub(target), z = d - v.dot(back), x = v.dot(right) / (z * half * aspect), y = v.dot(up) / (z * half); l = Math.min(l, x); r = Math.max(r, x); t = Math.max(t, y); b = Math.min(b, y) } return { l, r, t, b } }
    for (let round = 0; round < 4; round++) {
      near = 100; far = 9000
      for (let i = 0; i < 26; i++) { const mid = (near + far) / 2, s = spread(mid); if (s.l > 0.98 || s.r - s.l > 2 * X || s.t - s.b > top - bottom || s.t > 3) near = mid; else far = mid }
      const s = spread(far) // Slide the target until the boxes sit in the middle of the free area.
      target.addScaledVector(right, ((s.l + s.r) / 2) * far * half * aspect).addScaledVector(up, ((s.t + s.b) / 2 - (top + bottom) / 2) * far * half)
    }
    return [target, far]
  }
  zoom(factor) { const d = this.camera.position.clone().sub(this.orbit.target); this.tween = { t: 0, seconds: 0.35, a: { target: this.orbit.target.clone(), dir: d.clone().normalize(), r: d.length() }, b: { target: this.orbit.target.clone(), dir: d.clone().normalize(), r: clamp(d.length() * factor, this.orbit.minDistance, this.orbit.maxDistance) } } }
  resize() {
    const { clientWidth: w, clientHeight: h } = this.canvas.parentElement
    if (!w || !h) return
    this.renderer.setSize(w, h, false); this.camera.aspect = w / h; this.camera.updateProjectionMatrix()
    if (this.last) this.look(this.last, 0)
    this.draw()
  }

  // ---- time
  draw() { this.dirty = true }
  update() { this.renderer.shadowMap.needsUpdate = true; this.dirty = true }
  tick(now) {
    const dt = Math.min(0.05, (now - this.clock) / 1000); this.clock = now
    if (this.paused || !this.root) return
    if (this.tween) {
      const w = this.tween; w.t = Math.min(1, w.t + dt / w.seconds); const k = ease(w.t)
      this.orbit.target.lerpVectors(w.a.target, w.b.target, k)
      const dir = w.a.dir.clone().lerp(w.b.dir, k).normalize(), r = w.a.r * (w.b.r / w.a.r) ** k
      this.camera.position.copy(this.orbit.target).addScaledVector(dir, r)
      if (w.t >= 1) this.tween = null
      this.dirty = true
    }
    this.orbit.update()
    for (const part of this.moving) {
      const c = part.userData.control
      if (c.type === 'push') {
        const goal = c.held ? -c.travel : 0, y = part.position.y - c.y; const next = y + (goal - y) * Math.min(1, dt * (c.held ? 60 : 26))
        part.position.y = c.y + next; if (Math.abs(goal - next) < 0.01 && !c.held) { part.position.y = c.y; this.moving.delete(part) }
      } else if (c.type === 'spin') {
        const playing = c.motor && this.state(c.box).playing
        if (!c.held) { const rest = playing ? 3.49 : 0; c.speed += (rest - c.speed) * Math.min(1, dt * (playing ? 3 : 1.1)); c.turned += c.speed * dt }
        part.rotation.y = -c.turned
        const y = c.down ? -c.press : 0; part.position.y += (c.y + y - part.position.y) * Math.min(1, dt * 30)
        if (!c.held && !playing && Math.abs(c.speed) < 0.02 && Math.abs(part.position.y - c.y) < 0.01) { c.speed = 0; this.moving.delete(part) }
      } else if (!c.held) this.moving.delete(part)
      c.type === 'spin' ? this.draw() : this.update() // A round wheel that turns keeps the same shadow.
    }
    for (const box of Object.keys(this.states ?? {})) {
      const s = this.states[box]
      if (!s.playing) continue
      s.beat += (dt * s.tempo) / 60; if (s.loop && s.beat > s.loop[1]) s.beat -= s.loop[1] - s.loop[0]
      if ((s.wait = (s.wait ?? 0) + dt) > 1 / 30) { s.wait = 0; this.repaint(box); this.dirty = true }
      const wheel = this.controls.get(`${box}/wheel`); if (wheel?.userData.control.motor) this.moving.add(wheel)
    }
    if (this.dirty) { this.dirty = false; this.renderer.render(this.scene, this.camera); this.drawn = (this.drawn ?? 0) + 1 }
  }
}
