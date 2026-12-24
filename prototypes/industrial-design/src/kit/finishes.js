// Materials by role. The viewer and the still renderer both read this table, so they show the same thing.
// color: sRGB hex. metal 0 or 1. rough 0 (mirror) to 1 (chalk).
// grain: 'blast' (fine bead blasting), 'lathe' (circular grooves), 'brush' (straight lines), 'soft' (moulded plastic), 'rubber'
// aniso: how much the grooves stretch a reflection. reflect: how strongly it mirrors, 1 is plain glass. Screens have a coating against reflections. glow: [colour, strength] for lights.
export const BASE = {
  body: { color: '#b2b4b6', metal: 0.9, rough: 0.5, grain: 'blast' },
  plinth: { color: '#1c1d1f', metal: 0, rough: 0.62, grain: 'soft' },
  foot: { color: '#121213', metal: 0, rough: 0.9, grain: 'rubber' },
  dark: { color: '#0b0b0c', metal: 0, rough: 0.85 },
  gap: { color: '#080808', metal: 0, rough: 0.9 },
  steel: { color: '#c9cbce', metal: 1, rough: 0.24 },
  trim: { color: '#17181a', metal: 0, rough: 0.5, grain: 'soft' },
  screw: { color: '#8e9196', metal: 1, rough: 0.3 },
  tongue: { color: '#e9e9e6', metal: 0, rough: 0.5 },

  key: { color: '#bdbfc1', metal: 0.88, rough: 0.5, grain: 'blast' },
  knob: { color: '#1b1c1e', metal: 0, rough: 0.52, grain: 'soft' },
  knobTop: { color: '#c4c6c8', metal: 1, rough: 0.3, grain: 'lathe', aniso: 0.6 },
  pointer: { color: '#f4f4f0', metal: 0, rough: 0.5 },
  cap: { color: '#1b1c1e', metal: 0, rough: 0.5, grain: 'soft' },

  wheelTop: { color: '#c3c5c7', metal: 1, rough: 0.3, grain: 'lathe', aniso: 0.72 },
  wheelRim: { color: '#b9bbbd', metal: 1, rough: 0.4, grain: 'blast' },
  wheelDish: { color: '#b4b6b8', metal: 1, rough: 0.36, grain: 'blast' },

  glass: { color: '#050506', metal: 0, rough: 0.06, reflect: 0.45 },
  screen: { color: '#050506', metal: 0, rough: 0.08, reflect: 0.45, picture: true },

  mark: { color: '#2b2d30', metal: 0, rough: 0.7 },
  markSoft: { color: '#6d7175', metal: 0, rough: 0.7 },
  markKey: { color: '#2b2d30', metal: 0, rough: 0.7 },
  markLight: { color: '#e8e8e4', metal: 0, rough: 0.6 },
  markAccent: { color: '#e2571e', metal: 0, rough: 0.6 },

  lampPlay: { color: '#1c5a34', metal: 0, rough: 0.4, glow: ['#25e06c', 1] },
  lampCue: { color: '#6b430c', metal: 0, rough: 0.4, glow: ['#ff9c1a', 1] },
  lampLoop: { color: '#6b430c', metal: 0, rough: 0.4, glow: ['#ff9c1a', 1] },
  lampWhite: { color: '#8a8a86', metal: 0, rough: 0.4, glow: ['#fff3df', 1] },
  ledGood: { color: '#8f8f88', metal: 0, rough: 0.4, glow: ['#f3f0e4', 0.8] },
  ledWarn: { color: '#6b430c', metal: 0, rough: 0.4, glow: ['#ffa526', 1] },
  ledClip: { color: '#6a1712', metal: 0, rough: 0.4, glow: ['#ff4331', 1] },
  ledOff: { color: '#1a1b1d', metal: 0, rough: 0.35 },
  rcaWhite: { color: '#ecebe6', metal: 0, rough: 0.45 },
  rcaRed: { color: '#c0271f', metal: 0, rough: 0.45 },

  // Only for the things that lie beside the boxes to show their size.
  card: { color: '#66727d', metal: 0, rough: 0.46, grain: 'soft' },
  chip: { color: '#d2ba82', metal: 1, rough: 0.34 },
  hand: { color: '#d6cec2', metal: 0, rough: 0.82, grain: 'soft' },
}

/** The full table for one finish of one design. `like: 'body'` copies another role first. */
export function palette(design, finishId) {
  const finish = design.finishes.find((f) => f.id === finishId) ?? design.finishes[0]
  const out = {}
  for (const layer of [BASE, design.roles ?? {}, finish.roles ?? {}])
    for (const [role, spec] of Object.entries(layer)) out[role] = { ...(spec.like ? out[spec.like] : out[role]), ...spec }
  return out
}

/**
 * Studio lights, shared by the viewer and the stills. All in mm, y is up, z comes towards you.
 * key: a big soft light behind on the left. strip: a tall narrow light on the right. fill: low light from the front.
 */
export const STUDIO = {
  floor: { color: '#cfd0d1', rough: 0.55 }, watts: 2.6, air: 0.85, // only for the stills
  still: [ // The stills have a smaller main light, so turned metal shows its bright fans.
    { name: 'key', at: [-620, 1300, -980], to: [0, 0, 0], size: [560, 460], power: 6, color: '#fff8ee' },
    { name: 'sky', at: [150, 1700, 250], to: [0, 0, 0], size: [2000, 1500], power: 0.36, color: '#ffffff' },
    { name: 'strip', at: [1250, 700, 100], to: [0, 0, 0], size: [240, 1500], power: 1.5, color: '#eef4ff' },
    { name: 'fill', at: [-200, 700, 1500], to: [0, 0, 0], size: [1600, 500], power: 0.25, color: '#ffffff' },
  ],
  lights: [
    { name: 'key', at: [-700, 1150, -650], to: [0, 0, 0], size: [1800, 1100], power: 1, color: '#fffaf2' },
    { name: 'strip', at: [1250, 700, 100], to: [0, 0, 0], size: [260, 1500], power: 0.55, color: '#f2f6ff' },
    { name: 'fill', at: [-200, 700, 1500], to: [0, 0, 0], size: [1600, 500], power: 0.22, color: '#ffffff' },
  ],
}
