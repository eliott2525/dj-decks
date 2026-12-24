"""The section drawing: the wheel cut through its middle, at full size on one A4 sheet. The outlines come from the solids, so the drawing can't disagree with the 3D file."""
from html import escape
from math import cos, radians, sin

import cadquery as cq

from wheel import Sizes, parts, sheet

FILL = {'turns': '#bdb2fb', 'still': '#d8d6e0', 'bought': '#ffffff', 'copper': '#ff8a5c', 'sheet': '#8f8c9c'}
INK = '#241a40'


def cut(shape, angle, side):
    """The faces where a half plane through the middle cuts `shape`. The plane stands at `angle` degrees and is drawn to the right (side 1) or to the left (-1)."""
    big = 400
    turned = shape.rotate(cq.Vector(0, 0, 0), cq.Vector(0, 0, 1), -angle)
    face = cq.Face.makePlane(big, big, (big / 2, 0, 0), (0, 1, 0))
    out = []
    for f in turned.intersect(face).Faces():
        loops = []
        for wire in [f.outerWire(), *f.innerWires()]:
            loops.append([(side * x, z) for edge in order(wire) for x, z in edge])
        out.append(loops)
    return out


def order(wire):
    """The edges of a wire one after the other, each as a list of (x, z)."""
    left = []
    for e in wire.Edges():
        n = 2 if e.geomType() == 'LINE' else 14
        left.append([(p.x, p.z) for p in e.positions([i / (n - 1) for i in range(n)])])
    out = [left.pop(0)]
    while left:
        end = out[-1][-1]
        for i, e in enumerate(left):
            if near(e[0], end) or near(e[-1], end):
                out.append(left.pop(i) if near(e[0], end) else left.pop(i)[::-1])
                break
        else: raise ValueError(f'the outline has a hole at {end}')
    if not near(out[-1][-1], out[0][0]): raise ValueError('the outline does not close')
    return out


near = lambda a, b: abs(a[0] - b[0]) + abs(a[1] - b[1]) < 1e-4


def outlines(s: Sizes):
    """[(part id, kind, loops)] of the whole cut. Right: through a mounting screw, at 45 degrees. Left: through the brake and the touch board, at 180 degrees."""
    out = []
    for p in parts(s, plain=False):
        kind = 'copper' if p.material == 'copper' else 'bought' if p.how == 'bought' else 'turns' if p.turns else 'still'
        for angle, side in ((45, 1), (180, -1)):
            for loops in cut(p.shape, angle, side): out.append((p.id, kind, loops))
    for angle, side in ((45, 1), (180, -1)):
        for loops in cut(sheet(s), angle, side): out.append(('box', 'sheet', loops))
    return out


def path(loops, X, Y):
    return ''.join('M' + 'L'.join(f'{X(x):.3f} {Y(z):.3f}' for x, z in loop) + 'Z' for loop in loops)


class Paper:
    """A sheet in mm. y runs down."""
    def __init__(self, w, h): self.w, self.h, self.out = w, h, []
    def add(self, text): self.out.append(text)
    def line(self, x1, y1, x2, y2, w=0.18, dash=None, color=INK): self.add(f'<path d="M{x1:.3f} {y1:.3f}L{x2:.3f} {y2:.3f}" stroke="{color}" stroke-width="{w}" fill="none"{f" stroke-dasharray=\"{dash}\"" if dash else ""}/>')
    def text(self, x, y, words, size=2.9, anchor='start', bold=False, turn=0): self.add(f'<text x="{x:.3f}" y="{y:.3f}" font-size="{size}" text-anchor="{anchor}"{" font-weight=\"700\"" if bold else ""}{f" transform=\"rotate({turn} {x:.3f} {y:.3f})\"" if turn else ""}>{escape(words)}</text>')
    def head(self, x, y, a, size=1.6):
        p = [(x, y)] + [(x + size * cos(radians(a + t)), y + size * sin(radians(a + t))) for t in (165, 195)]
        self.add(f'<path d="M{"L".join(f"{u:.3f} {v:.3f}" for u, v in p)}Z" fill="{INK}"/>')
    def across(self, x1, x2, y, words, from1, from2):
        """A size from left to right, with its two thin lines."""
        for x, f in ((x1, from1), (x2, from2)): self.line(x, f, x, y + (1 if y > f else -1), 0.13)
        self.line(x1, y, x2, y); self.head(x1, y, 180); self.head(x2, y, 0); self.text((x1 + x2) / 2, y - 0.9, words, anchor='middle')
    def upright(self, y1, y2, x, words, from1, from2, right=True):
        for y, f in ((y1, from1), (y2, from2)): self.line(f, y, x + (1 if x > f else -1), y, 0.13)
        small = abs(y2 - y1) < 5
        if small: self.line(x, min(y1, y2) - 4, x, max(y1, y2) + 4); self.head(x, min(y1, y2), 90); self.head(x, max(y1, y2), -90)
        else: self.line(x, y1, x, y2); self.head(x, min(y1, y2), -90); self.head(x, max(y1, y2), 90)
        self.text(x + (1.2 if right else -1.2), (y1 + y2) / 2 + 1, words, anchor='start' if right else 'end')
    def point(self, x, y, tx, ty, words, right=True):
        self.line(x, y, tx, ty, 0.15); self.add(f'<circle cx="{x:.3f}" cy="{y:.3f}" r="0.45" fill="{INK}"/>')
        self.text(tx + (1 if right else -1), ty + 1, words, anchor='start' if right else 'end')
    def svg(self): return f'<svg xmlns="http://www.w3.org/2000/svg" width="{self.w}mm" height="{self.h}mm" viewBox="0 0 {self.w} {self.h}" font-family="Helvetica, Arial, sans-serif" fill="{INK}"><rect width="{self.w}" height="{self.h}" fill="#fff"/>' + ''.join(self.out) + '</svg>\n'


def drawing(s: Sizes, date='24 December 2026'):
    scale = 1 if s.wheel <= 215 else 0.8
    P, shapes = Paper(297, 210), outlines(s)
    def paint(X, Y, w, clip=''):
        for id, kind, loops in sorted(shapes, key=lambda o: o[1] == 'copper'):
            edge, wide = (FILL[kind], 0.7) if kind == 'copper' else (INK, w)  # the copper is 0.07 thin: without a wide line nobody sees it
            P.add(f'<path d="{path(loops, X, Y)}" fill="{FILL[kind]}" stroke="{edge}" stroke-width="{wide}" stroke-linejoin="round" fill-rule="evenodd"{clip}/>')
    # ---- the whole wheel
    cx, y0 = 136, 37
    X, Y = (lambda x: cx + x * scale), (lambda z: y0 - z * scale)
    H = s.hole_r + s.mount + 6
    slope = sin(radians(s.lean))
    P.line(X(-H), Y(-s.room), X(H), Y(-s.room), 0.3, '3 1.4')
    P.add(f'<clipPath id="whole"><rect x="{X(-H):.2f}" y="{Y(s.high) - 1:.2f}" width="{2 * H * scale:.2f}" height="{(s.high + s.room) * scale:.2f}"/></clipPath>')
    paint(X, Y, 0.16, ' clip-path="url(#whole)"')
    P.text(X(s.touch_board_x), Y(s.base_low - 9), 'touch board', 2.7, 'middle')
    ring_at = (s.touch_in + s.touch_out) / 2 + 6
    P.point(X(ring_at), Y(s.copper_top), X(ring_at) + 3, Y(-22), 'copper ring, stands still', right=True)
    P.line(cx, Y(s.high) - 4, cx, Y(-s.room) + 3, 0.13, '6 1.2 1 1.2')
    P.across(X(-s.r), X(s.r), Y(s.high) - 9, f'wheel {s.wheel:g}', Y(s.high) - 1, Y(s.high) - 1)
    P.across(X(-s.plate_r), X(s.plate_r), Y(s.high) - 4, f'top {2 * s.plate_r:g}', Y(s.high) - 1, Y(s.high) - 1)
    P.across(X(-s.hole_r), X(s.hole_r), Y(-s.room) + 9, f'hole in the front sheet {2 * s.hole_r:g}', Y(-s.sheet) + 1, Y(-s.sheet) + 1)
    e = X(H) + 6
    P.upright(Y(s.high), Y(0), e, f'{s.high:g}', X(s.r) + 1, X(H) + 1)
    P.upright(Y(0), Y(s.sensor_low - s.solder), e + 9, f'{s.solder - s.sensor_low:.1f}', X(H) + 1, X(s.sensor[2] + 3))
    P.upright(Y(0), Y(-s.room), e + 20, f'{s.room:g}', X(H) + 1, X(H) + 1)
    P.upright(Y(0), Y(s.base_low), X(-H) - 5, f'{-s.base_low:g}', X(-H) - 1, X(-s.base_half) - 1, right=False)
    P.text(X(-H), Y(-s.room) + 4, 'floor of the box', 2.6)
    P.text(10, 9, 'The wheel, cut through the middle', 5, bold=True)
    P.text(10, 14, f'Left: through the brake and the touch board. Right: at 45 degrees, through a mounting screw.', 2.7)
    P.text(287, 9, f'scale {"1 : 1" if scale == 1 else "4 : 5"} on A4', 3, 'end', True)

    # ---- the middle, larger
    k, mx, my = 2, 116, 113
    X2, Y2 = (lambda x: mx + x * k), (lambda z: my - z * k)
    L, R, T, B = -32, 34, s.high + 1, s.sensor_low - s.solder - 0.5
    P.add(f'<clipPath id="middle"><rect x="{X2(L):.2f}" y="{Y2(T):.2f}" width="{(R - L) * k:.2f}" height="{(T - B) * k:.2f}"/></clipPath>')
    P.text(10, 86, f'The middle, {k:g} times larger', 4, bold=True)
    paint(X2, Y2, 0.2, ' clip-path="url(#middle)"')
    P.line(mx, Y2(T) - 2, mx, Y2(B) + 2, 0.13, '6 1.2 1 1.2')
    j, (a, b, w) = s.journal, s.bearing
    right, left = X2(R) + 5, X2(L) - 5
    rows = [(5, s.high - 0.8, 'cap, pushed in'), (30, s.plate_low + 1, 'aluminium top, 3 thick'), (4, s.clamp_low + 2.3, 'screw M5 x 12'), (s.clamp[0] - 2, s.clamp_low + 1, 'clamp disc, steel'), (24, s.web_top - 1.8, 'carrier, printed'), (27, s.seat - 1.5, 'flange of the axle'),
            (b - 1, s.upper - w / 2, 'bearing 61901, 12 x 24 x 6'), (s.tube - 2, -10, 'housing, turned'), (b - 1.5, s.lower + s.spring / 2, 'wave spring, takes out the play'), (b - 1, s.lower - w / 2, 'second bearing, the same'), (7, s.lower_end - 0.5, 'circlip'), (2, s.axle_low + 1.2, 'magnet, glued in'), (1.5, s.chip_top - 0.5, 'sensor chip'), (6, s.sensor_top - 0.8, 'sensor board, wires below')]
    for i, (x, z, words) in enumerate(rows): P.point(X2(x), Y2(z), right, 91 + i * 5.7, words)
    for i, (x, z, words) in enumerate([(-s.plunger[1], s.seat - s.flange[1] - 0.8, 'nose of the brake'), (-s.plunger[1], -7, 'brake, a spring inside'), (-19, -11, 'base plate, 4 thick'), (-15, s.sensor_top + 0.9, 'holder of the sensor')]):
        P.point(X2(x), Y2(z), left, 108 + i * 14, words, right=False)
    P.across(X2(-j), X2(j), Y2(B) + 4, f'{2 * j:g} h6', Y2(s.lower_end) + 1, Y2(s.lower_end) + 1)
    P.across(X2(-b), X2(b), Y2(B) + 8.5, f'{2 * b:g} H7', Y2(s.lower_end) + 1, Y2(s.lower_end) + 1)
    P.across(X2(-s.tube), X2(s.tube), Y2(B) + 13, f'{2 * s.tube:g}', Y2(s.lower_end) + 1, Y2(s.lower_end) + 1)

    # ---- the mounting pattern, from above
    H, m = s.base_half, s.mount_at
    k3 = 52 / (2 * s.hole_r); px, py = 260, 122
    U, V = (lambda x: px + x * k3), (lambda y: py - y * k3)
    P.text(287, 86, 'From above, without the wheel', 4, 'end', True)
    P.add(f'<rect x="{U(-H):.2f}" y="{V(H):.2f}" width="{2 * H * k3:.2f}" height="{2 * H * k3:.2f}" rx="{8 * k3:.2f}" fill="{FILL["still"]}" stroke="{INK}" stroke-width="0.2"/>')
    ringy = lambda r, fill='none', w=0.2, dash='': P.add(f'<circle cx="{px}" cy="{py}" r="{r * k3:.2f}" fill="{fill}" stroke="{INK}" stroke-width="{w}"{f" stroke-dasharray=\"{dash}\"" if dash else ""}/>')
    ringy(s.touch_out, FILL['copper']); ringy(s.touch_in, FILL['still']); ringy(s.flange[0], FILL['turns']); ringy(s.spigot[0], '#fff'); ringy(s.hole_r, dash='2 1')
    for x, y in s.mounts: P.add(f'<circle cx="{U(x):.2f}" cy="{V(y):.2f}" r="{2.2 * k3 + 0.3:.2f}" fill="#fff" stroke="{INK}" stroke-width="0.25"/>')
    P.across(U(-m), U(m), V(-H) + 7, f'{2 * m:g}, 4 x M4', V(-m) + 1, V(-m) + 1)
    P.across(U(-H), U(H), V(-H) + 13, f'base plate {2 * H:g}', V(-H) + 1, V(-H) + 1)
    P.point(U(0), V((s.touch_in + s.touch_out) / 2), px - 6, V(s.hole_r) - 2, 'copper ring')
    P.text(px, V(-H) + 19, 'DJ side below', 2.6, 'middle')

    # ---- words at the foot
    foot = 195
    P.line(10, foot - 5, 287, foot - 5, 0.3)
    for x, fill, words in ((10, 'turns', 'turns with the wheel'), (58, 'still', 'stands still'), (92, 'bought', 'bought part'), (126, 'copper', 'copper, feels the hand'), (174, 'sheet', 'front sheet, part of the box')):
        P.add(f'<rect x="{x}" y="{foot - 2.6}" width="4" height="3" fill="{FILL[fill]}" stroke="{INK}" stroke-width="0.2"/>'); P.text(x + 5.5, foot, words, 2.8)
    P.text(10, foot + 5.5, 'All sizes in mm. Printed at 100 %, the wheel above has its real size.' if scale == 1 else 'All sizes in mm.', 2.8)
    P.text(10, foot + 10, 'The front sheet leans 3 degrees, and the floor does not: towards the DJ the floor comes 5 mm closer at the edge of the wheel.', 2.8)
    P.text(287, foot + 5.5, f'DJ decks, drawn from wheel.py on {date}. A proposal: nothing here was built.', 2.6, 'end')
    return P.svg()


def small(s: Sizes):
    """Only the outlines, as numbers, for a page: { part: { kind, d } } in mm with y down."""
    out = {}
    for id, kind, loops in outlines(s):
        out.setdefault(id, {'kind': kind, 'd': ''})['d'] += path(loops, lambda x: x, lambda z: -z).replace('.000', '')
    return out


if __name__ == '__main__':
    print(drawing(Sizes()), end='')
