// Flat outlines, as lists of [x, z] points in millimetres. x goes right, z comes towards the player's owner.

const TAU = Math.PI * 2

export const area = (p) => p.reduce((s, [x, z], i) => { const [a, b] = p[(i + 1) % p.length]; return s + x * b - a * z }, 0) / 2
export const move = (p, x, z) => p.map(([a, b]) => [a + x, b + z])
export const spin = (p, angle) => { const c = Math.cos(angle), s = Math.sin(angle); return p.map(([x, z]) => [x * c - z * s, x * s + z * c]) }
export const flip = (p) => p.map(([x, z]) => [-x, z]).reverse()

export function circle(radius, n = Math.max(24, Math.round(radius * 2.2) * 2)) {
  return Array.from({ length: n }, (_, i) => [Math.cos((i / n) * TAU) * radius, Math.sin((i / n) * TAU) * radius])
}

/**
 * A rectangle with soft corners. `smooth` above 2 lets the curve start earlier and bend slowly,
 * so light slides around the corner without a visible start (2 is a plain quarter circle).
 */
export function rect(w, d, r = 0, { smooth = 2, steps } = {}) {
  r = Math.min(r, w / 2, d / 2)
  if (r <= 0.01) return [[-w / 2, -d / 2], [w / 2, -d / 2], [w / 2, d / 2], [-w / 2, d / 2]]
  const reach = Math.min(r * (1 + (smooth - 2) * 0.55), w / 2, d / 2)
  const n = steps ?? Math.max(5, Math.min(18, Math.round(4 + reach * 0.7)))
  const points = []
  const corner = (cx, cz, sx, sz, start) => {
    for (let i = 0; i <= n; i++) {
      const a = start + (i / n) * (Math.PI / 2)
      const c = Math.cos(a), s = Math.sin(a)
      const k = (v) => Math.sign(v) * Math.abs(v) ** (2 / smooth)
      points.push([cx + sx * reach * Math.abs(k(c)), cz + sz * reach * Math.abs(k(s))])
    }
  }
  const x = w / 2 - reach, z = d / 2 - reach
  corner(x, -z, 1, -1, -Math.PI / 2)
  corner(x, z, 1, 1, 0)
  corner(-x, z, -1, 1, Math.PI / 2)
  corner(-x, -z, -1, -1, Math.PI)
  return points.filter((p, i) => { const q = points[(i + 1) % points.length]; return Math.hypot(p[0] - q[0], p[1] - q[1]) > 1e-4 })
}

export const slot = (length, width, angle = 0) => spin(rect(width, length, width / 2), angle)

/** Any polygon with every corner rounded. `corners` is [[x, z, radius], ...]. */
export function poly(corners, defaultRadius = 0, n = 8) {
  const out = []
  corners.forEach(([x, z, r = defaultRadius], i) => {
    const [ax, az] = corners[(i + corners.length - 1) % corners.length], [bx, bz] = corners[(i + 1) % corners.length]
    const la = Math.hypot(ax - x, az - z), lb = Math.hypot(bx - x, bz - z)
    const ua = [(ax - x) / la, (az - z) / la], ub = [(bx - x) / lb, (bz - z) / lb]
    const half = Math.acos(Math.max(-1, Math.min(1, ua[0] * ub[0] + ua[1] * ub[1]))) / 2
    if (r < 0.01 || Math.abs(half - Math.PI / 2) < 1e-3) return out.push([x, z])
    const cut = Math.min(r / Math.tan(half), la * 0.499, lb * 0.499), radius = cut * Math.tan(half)
    const mid = [ua[0] + ub[0], ua[1] + ub[1]], ml = Math.hypot(...mid), dist = radius / Math.sin(half)
    const c = [x + (mid[0] / ml) * dist, z + (mid[1] / ml) * dist]
    const a0 = Math.atan2(z + ua[1] * cut - c[1], x + ua[0] * cut - c[0])
    let a1 = Math.atan2(z + ub[1] * cut - c[1], x + ub[0] * cut - c[0])
    while (a1 - a0 > Math.PI) a1 -= TAU
    while (a1 - a0 < -Math.PI) a1 += TAU
    for (let k = 0; k <= n; k++) { const a = a0 + ((a1 - a0) * k) / n; out.push([c[0] + Math.cos(a) * radius, c[1] + Math.sin(a) * radius]) }
  })
  return out
}
