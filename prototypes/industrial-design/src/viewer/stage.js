// Shows one direction: builds the boxes, gives them materials, light and shade, and lets you touch the controls.
import {
  NeutralToneMapping, Float32BufferAttribute, Box3, BoxGeometry, CanvasTexture, Color, CylinderGeometry, DirectionalLight, Group, HemisphereLight, LinearFilter, LinearMipmapLinearFilter,
  Mesh, MeshBasicMaterial, NoColorSpace, PCFShadowMap, PerspectiveCamera, PlaneGeometry, PMREMGenerator, Raycaster, Scene, ShadowMaterial, SRGBColorSpace,
  Vector2, Vector3, WebGLRenderer, DoubleSide, BackSide, AdditiveBlending, SphereGeometry,
} from 'three'
import { OrbitControls } from 'three/addons/controls/OrbitControls.js'
import { palette, STUDIO } from '../kit/finishes.js'
import { around, towards } from '../kit/frame.js'
import { drawRound, drawStandIn, starting } from '../kit/standin.js'
import * as strip from '../kit/strip.js'
import { card, hand, HAND, handOutline } from '../kit/beside.js'
import { TURN } from '../kit/face.js'
import { text } from '../kit/text.js'
import { ring4 } from '../kit/solid.js'
import { SIZES } from '../sizes.js'
import { makeMaterial } from './materials.js'
import { arrange, bend, capture, joints, place, within } from './moves.js'

const clamp = (v, a, b) => Math.max(a, Math.min(b, v))
/** One click of a knob without an end, as a part of its value: 24 clicks make a full turn. */
const CLICK = (2 * Math.PI) / 24 / TURN
/** A finger that moves less than this many pixels is a tap. */
const TAP = 6
/** What belongs to one model. With `keep`, a model that was shown once waits here for the next time. */
const MODEL = ['design', 'finishId', 'root', 'size', 'bounds', 'materials', 'controls', 'proxies', 'screens', 'shades', 'lids', 'walls', 'covers', 'joints', 'soil']
const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches
const ease = (t) => (t < 0.5 ? 4 * t ** 3 : 1 - (-2 * t + 2) ** 3 / 2)

export class Stage {
  /** `keep`: models stay in memory, one grows into the next, and the page scrolls when a finger moves up or down beside the boxes. */
  constructor(canvas, { onHover, onChange, onTurn, small = false, keep = false } = {}) {
    this.small = small; this.keep = keep; this.models = new Map(); this.openness = 0; this.onTurn = onTurn; this.canvas = canvas; this.onHover = onHover; this.onChange = onChange
    const renderer = (this.renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: 'high-performance' }))
    renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, small ? 2 : 2))
    renderer.toneMapping = NeutralToneMapping
    renderer.shadowMap.enabled = true; renderer.shadowMap.type = PCFShadowMap; renderer.shadowMap.autoUpdate = false
    this.scene = new Scene()
    this.camera = new PerspectiveCamera(24, 1, 60, 8000)
    this.orbit = new OrbitControls(this.camera, canvas)
    Object.assign(this.orbit, { enableDamping: true, dampingFactor: 0.09, minDistance: 160, maxDistance: 4200, maxPolarAngle: Math.PI * 0.497, zoomSpeed: 0.8, rotateSpeed: 0.75 })
    this.orbit.addEventListener('change', () => this.draw())
    this.orbit.addEventListener('start', () => { this.tween = null; this.from = this.camera.position.clone() })
    this.orbit.addEventListener('end', () => { if (this.from && this.camera.position.distanceTo(this.from) > 4) { this.free = true; this.onTurn?.() } })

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
    this.resize = this.resize.bind(this); new ResizeObserver(() => this.resize()).observe(canvas.parentElement); this.resize()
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

  // ---- things that show the scale
  /** Lays a bank card and a hand on the table, left of player A. */
  beside(on) { this.besideOn = !!on; this.layScale(); this.update() }
  /** Lays the hand on the wheel of player A. While it is there, it is not on the table. */
  handOnWheel(on) { this.handOn = !!on; this.layScale(); this.update() }
  layScale() {
    if (this.scale) { this.scene.remove(this.scale); this.scale.traverse((o) => { if (o.isMesh) { o.geometry.dispose(); if (!o.userData.role) { o.material.map.dispose(); o.material.dispose() } else if (o.material.userData.scale) o.material.dispose() } }); this.scale = this.scaleBox = this.spot = null }
    const a = this.bounds?.get('A'), wheel = this.controls?.get('A/wheel')
    if (!this.root || !a || !(this.besideOn || this.handOn)) return
    const g = (this.scale = new Group()), table = new Group(); g.add(table)
    if (this.besideOn) {
      const x = a.min.x - 92, outlines = [] // The hand is 52 wide on its right side: 40 mm stay free.
      if (!this.handOn) { const h = hand(); h.position.set(x, 0.3, a.max.z - HAND.length / 2); table.add(h); outlines.push([handOutline(), h.position, HAND.board]) }
      const c = card(); c.position.set(x - 14, 0.3, a.max.z - (this.handOn ? 27 : HAND.length + 54)); table.add(c)
      outlines.push([[[-42.8, -27], [42.8, -27], [42.8, 27], [-42.8, 27]], c.position, 1])
      this.scaleBox = new Box3().setFromObject(table)
      table.add(this.softShade(outlines, this.scaleBox))
    }
    if (this.handOn && wheel) { // Square to the sheet, one hair above the highest part of the wheel, with the fingers over its middle.
      const h = hand(), spot = (this.spot = new Group()), c = wheel.userData.control; let top = 0
      for (const m of wheel.children) if (m.isMesh && !m.userData.proxy) { m.geometry.computeBoundingBox(); top = Math.max(top, m.geometry.boundingBox.max.y + m.position.y) }
      h.position.set(0, top + 0.3, HAND.length * 0.27); spot.add(h)
      const shade = this.softShade([[handOutline(), h.position, 5]], new Box3().setFromObject(h), { x: 0, z: 0, r: c.r - 2 }); shade.position.y = h.position.y - 0.15; spot.add(shade)
      g.add(spot); this.follow()
    }
    this.scene.add(g); this.paintScale()
  }
  /** Puts the hand where the wheel of player A is now, also while the wheel grows or its sheet moves. */
  follow() {
    const wheel = this.spot && this.controls.get('A/wheel')
    if (!wheel) return
    wheel.parent.updateWorldMatrix(true, false)
    this.spot.position.set(wheel.position.x, wheel.userData.control.y, wheel.position.z).applyMatrix4(wheel.parent.matrixWorld); wheel.parent.getWorldQuaternion(this.spot.quaternion)
  }
  /** The soft shade under the things on the table: only the shadow of each outline, drawn from far outside the canvas. `round`: a circle that it must not leave. */
  softShade(outlines, box, round) {
    const s = box.getSize(new Vector3()), m = box.getCenter(new Vector3()), w = s.x + 120, d = s.z + 120, k = 2, far = 4000, canvas = document.createElement('canvas'), ctx = canvas.getContext('2d')
    canvas.width = Math.round(w * k); canvas.height = Math.round(d * k); ctx.fillStyle = '#000'; ctx.shadowOffsetX = far
    if (round) { ctx.beginPath(); ctx.arc((round.x - m.x + w / 2) * k, (round.z - m.z + d / 2) * k, round.r * k, 0, 7); ctx.clip() } // Only on the wheel.
    for (const [outline, at, high] of outlines) for (const [blur, dark, dx, dz] of [[1.5 + high, 0.5, 0.3 * high, 0.4 * high], [4 + 4 * high, 0.26, 1.2 * high, 1.5 * high]]) {
      ctx.shadowBlur = blur * k; ctx.shadowColor = `rgba(0,0,0,${dark})`; ctx.beginPath()
      for (const [x, z] of outline) ctx.lineTo((x + at.x + dx - m.x + w / 2) * k - far, (z + at.z + dz - m.z + d / 2) * k)
      ctx.fill()
    }
    const shade = new Mesh(new PlaneGeometry(w, d).rotateX(-Math.PI / 2), new MeshBasicMaterial({ map: new CanvasTexture(canvas), transparent: true, depthWrite: false }))
    shade.position.set(m.x, 0.25, m.z); shade.renderOrder = 2
    return shade
  }
  /** Gives the card and the hand their colours. They belong to no control, so nothing can be pressed on them. */
  paintScale() {
    if (!this.scale || !this.design) return
    const table = palette(this.design, this.finishId)
    this.scale.traverse((o) => {
      if (!o.isMesh || !o.userData.role) return
      if (o.material.userData.scale) o.material.dispose()
      o.material = makeMaterial(table[o.userData.role]); o.material.userData.scale = true
      o.castShadow = o.receiveShadow = this.handOn && o.userData.role === 'hand'
    })
  }

  // ---- building
  show(design, finishId) {
    if (this.keep) return this.change(design, finishId)
    if (this.root) { this.scene.remove(this.root); this.root.traverse((o) => { if (o.isMesh && !o.userData.shared) o.geometry.dispose() }); for (const m of this.materials.values()) m.dispose() }
    this.materials.clear(); this.moving.clear(); this.assemble(design)
    this.scene.add(this.root)
    if (this.live) this.wake()
    this.finish(finishId ?? design.finishes[0].id)
    this.shadeAll()
    this.compare(this.comparing); this.layScale()
    this.update()
  }
  assemble(design) {
    this.design = design; this.controls = new Map(); this.proxies = []; this.screens = []; this.shades = []
    const { boxes, size } = design.build()
    this.size = size
    this.root = new Group()
    const made = new Map(); this.bounds = new Map() // How much room each box takes, measured before anything moves.
    for (const b of boxes) {
      const group = b.copyOf ? this.copy(made.get(b.copyOf)) : b.group
      made.set(b.id, group); group.position.x = b.x; group.name = b.id
      this.root.add(group); group.updateMatrixWorld(true); this.bounds.set(b.id, new Box3().setFromObject(group)); this.wire(group, b.id)
    }
  }

  // ---- keeping models, and changing from one to the next
  get model() { return Object.fromEntries(MODEL.map((k) => [k, this[k]])) }
  /** Builds a model that isn't on the stage yet. */
  build(design, finishId) {
    this.materials = new Map(); this.assemble(design)
    this.lids = []; this.walls = []; this.covers = []
    for (const box of this.root.children) {
      this.lids.push(...arrange(box))
      // Simple shapes in place of the sheets and the walls, so you can't point at a part through them.
      for (const o of [...box.children.filter((x) => x.name !== 'rest'), ...box.getObjectByName('rest').children.filter((x) => /^(wall|side)-/.test(x.name))]) {
        const face = o.children.find((x) => x.userData.plan), plate = face ? face.children.find((x) => x.userData.role === face.userData.faceRole) : o, b = within(plate), s = b.getSize(new Vector3())
        const m = new Mesh(new BoxGeometry(s.x, s.y, s.z), new MeshBasicMaterial()); b.getCenter(m.position); m.visible = false; m.userData = { proxy: true }
        plate.add(m); this.walls.push(m)
        if (o.name.startsWith('lid-')) { // While a box grows, the keys move to new places. This plain metal hides their holes until they are there.
          const [x, z, w, d] = face.userData.plan, cover = new Mesh(new PlaneGeometry(w - 14, d - 14).rotateX(-Math.PI / 2).translate(x, -0.15, z), plate.material)
          cover.userData.role = plate.userData.role; cover.userData.cover = true; face.add(cover)
          this.covers.push([cover, true], ...face.children.filter((x) => x.userData.role === 'gap').map((x) => [x, false]))
        }
      }
    }
    this.joints = joints(this)
    this.finishId = finishId; this.shadeAll() // This also gives every part its material.
  }
  /** Gets a model ready while nothing else happens. The first picture sends its shapes to the graphics chip. */
  prepare(design) {
    if (this.models.has(design.id) || this.design === design) return
    const now = this.model, { renderer } = this, above = new PerspectiveCamera(50, 1, 60, 8000)
    this.build(design, this.finishId); this.models.set(design.id, this.model)
    above.position.set(0, 1600, 1); above.lookAt(0, 0, 0)
    this.scene.remove(now.root); this.scene.add(this.root)
    renderer.setScissorTest(true); renderer.setScissor(0, 0, 1, 1); renderer.render(this.scene, above); renderer.setScissorTest(false)
    this.scene.remove(this.root); this.scene.add(now.root); Object.assign(this, now); this.lay(); this.update() // The shadows of now, not those of the new model.
    renderer.render(this.scene, this.camera)
  }
  /** Shows another model, and lets the old one grow into it. The camera, the tracks and every knob stay where they are. */
  change(design, finishId = this.finishId ?? design.finishes[0].id) {
    if (this.design === design && this.root) return this.finishId === finishId || this.finish(finishId)
    const old = this.root && this.model, from = old && !calm() && !this.paused ? this.now() : null, ready = this.models.get(design.id)
    if (old) { this.models.set(old.design.id, old); this.mark(null); this.scene.remove(old.root); this.moving.clear(); if (this.held) this.held.c.held = this.held.c.down = false; this.held = this.tap = null }
    ready ? Object.assign(this, ready) : this.build(design, finishId)
    this.scene.add(this.root); this.wake()
    if (old) this.carry(old.controls)
    this.finishId === finishId ? this.setMood(this.mood, true) : this.finish(finishId)
    this.lay(); this.lamps(); this.setLids(); this.layScale(); this.joints = joints(this)
    this.turning = from && { from, t: 0, k: 0 }
    this.hovered = null; this.update()
  }
  /** Where every part is in the picture of now. */
  now() { return capture(this.pieces(), this.turning) }
  /** The parts that can grow: those of the model, and the things on the table. */
  pieces() { return [...this.joints, { key: 'soil', list: [this.ground], size: new Vector3(1, 1, 1) }, ...(this.besideOn ? this.scale.children[0].children.map((o, i) => ({ key: `table/${i}`, list: [o], slide: true })) : [])] }
  /** Knobs, sliders and keys of the mixer keep their places. The players follow their tracks. */
  carry(controls) {
    const slid = new Set()
    for (const [key, o] of this.controls) {
      const c = o.userData.control, was = controls.get(key)?.userData.control
      if (!was || was.type !== c.type) continue
      if (c.type === 'push') { if (c.latch && !strip.PRESSES.includes(c.id)) c.on = was.on }
      if (c.type === 'turn') { c.value = was.value; c.click = was.click; o.rotation.y = -c.value * TURN }
      if (c.type === 'slide') { const goal = was.goal ?? was.value; was.goal = c.goal = undefined; if (Math.abs(c.value - goal) > 1e-4) { c.value = goal; this.shift(o) } if (c.shown !== c.value) { c.shown = c.value; slid.add(o.parent) } }
      if (c.type === 'spin') { c.turned = was.turned; c.speed = was.speed; c.free = was.free; o.rotation.y = -c.turned; if (c.speed) this.moving.add(o) }
    }
    for (const s of this.shades) if (slid.has(s.face)) this.drawShade(s)
  }
  /** The shade of the boxes on the table belongs to the model too. */
  lay() { this.ground.material.map = this.soil.map; this.ground.scale.set(...this.soil.scale) }

  // ---- opening the boxes
  /** Takes the sheets off, or puts them back. A second press turns the movement around. */
  open(on) { this.opening = on ? 1 : 0; if (calm()) this.openness = this.opening; this.hover(null); this.setLids(); this.update() }
  get isOpen() { return this.opening === 1 }
  setLids() {
    if (!this.lids) return
    for (const l of this.lids) { place(l, this.openness); for (const o of l.hidden) o.visible = this.openness > 0; for (const o of l.strip) o.visible = this.openness < 0.05 }
    const c = this.sun.shadow.camera, wide = this.openness ? 700 : 420
    if (c.top !== wide) { c.top = wide; c.bottom = -wide; c.updateProjectionMatrix() }
    this.lighten()
    this.shadeLids()
  }
  /** An open box is a dark hole. The black metal gets a little lighter while it is open, so you can see the parts. */
  lighten() { for (const [key, m] of this.materials) if (key.startsWith('plinth')) m.color.set(m.userData.spec.color).lerp(new Color('#6a6d72'), (this.openness ?? 0) * 0.55) }
  /** The soft shade under the sheets that lie on the table. */
  shadeLids() {
    const k = Math.max(0, this.openness - 0.55) / 0.45
    for (const l of this.lids) {
      if (!l.field || (!k && !l.shade)) continue
      if (!l.shade) {
        const w = l.face.userData.plan[2] - 4, d = l.half * 2, flat = [[-w / 2, -d / 2], [w / 2, -d / 2], [w / 2, d / 2], [-w / 2, d / 2]]
        l.shade = this.softShade([[flat, new Vector3(), 7]], new Box3(new Vector3(-w / 2, 0, -d / 2), new Vector3(w / 2, 0, d / 2)))
        l.shade.position.z = l.away.z; l.shade.userData.proxy = true; l.lid.parent.add(l.shade)
      }
      l.shade.visible = k > 0; l.shade.material.opacity = k
    }
  }
  /** Lights up a part inside the box while you point at it. */
  mark(part) {
    for (const [m, was] of this.lit ?? []) { m.material.dispose(); m.material = was }
    this.lit = null
    if (part?.userData.control.type !== 'thing') return
    this.lit = []
    part.traverse((m) => {
      if (!m.isMesh || m.userData.proxy) return
      const lit = makeMaterial(m.material.userData.spec); lit.emissive = new Color('#ffffff'); lit.emissiveIntensity = 0.16
      this.lit.push([m, m.material]); m.material = lit
    })
    this.draw()
  }
  /** Designs with `screen.strip` have a screen that works. The others show a drawing that stands in for one. */
  get live() { return !!this.design?.screen.strip }
  /** Puts the controls of a new model where the two tracks are now. The first time, the tracks take the tempo of the sliders. */
  wake() {
    this.stale = new Set(); this.due = {}
    for (const { userData: { control: { box } } } of this.screens) {
      const tempo = this.controls.get(`${box}/tempo`), c = tempo?.userData.control, s = this.strips?.[box]
      for (const id of strip.TURNS) { const k = this.controls.get(`${box}/${id}`)?.userData.control; if (k) Object.assign(k, { endless: true, push: true, value: 0, click: 0 }) }
      if (!s) { if (c) strip.slide(this.state(box), c.value, c.along) } else if (c) { c.value = strip.slideOf(s, c.along); this.shift(tempo) }
      this.light(box)
    }
    Promise.all(strip.LETTERS.map((f) => document.fonts.load(f))).then(() => { if (this.live) for (const o of this.screens) this.repaint(o.userData.control.box) }, () => {})
  }
  /** The lamps of a player follow its track. */
  light(box) { for (const [id, on] of Object.entries(strip.lamps(this.state(box)))) { const o = this.controls.get(`${box}/${id}`); if (o) o.userData.control.on = on } }
  shift(part) { const c = part.userData.control, p = (c.value - 0.5) * c.travel; if (c.along === 'x') part.position.x = c.x + p; else part.position.z = c.z - p }
  copy(group) { const g = group.clone(true); g.traverse((o) => { if (o.isMesh) o.userData = { ...o.userData, shared: true }; if (o.userData.control) o.userData = { ...o.userData, control: { ...o.userData.control } } }); return g }

  /** Finds the controls of a box and gives each one an invisible simple shape to catch the pointer. */
  wire(group, box) {
    group.updateMatrixWorld(true)
    group.traverse((o) => {
      const c = o.userData.control
      if (!c || o.userData.proxy) return
      let key = `${box}/${c.id}`
      for (let i = 2; c.type === 'thing' && this.controls.has(key); i++) key = `${box}/${c.id}-${i}`
      if (this.keep && c.type === 'slide') { const off = (c.value - 0.5) * c.travel; if (c.along === 'x') c.x -= off; else c.z += off; c.shown = c.value; c.snap = c.id === 'effect-kind' } // c.x and c.z become the middle of the way
      o.userData.key = key; c.box = box; c.turned = 0; c.speed = 0; c.base = o.position.clone()
      this.controls.set(key, o)
      if (c.type === 'screen') this.screens.push(o)
    })
    for (const o of this.controls.values()) {
      const c = o.userData.control
      if (c.box !== box) continue
      const b = c.type === 'thing' ? within(o) : new Box3()
      if (c.type !== 'thing') for (const m of o.children) { if (!m.geometry) continue; m.geometry.computeBoundingBox(); b.union(m.geometry.boundingBox) }
      const s = b.getSize(new Vector3()), mid = b.getCenter(new Vector3()), low = c.type === 'thing' ? b.min.y : Math.max(b.min.y, -1)
      if (c.snap) { s.x += 2 * c.travel; s.z += 5 } // A small switch: you can press anywhere on it.
      const round = c.type === 'spin' || c.type === 'turn'
      const p = new Mesh(round ? new CylinderGeometry(s.x / 2, s.x / 2, b.max.y - low, 32) : new BoxGeometry(s.x, Math.max(1, b.max.y - low), s.z), new MeshBasicMaterial())
      p.position.set(round ? 0 : mid.x, (b.max.y + low) / 2, round ? 0 : mid.z); p.visible = false; p.userData = { proxy: true, key: o.userData.key }
      o.add(p); this.proxies.push(p)
    }
  }

  finish(id) {
    if (this.lit) this.mark(null)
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
        // The browser hands a canvas over four times faster when it needn't change its colours. So a working screen lets the shader do that, as three.js does for video.
        if (spec.picture && this.live) m.defines.DECODE_VIDEO_TEXTURE_EMISSIVE = ''
        if (shade) Object.assign(m.userData.uniforms, { uShade: { value: shade.texture }, uShadeBox: { value: shade.box }, uShadeOn: { value: 1 } })
        if (shade && this.keep) { const cook = m.onBeforeCompile; m.onBeforeCompile = (s) => { cook(s); s.vertexShader = s.vertexShader.replace('vPlan = uv;', 'vPlan = normal.y < 0.0 ? vec2(1e5) : uv;') } } // no shade of the keys on the back of a sheet
        this.materials.set(key, m)
      }
      o.material = this.materials.get(key)
      const thin = /^mark|^led|^lamp|screen|gap|dark/.test(role)
      o.castShadow = !thin && !o.userData.cover; o.receiveShadow = !/^led|^lamp|screen/.test(role) && !o.userData.cover
    })
    if (this.keep) this.lighten()
    this.setMood(this.mood, true); this.lamps(); this.paintScale(); this.update()
  }
  ownerOf(o) { let p = o; while (p && !p.userData.control) p = p.parent; let b = o; while (b.parent && b.parent !== this.root) b = b.parent; return p ? p.userData.key : `${b.name}/still` }

  picture(o) {
    const c = o.parent.userData.control, key = o.parent.userData.key
    const old = this.pictures.get(key)
    if (old?.design === this.picturesOf) { old.c = c; return old.texture }
    old?.texture.dispose()
    const canvas = document.createElement('canvas'), k = (this.live ? (this.small ? 1100 : 1600) : this.small ? 860 : 1180) / Math.max(c.aw, c.ah)
    canvas.width = Math.round(c.aw * k); canvas.height = Math.round(c.ah * k)
    const texture = new CanvasTexture(canvas); texture.colorSpace = this.live ? NoColorSpace : SRGBColorSpace; texture.anisotropy = 8; texture.minFilter = LinearMipmapLinearFilter; texture.magFilter = LinearFilter
    const p = { design: this.picturesOf, canvas, texture, c }
    this.pictures.set(key, p); this.paint(p, c.box)
    return texture
  }
  /** Every design has its own pictures, but all designs with a working screen share theirs. */
  get picturesOf() { return this.live ? 'strip' : this.design.id }
  state(box) {
    if (this.live) { this.strips ??= {}; return (this.strips[box] ??= strip.starting(box)) }
    this.states ??= {}; return (this.states[box] ??= starting(box))
  }
  paint(p, box) {
    const ctx = p.canvas.getContext('2d'), look = this.design.screen, s = this.state(box)
    if (this.live) strip.draw(ctx, p.canvas.width, p.canvas.height, look, s)
    else p.c.round ? drawRound(ctx, p.canvas.width, look, s) : drawStandIn(ctx, p.canvas.width, p.canvas.height, look, s)
    p.texture.needsUpdate = true
  }

  // ---- shade
  /** Draws the soft shade that every control throws on its face, and the one the boxes throw on the table. */
  shadeAll() {
    const seen = new Map()
    this.root.traverse((o) => {
      if (!o.isMesh || o.userData.cover || !o.parent || o.userData.role !== (o.parent.userData.faceRole ?? 'body') || !o.parent.userData.fit?.length) return
      const face = o.parent, id = face.name
      let shade = seen.get(o.geometry)
      if (!shade) {
        const [cx, cz, w, d] = face.userData.plan, k = Math.min(3, 1280 / Math.max(w, d))
        const canvas = document.createElement('canvas'); canvas.width = Math.round(w * k); canvas.height = Math.round(d * k)
        const texture = new CanvasTexture(canvas)
        shade = { id: `${id}/${seen.size}`, canvas, texture, box: [cx, cz, w, d], k, face }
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
    if (!this.keep) this.ground.material.map?.dispose()
    this.ground.material.map = new CanvasTexture(canvas); this.ground.material.needsUpdate = true
    this.ground.material.color.set('#ffffff')
    this.ground.scale.set(W, 1, D); this.soil = { map: this.ground.material.map, scale: [W, 1, D] }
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
    const thing = (p) => p.parent.userData.control?.type === 'thing', hits = this.ray.intersectObjects(this.openness ? [...this.proxies, ...this.walls] : this.keep ? this.proxies.filter((p) => !thing(p)) : this.proxies, false)
    let hit = hits[0]
    if (this.openness && hits.length > 1 && thing(hit.object)) { // Parts stand close together: take the one that is really under the pointer.
      const end = hits.findIndex((h) => !thing(h.object)), near = (end < 0 ? hits : hits.slice(0, end)).map((h) => [this.ray.intersectObject(h.object.parent, true).find((x) => x.object !== h.object)?.distance ?? Infinity, h])
      const best = near.reduce((a, b) => (b[0] < a[0] ? b : a)); if (best[0] < Infinity) hit = best[1]
    }
    return hit?.object.userData.key ? { part: this.controls.get(hit.object.userData.key), point: hit.point } : null
  }
  /** Where the pointer is on the face of a control, in the control's own millimetres. */
  onFace(part, e) {
    const r = this.canvas.getBoundingClientRect()
    this.ray.setFromCamera(new Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1), this.camera)
    const inv = part.parent.matrixWorld.clone().invert(), o = this.ray.ray.origin.clone().applyMatrix4(inv), d = this.ray.ray.direction.clone().transformDirection(inv)
    const t = -o.y / d.y
    return new Vector3(o.x + d.x * t, 0, o.z + d.z * t)
  }
  /** Is there a box, or a sheet that lies on the table, under this point of the window? */
  onModel(e) {
    const r = this.canvas.getBoundingClientRect(), { ray } = this.ray, spot = new Vector3()
    this.ray.setFromCamera(new Vector2(((e.clientX - r.left) / r.width) * 2 - 1, -((e.clientY - r.top) / r.height) * 2 + 1), this.camera)
    return [...this.bounds.keys()].some((id) => ray.intersectBox(this.room(id), spot))
  }
  touch() {
    const el = this.canvas
    if (this.keep) { // One finger on the boxes turns or touches them. Beside them it scrolls the page, up and down.
      el.style.touchAction = 'pan-y'
      el.addEventListener('touchstart', (e) => { if (e.touches.length > 1 || document.fullscreenElement || !this.root || this.onModel(e.touches[0])) e.preventDefault() }, { passive: false })
    }
    // Two fingers on a trackpad scroll the page. Pinching, or full screen, zooms the model.
    el.addEventListener('wheel', (e) => { if (!e.ctrlKey && !document.fullscreenElement) e.stopImmediatePropagation() }, { capture: true, passive: true })
    el.addEventListener('pointerdown', (e) => {
      const hit = this.pick(e)
      this.hover(hit?.part); this.tap = null
      if (!hit || ['screen', 'thing'].includes(hit.part.userData.control.type)) { if (hit?.part.userData.control.type === 'screen' && this.live && e.button === 0 && e.isPrimary) this.tap = { part: hit.part, x: e.clientX, y: e.clientY }; return } // A tap or a drag? That is clear when the finger has moved, or leaves.
      e.stopImmediatePropagation(); el.setPointerCapture(e.pointerId)
      const part = hit.part, c = part.userData.control, p = this.onFace(part, e)
      this.held = { part, c, from: p, y: e.clientY, x: e.clientX, value: c.value ?? 0, angle: Math.atan2(p.z - part.position.z, p.x - part.position.x), at: performance.now(), moved: 0 }
      c.held = true; c.speed = 0; c.goal = undefined
      if (c.type === 'push') this.press(part)
      if (c.type === 'spin' && Math.hypot(p.x - part.position.x, p.z - part.position.z) < c.r * 0.84) c.down = true
      this.moving.add(part); this.draw()
    }, { capture: true })
    el.addEventListener('pointermove', (e) => {
      const h = this.held
      if (this.tap) { if (Math.hypot(e.clientX - this.tap.x, e.clientY - this.tap.y) < TAP) return e.stopImmediatePropagation(); this.tap = null }
      if (!h) { if (e.pointerType === 'mouse' && e.buttons === 0) { const hit = this.pick(e); this.hover(hit?.part); const type = hit?.part.userData.control.type; el.style.cursor = type === 'thing' ? 'help' : hit && (type !== 'screen' || this.onGlass(hit.part, e)) ? 'pointer' : 'grab' } return }
      e.stopImmediatePropagation()
      const { c, part } = h, p = this.onFace(part, e)
      h.moved += Math.abs(e.clientX - h.x) + Math.abs(e.clientY - h.y)
      if (c.type === 'spin') {
        const a = Math.atan2(p.z - part.position.z, p.x - part.position.x); let step = a - h.angle
        if (step > Math.PI) step -= 2 * Math.PI; if (step < -Math.PI) step += 2 * Math.PI
        const now = performance.now(), dt = Math.max(4, now - h.at) / 1000
        c.turned += step; c.speed = c.speed * 0.6 + (step / dt) * 0.4; h.angle = a; h.at = now
        const s = this.state(c.box)
        if (this.live) { if (c.id === 'wheel') { strip.spin(s, step, c.down); this.repaint(c.box) } }
        else if (part.userData.control.id === 'wheel') s.beat = Math.max(0, s.beat + (step / (2 * Math.PI)) * 3.8)
      }
      if (c.type === 'turn') this.set(part, c.endless ? (c.value ?? 0) + (h.y - e.clientY + (e.clientX - h.x)) / 160 : clamp(c.value + (h.y - e.clientY + (e.clientX - h.x)) / 130, -1, 1))
      if (c.type === 'slide') this.set(part, clamp(h.value + (c.along === 'x' ? p.x - h.from.x : h.from.z - p.z) / c.travel, 0, 1))
      h.x = e.clientX; h.y = e.clientY
      this.draw()
    }, { capture: true })
    const up = (e) => {
      const h = this.held, tap = this.tap
      this.tap = null
      if (tap && e.type === 'pointerup') { const spot = this.onGlass(tap.part, e); if (spot) this.touchGlass(tap.part.userData.control.box, ...spot) }
      if (!h) return
      e.stopImmediatePropagation()
      h.c.held = false; h.c.down = false; if (h.c.type === 'spin') h.c.free = true
      if (h.c.push && h.moved < 5) this.press(h.part) // A knob you can push: a tap without turning.
      if (h.c.type === 'spin' && performance.now() - h.at > 80) h.c.speed = 0
      if (h.c.snap) h.c.goal = h.moved < 5 ? 1 - Math.round(h.value) : Math.round(h.c.value) // It has two places and nothing between them.
      if (h.c.type === 'slide') { h.c.shown = h.c.value; for (const s of this.shades) if (`${h.part.parent.name}`.startsWith(s.face.name)) this.drawShade(s) }
      this.moving.add(h.part); this.held = null; this.update()
    }
    el.addEventListener('pointerup', up, { capture: true }); el.addEventListener('pointercancel', up, { capture: true })
    el.addEventListener('pointerleave', (e) => { if (!this.held && e.pointerType === 'mouse') this.hover(null) }) // A finger has no hover: the last help text stays.
  }
  /** Where the pointer is on a working screen, in mm from the upper left corner of the picture, or null when there is nothing to touch. */
  onGlass(part, e) {
    if (!this.live) return null
    const c = part.userData.control, p = this.onFace(part, e), k = strip.PANEL.w / c.aw, spot = [(p.x - part.position.x + c.aw / 2) * k, (p.z - part.position.z + c.ah / 2) * k]
    return strip.under(this.state(c.box), ...spot) ? spot : null
  }
  /** A finger on the glass of player 'A' or 'B', in mm from the upper left corner of the picture. */
  touchGlass(box, x, y) { const did = this.live && strip.touch(this.state(box), x, y); if (did) { this.repaint(box); this.onChange?.(this.controls.get(`${box}/screen`)?.userData.control) } return did }
  /** Turns a knob without an end by whole clicks, for example turn('A/loop-size', -1). */
  turn(key, clicks) { const part = this.controls.get(key); if (part) this.set(part, ((part.userData.control.click ?? 0) + clicks) * CLICK) }
  hover(part) {
    if (this.hovered === part) return
    this.hovered = part
    if (this.keep) this.mark(part)
    this.onHover?.(part ? { ...part.userData.control, part } : null)
  }
  set(part, value) {
    const c = part.userData.control
    c.value = value
    if (c.type === 'turn') part.rotation.y = -value * TURN
    const own = this.live && this.strips?.[c.box] // Only a player has a track. The mixer has none.
    if (own && strip.TURNS.includes(c.id)) { // It clicks a little after the middle between two places, so a hand that trembles changes nothing.
      const now = value / CLICK, before = c.click ?? 0
      if (Math.abs(now - before) > 0.6) { c.click = Math.round(now); strip.turn(c.id, own, c.click - before); this.repaint(c.box) }
    }
    if (own && c.id === 'tempo') { strip.slide(own, value, c.along); this.repaint(c.box) }
    if (!own && c.id === 'loop-size') { // Every click of the loop knob doubles or halves the loop.
      const s = this.state(c.box), click = Math.round(value / 0.2), before = c.click ?? 0
      if (s.loop && click !== before) { const l = clamp((s.loop[1] - s.loop[0]) * (click > before ? 2 : 0.5), 1, 32); s.loop = [s.loop[0], s.loop[0] + l]; this.repaint(c.box) }
      c.click = click
    }
    if (c.type === 'slide') {
      const p = (value - 0.5) * c.travel
      if (c.along === 'x') part.position.x = c.x + p; else part.position.z = c.z - p
      if (!own && c.id === 'tempo') { this.state(c.box).tempo = (c.box === 'B' ? 127 : 126) * (1 + (c.along === 'x' ? 1 : -1) * (value - 0.5) * 0.16); this.repaint(c.box) }
    }
    this.moving.add(part)
    this.onChange?.(c)
  }
  press(part) {
    if (this.live && this.strips?.[part.userData.control.box] && strip.PRESSES.includes(part.userData.control.id)) return this.pressLive(part)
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
  pressLive(part) {
    const c = part.userData.control, wheel = this.controls.get(`${c.box}/wheel`)
    strip.press(c.id, this.state(c.box)); this.light(c.box); if (wheel) wheel.userData.control.free = false
    if (c.type === 'turn') { c.dip = 1; this.moving.add(part) }
    this.repaint(c.box); this.lamps(); this.onChange?.(c)
  }
  /** A working screen waits for its turn in `tick`: it is drawn at most 30 times a second. */
  repaint(box) { if (this.live) this.stale?.add(box); else for (const [key, p] of this.pictures) if (p.c.box === box && p.design === this.design.id && key.startsWith(`${box}/`)) this.paint(p, box) }
  /** Time goes by for the two tracks. */
  play(dt, now) {
    for (const { userData: { control: { box } } } of this.screens) {
      const s = this.state(box), wheel = this.controls.get(`${box}/wheel`), w = wheel?.userData.control, was = s.playing
      if (strip.advance(s, dt, w?.down)) this.stale.add(box)
      if (was && !s.playing) { this.light(box); this.lamps() }
      if (w?.free && !w.held && !s.playing) { if (Math.abs(w.speed) < 0.05) w.free = false; else { strip.spin(s, w.speed * dt, true); this.stale.add(box) } } // A wheel that runs out takes the track with it.
      if (s.playing && w?.motor) this.moving.add(wheel)
    }
    // One screen in a frame, so two playing tracks never cost twice at the same moment.
    const box = [...this.stale].find((b) => now >= (this.due[b] ?? 0))
    if (!box) return
    this.stale.delete(box); this.due[box] = Math.max((this.due[box] ?? 0) + 1000 / 30, now + 1000 / 60)
    for (const [key, p] of this.pictures ?? []) if (key.startsWith(`${box}/`) && p.design === 'strip') this.paint(p, box)
    this.dirty = true
  }

  // ---- camera
  /** Looks at a point from a direction. `turn` and `tilt` in degrees, `width` is how many mm must fit across. */
  look({ at = [0, 0, 0], turn = 0, tilt = 40, width = 1000, depth = 0, fov = 24, fit = false }, seconds = 0.9) {
    const half = Math.tan((fov * Math.PI) / 360)
    let distance = Math.max(width / 2 / (half * this.camera.aspect), depth / 2 / half), target = new Vector3(...at)
    if (fit) [target, distance] = this.around(turn, tilt, fov, fit)
    const to = target.clone().addScaledVector(towards(turn, tilt), distance)
    this.last = { at, turn, tilt, width, depth, fov, fit }; this.free = false
    this.camera.fov = fov; this.camera.updateProjectionMatrix()
    if (!seconds || calm()) { this.camera.position.copy(to); this.orbit.target.copy(target); this.orbit.update(); this.tween = null; return this.draw() }
    const s0 = this.camera.position.clone().sub(this.orbit.target), s1 = to.clone().sub(target)
    this.tween = { t: 0, seconds, a: { target: this.orbit.target.clone(), dir: s0.clone().normalize(), r: s0.length() }, b: { target, dir: s1.clone().normalize(), r: s1.length() } }
  }
  /** What must be in the picture: one box, or all of them, and the comparison lines when they are on. */
  around(turn, tilt, fov, which) {
    const all = new Box3(), height = this.canvas.clientHeight || 600
    for (const id of this.bounds.keys()) if (which === 'all' || which === id) all.union(this.room(id))
    if (this.comparing && which === 'all') { const front = this.bounds.get('A').max.z; all.max.z += 40; all.min.z = Math.min(all.min.z, front - SIZES.wheel.cdj3000Box.depth - 26) }
    if (this.scaleBox && (which === 'all' || (this.keep && which === 'A'))) all.union(this.scaleBox)
    return around(all, { turn, tilt, fov, aspect: this.camera.aspect, top: (this.margin?.top ?? 10) / height, bottom: (this.margin?.bottom ?? 20) / height })
  }
  /** The room of one box. With `reach` it is the room of the largest model, so the camera stays where it is when the box grows. An open box needs more. */
  room(id) {
    const b = this.reach?.get(id) ?? this.bounds.get(id)
    if (!this.keep || !this.isOpen) return b
    const out = b.clone()
    for (const l of this.lids) if (l.lid.parent.name === id) { if (l.field) out.max.z = Math.max(out.max.z, l.away.z + l.half + 2 * (b.max.z - this.bounds.get(id).max.z)); else { out.max.y += l.half * 2; out.min.z -= l.half * 0.6 } }
    return out
  }
  zoom(factor) { this.free = true;  const d = this.camera.position.clone().sub(this.orbit.target); this.tween = { t: 0, seconds: 0.35, a: { target: this.orbit.target.clone(), dir: d.clone().normalize(), r: d.length() }, b: { target: this.orbit.target.clone(), dir: d.clone().normalize(), r: clamp(d.length() * factor, this.orbit.minDistance, this.orbit.maxDistance) } } }
  resize() {
    const { clientWidth: w, clientHeight: h } = this.canvas.parentElement
    if (!w || !h) return
    this.renderer.setSize(w, h, false); this.camera.aspect = w / h; this.camera.updateProjectionMatrix()
    if (this.last && !(this.keep && this.free)) this.look(this.last, 0)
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
      } else if (c.dip) { // A knob that is pushed goes down for a moment.
        c.dip = Math.max(0, c.dip - dt / 0.16); part.position.y = c.y - 0.9 * Math.sin(c.dip * Math.PI)
      } else if (c.goal !== undefined) {
        const left = c.goal - c.value, there = Math.abs(left) < 0.01
        this.set(part, there ? c.goal : c.value + left * Math.min(1, dt * 24))
        if (there) { c.goal = undefined; c.shown = c.value; for (const s of this.shades) if (s.face === part.parent) this.drawShade(s) }
      } else if (!c.held) this.moving.delete(part)
      c.type === 'spin' ? this.draw() : this.update() // A round wheel that turns keeps the same shadow.
    }
    if (this.lids && this.openness !== (this.opening ?? 0)) { this.openness = clamp(this.openness + Math.sign(this.opening - this.openness) * (dt / 0.75), 0, 1); this.setLids(); this.update() }
    if (this.turning) { const g = this.turning; g.t = Math.min(1, g.t + dt / 0.45); g.k = 1 - (1 - g.t) ** 3; if (g.t >= 1) this.turning = null; this.update() }
    if (this.live) this.play(dt, now)
    else for (const box of Object.keys(this.states ?? {})) {
      const s = this.states[box]
      if (!s.playing) continue
      s.beat += (dt * s.tempo) / 60; if (s.loop && s.beat > s.loop[1]) s.beat -= s.loop[1] - s.loop[0]
      if ((s.wait = (s.wait ?? 0) + dt) > 1 / 30) { s.wait = 0; this.repaint(box); this.dirty = true }
      const wheel = this.controls.get(`${box}/wheel`); if (wheel?.userData.control.motor) this.moving.add(wheel)
    }
    if (this.dirty) { this.dirty = false; const back = this.turning && bend(this.pieces(), this.turning); for (const [o, on] of this.covers ?? []) o.visible = on === (!!back && this.turning.k < 0.93); if (this.spot && this.keep) this.follow(); this.renderer.render(this.scene, this.camera); back?.(); this.drawn = (this.drawn ?? 0) + 1 }
  }
}
