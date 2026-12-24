// Small drawings for the keys, all on a grid of 24.
const PATHS = {
  usb: 'M12 21v-9M8 12h8v9H8zM9.5 12V4h5v8M11 7.2h.1M13 7.2h.1',
  back: 'M20 12H5M11 5.5 4.5 12l6.5 6.5',
  note: 'M10 18V5l8 2.5M10 18a3 2.4 0 1 1-6 0 3 2.4 0 0 1 6 0',
  track: 'M10 18V5l8 2.5M10 18a3 2.4 0 1 1-6 0 3 2.4 0 0 1 6 0',
  artist: 'M12 12a4 4 0 1 0 0-8 4 4 0 0 0 0 8M4.5 20c.6-3.6 3.6-5.5 7.5-5.5s6.9 1.9 7.5 5.5',
  bpm: 'M8.5 4h7L19 20H5zM12 15l4.5-8M6 15h12',
  key: 'M9 4v16M9 14.5c3-3 7-2 7 .8 0 2.4-3.5 3.7-7 4.7',
  playlist: 'M4 7h2M4 12h2M4 17h2M9.5 7H20M9.5 12H20M9.5 17H20',
  matching: 'M9.5 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10M14.5 17a5 5 0 1 0 0-10 5 5 0 0 0 0 10',
  history: 'M12 20.5a8.5 8.5 0 1 0-8.5-8.5M3.5 7v5h5M12 7.5V12l3 2',
  added: 'M4 6.5h16V20H4zM4 10.5h16M8 4v4M16 4v4M12 13v4M10 15h4',
  info: 'M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17M12 11v5.5M12 7.7v.1',
  loop: 'M8 7H16a4 4 0 0 1 4 4v1a4 4 0 0 1-4 4H8a4 4 0 0 1-4-4v-.5M11 3.5 7.5 7l3.5 3.5',
}
export function icon(name) {
  const s = document.createElementNS('http://www.w3.org/2000/svg', 'svg'), p = document.createElementNS(s.namespaceURI, 'path')
  s.setAttribute('viewBox', '0 0 24 24'); s.setAttribute('class', `icon i-${name}`); s.setAttribute('aria-hidden', 'true'); p.setAttribute('d', PATHS[name]); s.append(p)
  return s
}
