"""Pictures and paper from the model: exploded views, and A4 pages at full size."""
import base64
from collections import Counter
from html import escape
from math import ceil

import cadquery as cq
import numpy as np

from model import SOUND, Part, Player, block, short, tally

INK, SOFT = '#1d1d1f', '#6e6e73'


# ---- exploded views

def picture(parts, moves, size=(1500, 1500), look=(-0.62, -1.0, 0.62), fine=0.12, up=(0, 0, 1)):
    """Draws parts with shaded faces and dark edges, each moved by moves[key]. Returns the PNG, and for each part a place on the picture where you can see it."""
    import vtk
    from vtk.util.numpy_support import numpy_to_vtk, numpy_to_vtkIdTypeArray, vtk_to_numpy
    vtk.vtkObject.GlobalWarningDisplayOff(); vtk.vtkLogger.SetStderrVerbosity(vtk.vtkLogger.VERBOSITY_OFF)
    ren = vtk.vtkRenderer(); ren.SetBackground(1, 1, 1); shapes = {}
    for q in parts:
        v, f = q.shape.tessellate(fine, 0.25)
        v = np.array([p.toTuple() for p in v]) + np.array(moves.get(q.key, (0, 0, 0))); f = np.array(f); shapes[q.key] = (v, f)
        poly = vtk.vtkPolyData(); pts = vtk.vtkPoints(); pts.SetData(numpy_to_vtk(v, deep=1)); poly.SetPoints(pts)
        cells = vtk.vtkCellArray(); cells.SetCells(len(f), numpy_to_vtkIdTypeArray(np.hstack([np.full((len(f), 1), 3), f]).ravel().astype(np.int64), deep=1)); poly.SetPolys(cells)
        clean = vtk.vtkCleanPolyData(); clean.SetInputData(poly); clean.SetTolerance(1e-6)
        mapper = vtk.vtkPolyDataMapper(); mapper.SetInputData(poly)
        a = vtk.vtkActor(); a.SetMapper(mapper); a.GetProperty().SetColor(*(np.array(q.colour) * 0.85 + 0.15)); a.GetProperty().SetInterpolationToFlat(); a.GetProperty().SetAmbient(0.42); a.GetProperty().SetDiffuse(0.62); ren.AddActor(a)
        e = vtk.vtkFeatureEdges(); e.SetInputConnection(clean.GetOutputPort()); e.BoundaryEdgesOn(); e.FeatureEdgesOn(); e.SetFeatureAngle(28); e.ManifoldEdgesOff(); e.NonManifoldEdgesOff(); e.ColoringOff()
        em = vtk.vtkPolyDataMapper(); em.SetInputConnection(e.GetOutputPort()); em.ScalarVisibilityOff()
        ea = vtk.vtkActor(); ea.SetMapper(em); ea.GetProperty().SetColor(0.11, 0.11, 0.12); ea.GetProperty().SetLineWidth(1.4); ea.GetProperty().SetLighting(False); ren.AddActor(ea)
    vtk.vtkMapper.SetResolveCoincidentTopologyToPolygonOffset()
    # fit the picture tightly: the size of everything as the camera sees it
    n = np.array(look) / np.linalg.norm(look); right = np.cross(up, n); right /= np.linalg.norm(right); top = np.cross(n, right)
    every = np.vstack([v for v, _ in shapes.values()]); u, w, d = every @ right, every @ top, every @ n
    mid = right * (u.min() + u.max()) / 2 + top * (w.min() + w.max()) / 2 + n * (d.min() + d.max()) / 2
    half = max((w.max() - w.min()) / 2, (u.max() - u.min()) / 2 * size[1] / size[0]) * 1.03
    size = (size[0], int(min(size[1], size[1] * (w.max() - w.min()) / 2 * 1.03 / half + 2))); half = max((w.max() - w.min()) / 2 * 1.03, (u.max() - u.min()) / 2 * 1.03 * size[1] / size[0])
    cam = ren.GetActiveCamera(); cam.ParallelProjectionOn(); cam.SetFocalPoint(*mid); cam.SetPosition(*(mid + n * 1500)); cam.SetViewUp(*up); cam.SetParallelScale(half)
    light = vtk.vtkLight(); light.SetLightTypeToCameraLight(); light.SetPosition(-0.5, 0.7, 1); light.SetIntensity(0.95); ren.AddLight(light)
    win = vtk.vtkRenderWindow(); win.SetOffScreenRendering(1); win.SetMultiSamples(8); win.SetSize(*size); win.AddRenderer(ren)
    ren.ResetCameraClippingRange(); win.Render()
    near, far = cam.GetClippingRange()
    z = vtk.vtkFloatArray(); win.GetZbufferData(0, 0, size[0] - 1, size[1] - 1, z); deep = near + vtk_to_numpy(z).reshape(size[1], size[0]) * (far - near)  # distance from the camera
    grab = vtk.vtkWindowToImageFilter(); grab.SetInput(win); grab.ReadFrontBufferOff(); grab.Update()
    png = vtk.vtkPNGWriter(); png.SetInputConnection(grab.GetOutputPort()); png.WriteToMemoryOn(); png.Write(); data = vtk_to_numpy(png.GetResult()).tobytes(); win.Finalize()
    spots, rng = {}, np.random.default_rng(4)
    for key, (v, f) in shapes.items():
        tri = v[f]; area = np.linalg.norm(np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0]), axis=1); m = 4000
        t = tri[rng.choice(len(tri), m, p=area / area.sum())]; r = np.sort(rng.random((m, 2)), axis=1)
        p = t[:, 0] * r[:, :1] + t[:, 1] * (r[:, 1:] - r[:, :1]) + t[:, 2] * (1 - r[:, 1:])
        x = (p - mid) @ right / half * size[1] / 2 + size[0] / 2; y = (p - mid) @ top / half * size[1] / 2 + size[1] / 2
        ix, iy = np.clip(x.astype(int), 2, size[0] - 3), np.clip(y.astype(int), 2, size[1] - 3)
        away = 1500 - (p - mid) @ n
        seen = np.all([abs(deep[iy + a, ix + b] - away) < 2.5 for a, b in ((0, 0), (2, 0), (-2, 0), (0, 2), (0, -2))], axis=0)
        if not seen.any(): seen = abs(deep[iy, ix] - away) < 1.5
        if not seen.any(): continue
        x, y = x[seen], y[seen]; k = np.argmin((x - x.mean()) ** 2 + (y - y.mean()) ** 2); spots[key] = (float(x[k]), float(size[1] - y[k]), int(seen.sum()))
    return data, spots, size


def middle(q: Part):
    b = q.shape.BoundingBox(); return np.array([(b.xmin + b.xmax) / 2, (b.ymin + b.ymax) / 2, (b.zmin + b.zmax) / 2])


def exploded(parts, moves, tags, title, file, size=(1500, 1500), look=(-0.62, -1.0, 0.62), side=530):
    """An SVG with the picture in the middle and numbered names left and right. tags: [(keys, words)]: the best visible one of the keys gets the line."""
    if not tags: side = 40
    png, at, size = picture(parts, moves, size, look)
    row_high = 34; seen = [(max((at[k] for k in keys if k in at), key=lambda s: s[2], default=None), words, keys) for keys, words in tags]
    hidden = [w for s, w, _ in seen if s is None]; seen = [[s[0], s[1], w] for s, w, _ in seen if s]
    seen.sort(key=lambda s: s[0]); cut = len(seen) // 2; cut = max(min(cut, 40), 0); H = max(size[1], row_high * (max(cut, len(seen) - cut) + 1)) + 90; W = size[0] + 2 * side
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {W} {H}" font-family="Helvetica, Arial, sans-serif">', f'<title>{escape(title)}</title>',
           f'<rect width="{W}" height="{H}" fill="#fff"/>', f'<text x="30" y="52" font-size="34" font-weight="600" fill="{INK}">{escape(title)}</text>',
           f'<image x="{side}" y="90" width="{size[0]}" height="{size[1]}" xlink:href="data:image/png;base64,{base64.b64encode(png).decode()}"/>']
    for left, row in ((True, seen[:cut]), (False, seen[cut:])):
        row.sort(key=lambda s: s[1]); ys = []
        for s in row: ys.append(max(s[1] + 90, ys[-1] + row_high if ys else 110))
        if ys and ys[-1] > H - 24:
            ys[-1] = H - 24
            for i in range(len(ys) - 2, -1, -1): ys[i] = min(ys[i], ys[i + 1] - row_high)
        for (x, y, words), ty in zip(row, ys):
            tx = side - 6 if left else W - side + 6; num, _, rest = words.partition(' '); x += side; y += 90
            out.append(f'<path d="M{tx} {ty:.0f}L{x:.0f} {y:.0f}" stroke="#fff" stroke-width="4" fill="none" opacity=".7"/><path d="M{tx} {ty:.0f}L{x:.0f} {y:.0f}" stroke="{SOFT}" stroke-width="1.6" fill="none"/><circle cx="{x:.0f}" cy="{y:.0f}" r="5" fill="{INK}" stroke="#fff" stroke-width="1.5"/>')
            out.append(f'<text x="{tx + (-10 if left else 10)}" y="{ty + 8:.0f}" font-size="24" text-anchor="{"end" if left else "start"}" fill="{INK}"><tspan font-weight="700">{escape(num)}</tspan> {escape(rest)}</text>')
    out.append('</svg>'); open(file, 'w').write('\n'.join(out))
    return hidden


# How far each part moves in each picture. (number, away from its sheet, note); the first of several parts with the same number gets the name
def _up(player, sheet):
    t = player.frame[sheet].wrapped.Transformation(); return np.array([t.Value(r, 3) for r in (1, 2, 3)])


def views(player: Player):
    """The pictures: name, title, parts, moves, names, look."""
    P, f, s, z = player.parts, _up(player, 'field'), _up(player, 'screen'), np.array([0, 0, 1.0])
    out = []
    def view(name, title, pick, shift, look=(-0.62, -1.0, 0.72), skip=()):
        parts = [q for q in P if pick(q) and q.id not in skip]
        moves = {q.key: tuple(np.array(shift(q), dtype=float)) for q in parts}
        tags = []
        for id, same in tally(parts).items():
            if id.endswith('n') or (same[0].module == 'wheel' and id not in ('M1', 'M2')): continue
            tags.append(([x.key for x in same], f'{id} {short(same[0], len(same))}'))
        if any(q.module == 'wheel' for q in parts): tags += [(['W1.0'], 'W the turning part of the wheel'), (['B3.0'], 'B the part of the wheel that stands still')]
        out.append((name, title, parts, moves, tags, look))
    base = {'1': 45, '2': 95, '22': 18, '16': 45, '24': 25, 'F13': 120, 'F17n': 45, 'F12': -30, 'F17': -30, 'C12': -45, '25a': 30, 'F15': -30, 'F15n': 55, '5': 60, '25': 105, '13b': 135, '14': 120}
    view('base', 'The base with what stands on it', lambda q: q.module in ('base', 'above') and q.id != 'F2', lambda q: z * base.get(q.id, 0))
    under = {'C1': 0, 'C12': -25, 'F2': -45, 'F12': -45, 'F15': -45, 'F17': -45}
    view('from-below', 'The base from below: every screw that you reach from there', lambda q: q.id in under, lambda q: z * under[q.id], (-0.55, -0.8, -1.0))
    side = lambda q: np.sign(middle(q)[0]) * np.array([1.0, 0, 0])
    y = np.array([0, 1.0, 0])
    def case(q):
        m = middle(q)
        if q.id == 'F1':
            axis = q.screw['loc'].wrapped.Transformation(); n = np.array([axis.Value(r, 3) for r in (1, 2, 3)])
            back = 150 if n[1] > 0.5 else 0
            return n * (105 if abs(n[0]) > 0.5 else 40) + (y * back if abs(n[1]) > 0.5 else 0) + (-y * 90 if n[1] < -0.5 else 0)
        if q.id in ('C4', 'C5'): return side(q) * 70
        if q.id in ('C9', 'C10', 'C11'): return side(q) * 25
        return {'C2': y * 110, 'C3': -y * 80, 'C1': -z * 80, 'F2': -z * 125, 'C12': -z * 115}.get(q.id, z * 0)
    view('case', 'The case without its two sheets', lambda q: q.id in ('C1', 'C2', 'C3', 'C4', 'C5', 'C8', 'C9', 'C10', 'C11', 'C12', 'F1', 'F2'), case)
    field = {'C6': 0, 'K1': 60, 'K2': 60, 'K3': 60, 'K4': 60, 'K5': 60, 'K6': 60, 'K10': 55, 'F6': 95, 'F7': 95, 'F3': 95, 'F5': 95, 'M2': 95, '19': -35, 'K13': -35, 'K11': -85, '21': -60, 'M1': -25}
    view('field-sheet', 'The field sheet with the wheel and six keys', lambda q: q.module in ('field', 'wheel'), lambda q: f * (field[q.id] if q.id in field else 130 if q.id in ('W1', 'W2', 'W3', 'W4', 'W5') else -115), (-0.7, -1.0, 0.75))
    screen = {'C7': 0, 'K7': 60, 'K8': 60, 'K9': 60, '20': -35, 'F20': -20, '20b': -60, 'F19': 95, 'F19n': -85, 'F6': 95, 'F8': 95, 'F3': 95, 'F5': 95, '19': -35, 'K12': -80, 'F9': -30, '9': -75, '12': -140, 'F10': -175, 'F11': -175}
    view('screen-sheet', 'The screen sheet with the screen and Browse', lambda q: q.module == 'screen', lambda q: s * screen.get(q.id, 0) + (np.array((95, 0, 0)) if q.id in ('20', '20b', 'F20', 'F19n') else 0), (-0.5, -1.0, 0.45))
    wall = {'C2': 0, 'C13': 45, 'F18': 80, '7': 55, 'F14': 100, 'F16': 45, 'F14n': -30, 'F18n': -30, '15': -60, 'F16n': -105, '13': -60}
    view('back-wall', 'The back wall, seen from behind', lambda q: q.module == 'back' or q.id == 'C2', lambda q: y * wall.get(q.id, 0) + (s * 45 if q.id == '13' else 0), (-0.75, 1.0, 0.6))
    whole = {'base': -z * 150, 'above': -z * 60, 'shell': z * 0, 'back': y * 60, 'screen': s * 150 + y * 40, 'field': f * 130 - y * 10, 'wheel': f * 190 - y * 10}
    names = {'C1': 'base', 'C4': 'case', 'C7': 'screen sheet', 'C6': 'field sheet', 'W1': 'wheel', '5': 'test sound card', '1': 'computer', '7': 'sound sockets', '9': 'screen', 'K11': 'tray of the six keys'}
    parts = [q for q in P if q.module in whole and not q.screw and not q.id.endswith('n')]
    out.insert(0, ('whole', 'One player, taken apart into its groups', parts, {q.key: tuple(whole[q.module]) for q in parts}, [([q.key], f'{q.id} {names[q.id]}') for q in parts if q.id in names], (-0.62, -1.0, 0.55)))
    out.insert(0, ('closed', 'One player', [q for q in P if q.module != 'cable'], {}, [], (-0.62, -1.0, 0.9)))
    return out


# ---- paper at full size

A4 = (210.0, 297.0)
EDGE = 10  # what a printer may leave white
LAP = 10  # both pages show this strip
HEAD_ROOM, FOOT_ROOM = 20, 17


def lines(face: cq.Face):
    """Every edge of a flat face: ('circle', x, y, r) or ('path', points), exact to 0.01 mm."""
    out = []
    for wire in [face.outerWire(), *face.innerWires()]:
        edges = wire.Edges()
        if len(edges) == 1 and edges[0].geomType() == 'CIRCLE':
            c = edges[0].arcCenter(); out.append(('circle', c.x, c.y, edges[0].radius())); continue
        for e in edges:
            n = 1 if e.geomType() == 'LINE' else max(8, ceil(e.Length() / 0.8))
            out.append(('path', [p.toTuple()[:2] for p in e.positions([i / n for i in range(n + 1)])]))
    return out


def level(shape, z, up=True):
    """The flat faces of a shape at height z."""
    return [f for f in shape.Faces() if f.geomType() == 'PLANE' and abs(f.Center().z - z) < 1e-3 and abs(abs(f.normalAt().z) - 1) < 1e-6]


def highest(shape):
    """Its uppermost flat faces."""
    flat = [f for f in shape.Faces() if f.geomType() == 'PLANE' and abs(abs(f.normalAt().z) - 1) < 1e-6]
    z = max(f.Center().z for f in flat)
    return [f for f in flat if abs(f.Center().z - z) < 1e-3]


def flat(player: Player):
    """What goes on paper: (part number, title, [(lines, how)], [(x, y, words)])."""
    P, t = {q.id: q for q in reversed(player.parts)}, player.t
    out = []
    for id, sheet, title in (('C6', 'field', 'Field sheet, seen from above'), ('C7', 'screen', 'Screen sheet, seen from above')):
        back = player.frame[sheet].inverse
        shape = P[id].shape.moved(back)
        cut = [x for f in level(shape, -t) for x in lines(f)]
        top = [x for f in level(shape, 0) for x in lines(f) if x[0] == 'circle']; sink = [x for x in top if x[3] < 6]
        caps, words = [], []
        for x in [x for x in cut if x[0] == 'circle' and not any(np.hypot(x[1] - y[1], x[2] - y[2]) < 0.01 for y in top)]:  # a hole that does not go through
            cut.remove(x); sink.append(x); words.append((x[1], x[2] + 5, f'{2 * x[3]:g} wide, from below, 1.5 deep'))
        for q in player.parts:
            if q.module == sheet and q.id.startswith('K') and q.name.startswith(('Cap', 'Browse', 'Tempo')):
                b = q.shape.moved(back); top = highest(b)[0]
                caps += [x for x in lines(top)[:8]]; m = b.BoundingBox(); words.append(((m.xmin + m.xmax) / 2, (m.ymin + m.ymax) / 2 - (12 if q.id in ('K1', 'K2', 'K9', 'K10') else 0), f'{q.id} {q.name.removeprefix("Cap, ")}'.replace(', 46 across', '').replace(' Jump', ' / Jump')))
        if sheet == 'field':
            caps.append(('circle', player.wx, 0, player.wheel.wheel / 2)); words.append((player.wx - 50, 0, f'wheel, {player.wheel.wheel:g} across'))
            x, y = player.fader_at; w, l, *_ = player.s.tempo_cap
            for a in (-50, 50): caps.append(('path', [(x - w / 2, y + a - l / 2), (x + w / 2, y + a - l / 2), (x + w / 2, y + a + l / 2), (x - w / 2, y + a + l / 2), (x - w / 2, y + a - l / 2)]))
        else: words.append((player.data['glassAt'] - 40, 0, player.data['screen']['name']))
        out.append((id, title, [(cut, 'cut'), (sink, 'sink'), (caps, 'cap')], words))
    def part(id, title, loc, words=()):
        out.append((id, title, [([x for f in highest(P[id].shape.moved(loc)) for x in lines(f)], 'cut')], list(words)))
    part('C1', 'Floor, seen from above', cq.Location())
    part('C4', 'Left side, from outside. C5 is the same, turned over', cq.Location(cq.Plane((0, 0, 0), (0, -1, 0), (-1, 0, 0))).inverse)
    part('C2', 'Back wall, seen from behind', cq.Location(cq.Plane((0, 0, 0), (-1, 0, 0), (0, 1, 0))).inverse)
    part('C3', 'Front wall, seen from the front', cq.Location(cq.Plane((0, 0, 0), (1, 0, 0), (0, -1, 0))).inverse)
    return out + small(player)


def small(player: Player):
    """The blocks, the bar and the small plates: every face that gets a hole, side by side."""
    q = {p.key: p for p in player.parts}; s, d = player.s, player.s.drill
    look = lambda x, normal: cq.Location(cq.Plane((0, 0, 0), x, normal)).inverse
    side, front, behind, below = look((0, -1, 0), (-1, 0, 0)), look((1, 0, 0), (0, -1, 0)), look((-1, 0, 0), (0, 1, 0)), look((1, 0, 0), (0, 0, -1))
    slope = {k: f.inverse for k, f in player.frame.items()}
    end = q['C8.0'].shape.intersect(block(-player.e, -player.e + 60, -300, 300, 0, 300).val())
    def sheet(id, title, rows):
        """rows: [[(shape, from where, words)]], from the top of the page down."""
        cut, words, y = [], [], 0.0
        for row in rows:
            seen = []
            for shape, loc, say in row:
                ls = [x for f in highest(shape.moved(loc)) for x in lines(f)]
                pts = np.array([p for l in ls for p in ([(l[1], l[2])] if l[0] == 'circle' else l[1])]); seen.append((ls, pts.min(axis=0), pts.max(axis=0), say))
            y -= max(b[1] - a[1] for _, a, b, _ in seen); x = 0.0
            for ls, a, b, say in seen:
                room = max(b[0] - a[0], 42); dx, dy = x + (room - b[0] + a[0]) / 2 - a[0], y - a[1]
                cut += [('circle', l[1] + dx, l[2] + dy, l[3]) if l[0] == 'circle' else ('path', [(p[0] + dx, p[1] + dy) for p in l[1]]) for l in ls]
                words.append((x + room / 2, y - 5 - 2 * say.count(' / '), say)); x += room + 5
            y -= 20
        return id, title, [(cut, 'cut')], words
    front_, middle, back_ = (q[f'{i}.1'].shape for i in ('C9', 'C10', 'C11'))
    return [
        sheet('C9 C10 C11', 'Left blocks. Right ones: mirror image', [
            [(back_, side, 'C11 from outside / front is right / holes go through'), (back_, behind, 'C11 from behind / holes go through'), (back_, below, f'C11 from below / front is up / {d[0]:g} deep'), (back_, slope['screen'], f'C11 slope on top / front is down / {d[1]:g} deep')],
            [(front_, side, 'C9 from outside / front is right / hole goes through'), (front_, front, f'C9 from the front / {d[2]:g} deep'), (front_, below, f'C9 from below / front is up / {d[0]:g} deep'), (front_, slope['field'], f'C9 slope on top / front is down / {d[1]:g} deep')],
            [(middle, side, 'C10 from outside / hole goes through'), (middle, below, f'C10 from below / {d[0]:g} deep')]]),
        sheet('C8 C13 12 20b', 'One end of the bar, and the small plates', [
            [(q['12.1'].shape, slope['screen'], '12 bar behind the screen, two pieces / holes 3.2')],
            [(end, slope['field'], f'C8 front slope, left end / the bar is {2 * player.e:g} long'), (end, slope['screen'], 'C8 back slope, left end / holes go through'), (end, side, f'C8 end / {d[3]:g} deep')],
            [(q['C13.0'].shape, behind, 'C13 cover / from behind'), (q['20b.0'].shape, slope['screen'], '20b board of Browse, from above / five holes of 1.0')]])]


def paper(player: Player, file, stamp=''):
    """A PDF of A4 pages at full size. Returns what stands where, so that a check can measure it."""
    from reportlab.lib.units import mm
    from reportlab.pdfgen import canvas
    pdf = canvas.Canvas(str(file), invariant=1); pdf.setTitle('One player, full size on A4'); log = []
    sheets = flat(player)
    plan = []
    for id, title, layers, words in sheets:
        pts = [p for ls, _ in layers for l in ls for p in ([(l[1] - l[3], l[2] - l[3]), (l[1] + l[3], l[2] + l[3])] if l[0] == 'circle' else l[1])]
        x0, y0 = np.min(pts, axis=0) - 1; x1, y1 = np.max(pts, axis=0) + 1
        best = None
        for page in (A4, A4[::-1]):
            uw, uh = page[0] - 2 * EDGE, page[1] - 2 * EDGE - HEAD_ROOM - FOOT_ROOM
            nx, ny = (max(1, ceil((x1 - x0 - LAP) / (uw - LAP))), max(1, ceil((y1 - y0 - LAP) / (uh - LAP))))
            if best is None or nx * ny < best[0]: best = (nx * ny, page, uw, uh, nx, ny)
        plan.append((id, title, layers, words, (x0, y0, x1, y1), best))
    total = 1 + sum(p[5][0] for p in plan)
    front(pdf, plan, player, stamp, mm, total); pdf.showPage()
    number = 1
    for id, title, layers, words, (x0, y0, x1, y1), (_, page, uw, uh, nx, ny) in plan:
        gx, gy = x0 - (nx * (uw - LAP) + LAP - (x1 - x0)) / 2, y0 - (ny * (uh - LAP) + LAP - (y1 - y0)) / 2
        for j in reversed(range(ny)):
            for i in range(nx):
                number += 1
                ox, oy = gx + i * (uw - LAP), gy + j * (uh - LAP)  # this point of the part lies in the lower left corner of the drawing on this page
                px, py = EDGE, EDGE + FOOT_ROOM
                pdf.setPageSize((page[0] * mm, page[1] * mm)); pdf.scale(mm, mm)
                pdf.saveState(); clip = pdf.beginPath(); clip.rect(px, py, uw, uh); pdf.clipPath(clip, stroke=0)
                pdf.translate(px - ox, py - oy)
                many = Counter(round(l[3], 3) for ls, how in layers if how == 'cut' for l in ls if l[0] == 'circle')
                for ls, how in sorted(layers, key=lambda l: l[1] != 'cap'):
                    if how == 'cap': pdf.setLineWidth(0.2); pdf.setStrokeGray(0.55); pdf.setDash()
                    if how == 'cut': pdf.setLineWidth(0.18); pdf.setStrokeGray(0); pdf.setDash()
                    if how == 'sink': pdf.setLineWidth(0.12); pdf.setStrokeGray(0.35); pdf.setDash(0.8, 0.8)
                    for l in ls:
                        if l[0] == 'circle':
                            _, x, y, r = l; pdf.circle(x, y, r)
                            if how == 'cut':
                                field = many[round(r, 3)] > 24  # air holes: a small cross and no number
                                k = r * 0.5 if field else min(r + 1.2, 6); pdf.setLineWidth(0.1); pdf.line(x - k, y, x + k, y); pdf.line(x, y - k, x, y + k); pdf.setLineWidth(0.18)
                                pdf.setFont('Helvetica', 2.3); pdf.setFillGray(0.25)
                                if not field and r > 0.7: pdf.drawString(x + min(r, 5) + 0.6, y + min(r, 5) + 0.3, f'{2 * r:.1f}')
                        else:
                            path = pdf.beginPath(); path.moveTo(*l[1][0])
                            for p in l[1][1:]: path.lineTo(*p)
                            pdf.drawPath(path)
                pdf.setDash(); pdf.setFont('Helvetica', 3.4); pdf.setFillGray(0.35)
                for x, y, w in words:
                    for n, bit in enumerate(w.split(' / ')): pdf.drawCentredString(x, y - 1.2 - 4 * n + 2 * w.count(' / '), bit)
                # crosses that lie on both pages, and the line to cut along
                pdf.setLineWidth(0.12); pdf.setStrokeGray(0.2)
                for a in range(1, nx):
                    x = gx + a * (uw - LAP) + LAP / 2
                    pdf.setDash(2, 2); pdf.line(x, gy, x, gy + ny * uh); pdf.setDash()
                    for b in range(ny):
                        for f in (0.12, 0.5, 0.88): cross(pdf, x, gy + b * (uh - LAP) + f * uh)
                for b in range(1, ny):
                    y = gy + b * (uh - LAP) + LAP / 2
                    pdf.setDash(2, 2); pdf.line(gx, y, gx + nx * uw, y); pdf.setDash()
                    for a in range(nx):
                        for f in (0.12, 0.5, 0.88): cross(pdf, gx + a * (uw - LAP) + f * uw, y)
                pdf.restoreState()
                pdf.setLineWidth(0.1); pdf.setStrokeGray(0.8); pdf.rect(px, py, uw, uh)
                pdf.setFillGray(0); pdf.setFont('Helvetica-Bold', 5); pdf.drawString(EDGE, page[1] - EDGE - 5, f'{id}  {title}')
                pdf.setFont('Helvetica', 3); pdf.drawRightString(page[0] - EDGE - 12, page[1] - EDGE - 5, stamp)
                pdf.setFont('Helvetica', 3.4); pdf.drawString(EDGE, page[1] - EDGE - 11, f'Print at 100 %, never "fit to page". Page {number} of {total}. This is piece {i + 1} of {nx} from the left, {ny - j} of {ny} from the top.')
                pdf.setFont('Helvetica', 3); pdf.setFillGray(0.35); pdf.drawString(EDGE, page[1] - EDGE - 16, ('Black: outline and holes. The number at a hole is the drill. 2.5 is for an M3 thread.' if ' ' in id else 'Black: cut or drill. Dashed: countersink. Grey: what you see on top. The number at a hole is its diameter.') + (f' All small holes in rows: {2 * max(many, key=many.get):.1f}.' if max(many.values(), default=0) > 24 else ''))
                bars(pdf, EDGE + 2, EDGE + 3, page)
                # which piece this is
                k = 9 / max(nx, ny); bx, by = page[0] - EDGE - nx * k, page[1] - EDGE - ny * k
                for a in range(nx):
                    for b in range(ny):
                        here = (a, b) == (i, j); pdf.setFillGray(0.2 if here else 1); pdf.setStrokeGray(0.2); pdf.setLineWidth(0.15); pdf.rect(bx + a * k, by + b * k, k, k, fill=1)
                log.append({'page': number, 'part': id, 'size': page, 'corner on paper': (px, py), 'point of the part there': (round(float(ox), 4), round(float(oy), 4)), 'window': (uw, uh)})
                pdf.showPage()
    pdf.save()
    return {'pages': log, 'parts': {id: {'lines': layers, 'box': [round(float(v), 3) for v in box]} for id, _, layers, _, box, _ in plan}}


def cross(pdf, x, y): pdf.line(x - 3, y, x + 3, y); pdf.line(x, y - 3, x, y + 3); pdf.circle(x, y, 1.2)


def bars(pdf, x, y, page):
    """100 mm across at the foot of the page and 100 mm up its right edge."""
    pdf.setStrokeGray(0); pdf.setFillGray(0); pdf.setLineWidth(0.2)
    pdf.line(x, y, x + 100, y); pdf.setFont('Helvetica', 3)
    for i in range(11): pdf.line(x + i * 10, y, x + i * 10, y + (4 if i % 5 == 0 else 2.5))
    pdf.drawString(x + 103, y, 'this line must be exactly 100 mm long, and the one on the right too')
    a, b = page[0] - EDGE + 2, 60
    pdf.line(a, b, a, b + 100)
    for i in range(11): pdf.line(a, b + i * 10, a + (4 if i % 5 == 0 else 2.5) / 2, b + i * 10)


def front(pdf, plan, player, stamp, mm, total):
    s = player.s
    pdf.setPageSize((A4[0] * mm, A4[1] * mm)); pdf.scale(mm, mm); pdf.setFillGray(0)
    pdf.setFont('Helvetica-Bold', 9); pdf.drawString(20, 265, 'One player, full size on A4')
    y = 252
    def say(text, bold=False, size=4.2, gap=7):
        nonlocal y
        pdf.setFont('Helvetica-Bold' if bold else 'Helvetica', size); pdf.drawString(20, y, text); y -= gap
    say(f'Front edge {s.front:g} mm high. Screen {s.screen} inch. Wheel {s.wheel:g} mm. {stamp}{"." if stamp else ""}')
    say(f'Sound: {SOUND[s.sound]}.')
    say('This is a study. The screen, the front edge and several bought parts are not settled.'); y -= 4
    say('Before you use a page', True)
    for l in ('1. Print at 100 %. Switch off "fit to page" and "scale to fit".', '2. Lay a steel ruler on the two lines of 100 mm: at the foot and on the right of every page.', '    If one is not 100 mm long, do not use the page.', '3. Cut one page along the dashed line, lay it on its neighbour, and put cross on cross.', '4. Tape the pages on card for a hand test. Cut the wheel, the caps and the screen out of the', '    leftovers and glue them on top.', '5. Do not drill metal from these pages before the bought parts are measured. See PARTS.md.'): say(l)
    y -= 4; say('What is on the pages', True)
    n = 2
    for id, title, _, _, box, best in plan:
        say(f'{id}  {title}.  {box[2] - box[0] - 2:.1f} x {box[3] - box[1] - 2:.1f} mm.  Pages {n} to {n + best[0] - 1}' if best[0] > 1 else f'{id}  {title}. Page {n}'); n += best[0]
    bars(pdf, EDGE + 2, EDGE + 3, A4)


def measure(file, log, dpi=254):
    """Turns the pages into pictures, as a printer does, and measures them: the two lines of 100 mm, and where the holes lie. 254 dots per inch are 10 per mm."""
    import subprocess, tempfile
    from pathlib import Path
    from PIL import Image
    out = {'bars': [], 'holes': [], 'worst hole': 0.0}; k = dpi / 25.4
    with tempfile.TemporaryDirectory() as d:
        subprocess.run(['pdftoppm', '-r', str(dpi), '-gray', str(file), f'{d}/p'], check=True)
        for f, page in zip(sorted(Path(d).glob('p*'))[1:], log['pages']):
            a = np.array(Image.open(f)) < 128; high = a.shape[0]
            row = a[int(high - (EDGE + 3) * k) - 3:int(high - (EDGE + 3) * k) + 4, :int((EDGE + 2 + 100.6) * k)]; x = np.nonzero(row[row.sum(axis=1).argmax()])[0]
            c = int((page['size'][0] - EDGE + 2) * k); col = a[int(high - 160.6 * k):int(high - 59.4 * k), c - 3:c + 4]; y = np.nonzero(col[:, col.sum(axis=0).argmax()])[0]
            out['bars'].append((round((x[-1] - x[0]) / k, 2), round((y[-1] - y[0]) / k, 2)))
            (px, py), (ox, oy), (uw, uh) = page['corner on paper'], page['point of the part there'], page['window']
            for ls, how in log['parts'][page['part']]['lines']:
                for l in ls:
                    if how != 'cut' or l[0] != 'circle' or not 1.2 < l[3] < 2.3: continue
                    u, v = l[1] - ox + px, l[2] - oy + py
                    if not (px + 4 < u < px + uw - 4 and py + 4 < v < py + uh - 4): continue
                    # the ring of the hole, seen along the four slanted directions, where no cross lies
                    offs = []
                    for t in (45, 135, 225, 315):
                        q = np.arange(l[3] - 0.6, l[3] + 0.6, 0.05); xs = u + q * np.cos(np.radians(t)); ys = v + q * np.sin(np.radians(t))
                        hit = a[np.clip((high - ys * k).astype(int), 0, high - 1), np.clip((xs * k).astype(int), 0, a.shape[1] - 1)]
                        offs.append(abs(q[hit] - l[3]).min() if hit.any() else 9)
                    out['holes'].append(max(offs))
    out['worst hole'] = round(float(max(out['holes'])), 2); out['holes'] = len(out['holes'])
    return out


def web(player: Player, file, fine=0.4):
    """The shapes for a drawing in a browser: one list of triangles and one list of dark edges for each part, in steps of 0.05 mm."""
    import json
    from pathlib import Path
    _, _, parts, moves, *_ = next(v for v in views(player) if v[0] == 'whole')
    parts = [q for q in parts if q.id not in ('A2b', 'A3b', 'S3', 'S5', 'B2', 'B6')]  # too small to see
    out = []
    for q in parts:
        v, f = q.shape.tessellate(fine, 0.5); v = np.round(np.array([p.toTuple() for p in v]) * 20).astype(np.int16); f = np.array(f)
        points, at = np.unique(v, axis=0, return_inverse=True); f = at.reshape(-1)[f]
        f = f[(f[:, 0] != f[:, 1]) & (f[:, 1] != f[:, 2]) & (f[:, 0] != f[:, 2])]
        normal = np.cross(points[f[:, 1]].astype(float) - points[f[:, 0]], points[f[:, 2]].astype(float) - points[f[:, 0]]); size = np.linalg.norm(normal, axis=1); f, normal = f[size > 0], normal[size > 0] / size[size > 0, None]
        sides = {}
        for i, tri in enumerate(f):
            for a, b in ((0, 1), (1, 2), (2, 0)): sides.setdefault((min(tri[a], tri[b]), max(tri[a], tri[b])), []).append(i)
        edge = [k for k, t in sides.items() if len(t) != 2 or normal[t[0]] @ normal[t[1]] < 0.8]
        pack = lambda a, kind: base64.b64encode(np.array(a, dtype=kind).tobytes()).decode()
        out.append({'id': q.id, 'name': short(q, 1), 'group': q.module, 'colour': [round(c, 2) for c in q.colour], 'away': [round(float(m), 1) for m in moves[q.key]], 'p': pack(points, '<i2'), 'f': pack(f, '<u2'), 'e': pack(edge, '<u2')})
    Path(file).write_text(json.dumps(out, separators=(',', ':')))
    return sum(len(o['f']) // 16 for o in out)
