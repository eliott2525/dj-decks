"""Draws the 3D pictures of the build manual from the CAD model of the player (hardware/player).

    uv run --with cadquery==2.8.0 --with pillow --with scipy hardware/manual/draw.py            all pictures
    uv run ... hardware/manual/draw.py 3.2 4.5                                                   only these steps

steps.ts says what each picture shows. New parts are coral, parts that are already there are grey.
It asks the model for its shapes once and keeps them in --keep, until the model changes. --player and --keep choose other folders.
"""
import argparse, base64, hashlib, io, json, os, subprocess, sys
from math import cos, radians, sin
from pathlib import Path

import numpy as np

HERE = Path(__file__).resolve().parent
OUT = HERE / 'out' / 'drawings'
CORAL, GREY, GHOST, WOOD = (0.98, 0.52, 0.40), (0.905, 0.91, 0.92), (0.97, 0.97, 0.975), (0.95, 0.88, 0.74)
INK, SOFT = '#1d1d1f', '#6e6e73'
WIDE, BIG = 1040, 2  # width of a picture in dots, and how much larger it is drawn first


# ---- the shapes

def shapes(player: Path, keep: Path):
    """Every part as triangles, by its key ('F1.3'), and the two slopes of the sheets."""
    sources = [player / 'model.py', player / 'place.ts', player.parents[1] / 'prototypes/wheel/wheel.py', *sorted((player.parent / 'inside').glob('*.ts'))]
    mark = hashlib.sha256(b''.join(p.read_bytes() for p in sources)).hexdigest()[:12]
    file = keep / f'shapes-{mark}.npz'
    if not file.exists():
        sys.path.insert(0, str(player))
        from model import Player
        p = Player(); arrays, about = {}, {}
        for q in p.parts:
            v, f = q.shape.tessellate(0.12, 0.2)
            arrays[f'v:{q.key}'] = np.array([a.toTuple() for a in v], np.float32); arrays[f'f:{q.key}'] = np.array(f, np.int32)
            about[q.key] = {'id': q.id, 'name': q.name, 'module': q.module, 'source': q.source, 'note': q.note}
        lean = {k: f['tilt'] for k, f in p.b['frames'].items()}
        arrays['about'] = np.array(json.dumps({'mark': mark, 'parts': about, 'lean': lean}))
        keep.mkdir(parents=True, exist_ok=True); np.savez_compressed(file, **arrays)
    z = np.load(file); about = json.loads(str(z['about']))
    return about, {k: (z[f'v:{k}'], z[f'f:{k}']) for k in about['parts']}


def apart(about, mesh):
    """The two screws S5 and their nuts are one shape in the model. Here the nuts, which come from the other side, get a key of their own."""
    v, f = mesh['S5.0']; a = radians(about['lean']['field']); up, back = v @ np.array([0, -sin(a), cos(a)]), v @ np.array([0, cos(a), sin(a)])
    x, y, z = v[f][:, :, 0].mean(1), back[f].mean(1), up[f]; split = (v[:, 0].min() + v[:, 0].max()) / 2, (back.min() + back.max()) / 2
    side = v[:, 0] > split[0] if np.ptp(v[:, 0]) > np.ptp(back) else back > split[1]; far = np.zeros(len(f))
    for s in (False, True): m, k = side == s, side[f[:, 0]] == s; far[k] = np.hypot(x[k] - (v[m, 0].min() + v[m, 0].max()) / 2, y[k] - (back[m].min() + back[m].max()) / 2)
    nut = (far > 1.6) & (z.max(1) < up.min() + 2.2); tip = z.max(1) < up.min() + 2.2; mesh['S5.0'], mesh['S5n.0'] = (v, f[~tip]), (v, f[nut])  # a nut is 1.8 high, a screw 5. The tip of the screw is inside the nut
    if not nut.any() or nut.all(): raise SystemExit('draw.py: the screws and nuts of S5 look different now')
    # triangles of a key may only use points of that key: the arrows start in the middle of them
    for k in ('S5.0', 'S5n.0'): a, b = mesh[k]; use, new = np.unique(b, return_inverse=True); mesh[k] = (a[use], new.reshape(-1, 3))
    about['parts']['S5n.0'] = {**about['parts']['S5.0'], 'id': 'S5n'}


def pick(about, words):
    """'C4' takes all parts with that number, 'F1.3' one of them, '@shell' a whole group."""
    out = []
    for w in words:
        hit = [k for k, p in about['parts'].items() if k == w or p['id'] == w or (w[0] == '@' and p['module'] == w[1:])]
        if not hit: raise SystemExit(f'draw.py: the model has no part {w}')
        out += [k for k in hit if k not in out]
    return out


# ---- one picture

def look(v, f, tri_part, eye, up, span, mid, w, h):
    """Paints the triangles three times: whose they are, which way they face, how far away."""
    import vtk
    from vtk.util.numpy_support import numpy_to_vtk, numpy_to_vtkIdTypeArray, vtk_to_numpy
    a, b, c = v[f[:, 0]], v[f[:, 1]], v[f[:, 2]]
    n = np.cross(b - a, c - a); size = np.linalg.norm(n, axis=1); size[size == 0] = 1; n = n / size[:, None]
    code = np.zeros((len(f), 3), np.uint8); t = tri_part + 1
    code[:, 0], code[:, 1] = t % 256, t // 256
    poly = vtk.vtkPolyData(); pts = vtk.vtkPoints(); pts.SetData(numpy_to_vtk(v.astype(np.float32), deep=1)); poly.SetPoints(pts)
    cells = vtk.vtkCellArray(); cells.SetData(3, numpy_to_vtkIdTypeArray(f.ravel().astype(np.int64), deep=1)); poly.SetPolys(cells)
    m = vtk.vtkPolyDataMapper(); m.SetInputData(poly); m.SetScalarModeToUseCellData(); m.SetColorModeToDirectScalars()
    actor = vtk.vtkActor(); actor.SetMapper(m); actor.GetProperty().LightingOff()
    ren = vtk.vtkRenderer(); ren.SetBackground(0, 0, 0); ren.AddActor(actor)
    win = vtk.vtkRenderWindow(); win.SetOffScreenRendering(1); win.SetMultiSamples(0); win.SetSize(w, h); win.AddRenderer(ren)
    cam = ren.GetActiveCamera(); cam.ParallelProjectionOn(); cam.SetFocalPoint(*mid); cam.SetPosition(*(mid + eye * 2000)); cam.SetViewUp(*up)
    cam.SetParallelScale(span / 2); cam.SetClippingRange(1000, 3000)

    def shoot(colours):
        s = numpy_to_vtk(colours, deep=1); s.SetName('c'); poly.GetCellData().SetScalars(s); poly.Modified(); win.Render()
        g = vtk.vtkWindowToImageFilter(); g.SetInput(win); g.SetInputBufferTypeToRGB(); g.ReadFrontBufferOff(); g.Update()
        return vtk_to_numpy(g.GetOutput().GetPointData().GetScalars()).reshape(h, w, 3)[::-1]
    whose = shoot(code).astype(int); whose = whose[..., 0] + 256 * whose[..., 1]
    faces = shoot(((n + 1) * 127.5).round().astype(np.uint8)) / 127.5 - 1
    g = vtk.vtkWindowToImageFilter(); g.SetInput(win); g.SetInputBufferTypeToZBuffer(); g.Update()
    deep = vtk_to_numpy(g.GetOutput().GetPointData().GetScalars()).reshape(h, w)[::-1] * 2000
    return whose, faces, deep


def paint(whose, faces, deep, colour, new, toward, light, dot):
    """Soft shading, a thick line around each part, a thin one along its edges."""
    from scipy.ndimage import maximum_filter
    lit = 0.80 + 0.20 * np.clip(faces @ light, 0, 1) + 0.03 * (faces @ toward)
    out = np.where(whose[..., None] > 0, colour[whose] * np.clip(lit, 0, 1.03)[..., None], 1.0)
    border, crease = np.zeros(whose.shape, bool), np.zeros(whose.shape, bool)
    slope = 1.5 * dot / np.clip(np.abs(faces @ toward), 0.12, 1)
    for ax in (0, 1):
        a = [slice(None)] * 2; b = [slice(None)] * 2; a[ax] = slice(1, None); b[ax] = slice(None, -1); a, b = tuple(a), tuple(b)
        other = whose[a] != whose[b]; both = (whose[a] > 0) & (whose[b] > 0)
        jump = np.abs(deep[a] - deep[b]) > 0.5 + np.maximum(slope[a], slope[b])
        turn = (faces[a] * faces[b]).sum(-1) < 0.86
        border[a] |= other; crease[a] |= ~other & both & (jump | turn)
    ink = np.zeros(whose.shape + (1,)); strong = new[whose]
    wide = maximum_filter(border, 3); ink[wide] = 0.80; ink[crease & ~wide] = 0.42
    ink = np.where(strong[..., None], ink, ink * 0.72)
    return out * (1 - ink) + np.array([0.11, 0.11, 0.12]) * ink


def palette():
    """The same colours for every picture: each colour from light to dark, and each of these mixed with the ink of a line or with the paper."""
    from PIL import Image
    ink, some = np.array([0.11, 0.11, 0.12]), [np.ones(3) * (1 - 0.89 * i / 11) for i in range(12)]
    for c in (CORAL, GREY, GHOST, WOOD):
        for lit in (0.78, 0.84, 0.90, 0.96, 1.03):
            full = np.clip(np.array(c) * lit, 0, 1)
            some += [full * (1 - m) + ink * m for m in (0, 0.14, 0.28, 0.42, 0.58, 0.74)] + [(full + 1) / 2]
    im = Image.new('P', (1, 1)); im.putpalette([int(round(x * 255)) for c in some for x in c]); return im


def picture(step, about, mesh):
    s = step['draw']; lean = about['lean']
    now, old, ghost = pick(about, s.get('now', [])), pick(about, s.get('old', [])), pick(about, s.get('ghost', []))
    hide = set(pick(about, s.get('hide', []))); now = [k for k in now if k not in hide]; old = [k for k in old if k not in now and k not in hide]
    ghost = [k for k in ghost if k not in now + old]
    keys = now + old + ghost
    by, tip = {k: np.zeros(3) for k in keys}, {}
    for m in s.get('move', []):
        d = np.array(m.get('by', (0, 0, 0)), float)
        if m.get('on'): a = radians(lean[m['on']]); d = np.array([d[0], d[1] * cos(a) - d[2] * sin(a), d[1] * sin(a) + d[2] * cos(a)])
        for k in pick(about, m['parts']):
            if k not in by: continue
            wheel = about['parts'][k]['module'] == 'wheel' and not m.get('on')
            by[k] = by[k] + (np.array([d[0], d[1] - d[2] * sin(radians(lean['field'])), d[2] * cos(radians(lean['field'])) + d[1] * sin(radians(lean['field']))]) if wheel else d)
            if 'tip' in m: tip[k] = m['tip']
    v, f, who, at = [], [], [], 0; props = s.get('props', [])
    for i, k in enumerate(keys):
        a, b = mesh[k]
        if k in tip:  # turned up around a line from left to right
            (y0, z0), e = tip[k]['at'], -radians(tip[k]['by']); y, z = a[:, 1] - y0, a[:, 2] - z0; a = np.column_stack([a[:, 0], y0 + y * cos(e) - z * sin(e), z0 + y * sin(e) + z * cos(e)])
        v.append(a + by[k]); f.append(b + at); who.append(np.full(len(b), i)); at += len(a)
    for i, (x0, x1, y0, y1, z0, z1) in enumerate(props):  # wood and books
        a = np.array([[x, y, z] for x in (x0, x1) for y in (y0, y1) for z in (z0, z1)], float); v.append(a); b = np.array([[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1], [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]])
        f.append(b + at); who.append(np.full(len(b), len(keys) + i)); at += len(a)
    turn, high = s.get('view', [-35, 35]); a, e = radians(turn), radians(high)  # turn 0 looks from the DJ, high 90 from straight above, -90 from below
    eye = np.array([sin(a) * cos(e), -cos(a) * cos(e), sin(e)]); up0 = np.array([-sin(a) * sin(e), cos(a) * sin(e), cos(e)]); right = np.cross(up0, eye)
    frame = np.vstack([a for k, a in zip(keys, v) if not s.get('near') or k in pick(about, s['near'])] + v[len(keys):])
    # the picture also holds the places where moved parts go to
    if not s.get('near'): frame = np.vstack([frame] + [mesh[k][0] for k in now if by[k].any()])
    px, py = frame @ right, frame @ up0; pad = s.get('room', 1.06)
    w_mm, h_mm = np.ptp(px) * pad, np.ptp(py) * pad; mid = right * (px.max() + px.min()) / 2 + up0 * (py.max() + py.min()) / 2 + eye * float((np.vstack(v) @ eye).mean())
    f, who = np.vstack(f), np.concatenate(who)
    shape = min(max(h_mm / w_mm, 0.42), s.get('tall', 0.72)); w, h = WIDE * BIG, int(WIDE * shape) * BIG
    span = max(h_mm, w_mm * h / w)
    whose, faces, deep = look(np.vstack(v), f, who, eye, up0, span, mid, w, h)
    colour = np.array([(1, 1, 1)] + [CORAL if k in now else GREY if k in old else GHOST for k in keys] + [WOOD] * len(props)); new = np.array([False] + [k in now for k in keys] + [False] * len(props))
    light = right * -0.35 + up0 * 0.75 + eye * 0.55; light /= np.linalg.norm(light)
    img = paint(whose, faces, deep, colour, new, eye, light, span / h)
    from PIL import Image
    im = Image.fromarray((np.clip(img, 0, 1) * 255).astype(np.uint8)).resize((w // BIG, h // BIG), Image.LANCZOS)
    im = im.quantize(palette=palette(), dither=Image.Dither.NONE); data = io.BytesIO(); im.save(data, 'PNG', optimize=True)
    W, H, scale = w // BIG, h // BIG, h / BIG / span
    flat = lambda p: ((p - mid) @ right * scale + W / 2, H / 2 - (p - mid) @ up0 * scale)
    return data.getvalue(), W, H, flat, whose, keys, now, by


# ---- numbers and arrows on top

def label(id):
    """The number that is printed for a shape: the balls and rings of a bearing are one part, and so is a screw with its nut."""
    return {'A2i': 'A2', 'A2o': 'A2', 'A2b': 'A2', 'A3i': 'A3', 'A3o': 'A3', 'A3b': 'A3', '25a': '25', '13b': '13'}.get(id, id[:-1] if id[0] in 'FS' and id[-1] == 'n' else id)

def spot(whose, i):
    """The dot of part i that is furthest from its edge, and how many dots of it are seen."""
    from scipy.ndimage import distance_transform_edt
    ys, xs = np.nonzero(whose == i)
    if not len(ys): return None
    y0, x0 = max(ys.min() - 1, 0), max(xs.min() - 1, 0); small = np.pad(whose[y0:ys.max() + 2, x0:xs.max() + 2] == i, 1)
    d = distance_transform_edt(small); y, x = np.unravel_index(d.argmax(), d.shape)
    return (x + x0 - 1) / BIG, (y + y0 - 1) / BIG, len(ys) / BIG ** 2


def svg(step, about, mesh):
    data, W, H, flat, whose, keys, now, by = picture(step, about, mesh)
    s = step['draw']; seen, names, quiet = {}, {}, set(s.get('quiet', []))
    if '@all' in quiet: quiet = {about['parts'][k]['id'] for k in keys}
    for i, k in enumerate(keys):
        raw = about['parts'][k]['id']; id = label(raw)
        if raw in quiet and raw not in s.get('name', []): continue
        if k in now or id in s.get('name', []):
            at = spot(whose, i + 1)
            if at and (id not in seen or at[2] > seen[id][2]): seen[id] = at
            if k in now and raw[-1] != 'n': names[id] = names.get(id, 0) + 1
    for id in ('A2', 'A3', '13', '25'):
        if id in names: names[id] = 1
    # one shape in the model can stand for a few parts: the step says how many
    names = {i: step['count'].get(i, c) if about['parts'].get(f'{i}.0', about['parts'].get(i, {})).get('module') == 'wheel' else step['take'].get(i, c) if c == 1 else c for i, c in names.items()}
    want = list(names) + [n for n in s.get('name', []) if n not in names]
    gone = [i for i in want if i not in seen]
    # the numbers must be readable on paper: about 6 points, however small the picture is printed
    zoom = 1.0
    for _ in range(6): zoom = min(2.3, max(1.0, 2.1 / 19 / min(step['wide'] / (W + 248 * zoom), step['high'] / H)))
    side, over = round(124 * zoom), []
    # arrows from a moved part to its place, one for each group that moves together
    done = set()
    for k in now:
        if not by[k].any() or about['parts'][k]['id'] in quiet or len(done) > 40: continue
        v = mesh[k][0]; c = (v.max(0) + v.min(0)) / 2; a, b = flat(c + by[k]), flat(c); far = np.hypot(a[0] - b[0], a[1] - b[1])
        if far < 26: continue
        cell = (round(a[0] / 14), round(a[1] / 14))
        if cell in done: continue
        done.add(cell); over.append(f'<path class="way" d="M{a[0]:.1f} {a[1]:.1f}L{b[0]:.1f} {b[1]:.1f}"/>')
    tags = {'l': [], 'r': []}
    for i in want:
        if i in seen: tags['l' if seen[i][0] < W / 2 else 'r'].append(i)
    while len(tags['l']) > len(tags['r']) + 2: j = max(tags['l'], key=lambda i: seen[i][0]); tags['l'].remove(j); tags['r'].append(j)
    while len(tags['r']) > len(tags['l']) + 2: j = min(tags['r'], key=lambda i: seen[i][0]); tags['r'].remove(j); tags['l'].append(j)
    step_y = 40 * zoom; high = max(H, max(len(t) for t in tags.values()) * step_y + 20 * zoom); down = (high - H) / 2
    for where, list_ in tags.items():
        list_.sort(key=lambda i: seen[i][1]); edge_y = 24 * zoom; ys = [max(edge_y, min(high - edge_y, seen[i][1] + down)) for i in list_]
        for _ in range(200):
            for a in range(len(ys) - 1):
                gap = step_y - (ys[a + 1] - ys[a])
                if gap > 0: ys[a] -= gap / 2; ys[a + 1] += gap / 2
            if ys: d = max(0, edge_y - ys[0]); ys = [y + d for y in ys]; d = max(0, ys[-1] - (high - edge_y)); ys = [y - d for y in ys]
        for i, y in zip(list_, ys):
            n = names.get(i, 0); word = i + (f' × {n}' if n > 1 else ''); wide = (20 + 11.5 * len(word)) * zoom
            x = side - 12 * zoom - wide if where == 'l' else side + W + 12 * zoom; ax, ay = seen[i][0] + side, seen[i][1] + down
            edge = x + wide if where == 'l' else x; new = i in names
            over.append(f'<g data-id="{i}" data-count="{n}" class="{"new" if new else "old"}"><path class="line" d="M{edge:.0f} {y:.0f}L{ax:.1f} {ay:.1f}"/><circle class="dot" cx="{ax:.1f}" cy="{ay:.1f}" r="{3.6 * zoom:.1f}"/>'
                        f'<rect x="{x:.0f}" y="{y - 16 * zoom:.0f}" width="{wide:.0f}" height="{32 * zoom:.0f}" rx="{16 * zoom:.0f}"/><text x="{x + wide / 2:.0f}" y="{y + 6.5 * zoom:.0f}">{word}</text></g>')
    over = [o.replace('<path class="way"', f'<path class="way" transform="translate({side} {down:.0f})"') for o in over]
    for m in s.get('marks', []):
        x, y = flat(np.array(m['at'], float)); wide = (22 + 12 * len(m['text'])) * zoom
        over.append(f'<g data-mark="{m["text"]}"><rect x="{x + side - wide / 2:.0f}" y="{y + down - 17 * zoom:.0f}" width="{wide:.0f}" height="{34 * zoom:.0f}" rx="{17 * zoom:.0f}" style="fill:#d6452b;stroke:#fff;stroke-width:2"/><text x="{x + side:.0f}" y="{y + down + 7 * zoom:.0f}" style="fill:#fff">{m["text"]}</text></g>')
    full = W + 2 * side
    text = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {full} {high:.0f}" data-step="{step["id"]}" data-model="{about["mark"]}" font-family="Helvetica, Arial, sans-serif">'
            f'<style>.line{{stroke:{INK};stroke-width:{1.5 * zoom ** .5:.2f};fill:none}}.dot{{fill:{INK};stroke:#fff;stroke-width:1.2}}.new rect{{fill:{INK}}}.new text{{fill:#fff}}.old rect{{fill:#fff;stroke:{SOFT};stroke-width:1.5}}.old text{{fill:{INK}}}'
            f'text{{font-size:{19 * zoom:.1f}px;font-weight:600;text-anchor:middle}}.way{{stroke:{INK};stroke-width:{2 * zoom ** .5:.2f};stroke-dasharray:7 6;fill:none;marker-end:url(#tip)}}</style>'
            f'<defs><marker id="tip" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path d="M0 0L10 5L0 10z" fill="{INK}"/></marker></defs>'
            f'<image x="{side}" y="{down:.0f}" width="{W}" height="{H}" href="data:image/png;base64,{base64.b64encode(data).decode()}"/>{"".join(over)}</svg>\n')
    return text, gone, len(data)


if __name__ == '__main__':
    a = argparse.ArgumentParser(); a.add_argument('steps', nargs='*'); a.add_argument('--player', type=Path, default=HERE.parent / 'player'); a.add_argument('--keep', type=Path, default=HERE / 'out' / 'keep'); a.add_argument('--revision', default='', help='the commit of the model, when --player is a copy without git'); a = a.parse_args()
    git = lambda *w: subprocess.run(['git', '-C', str(a.player), *w], capture_output=True, text=True).stdout.strip()
    revision = a.revision or git('log', '-1', '--format=%h', '--', '.') + ('+' if git('status', '--porcelain', '--', '.') else '')  # + means: changed after that commit
    about, mesh = shapes(a.player.resolve(), a.keep.resolve()); apart(about, mesh)
    said = subprocess.run(['bun', str(HERE / 'pictures.ts')], capture_output=True, text=True)
    if said.returncode: raise SystemExit(said.stderr)
    OUT.mkdir(parents=True, exist_ok=True); bad = 0
    # the parts of the model, for the lists of the manual and for the check: number, name, and how many there are
    parts = {}
    for k, p in about['parts'].items():
        i = label(p['id']); q = parts.setdefault(i, {'name': p['name'], 'count': 0, 'module': p['module'], 'source': p['source'], 'note': p['note']}); q['count'] += p['id'] == i
    (OUT.parent / 'parts.json').write_text(json.dumps({'model': about['mark'], 'revision': revision, 'parts': parts}, indent=1) + '\n')
    for step in json.loads(said.stdout):
        if a.steps and step['id'] not in a.steps: continue
        text, gone, size = svg(step, about, mesh); (OUT / f'{step["id"]}.svg').write_text(text)
        print(step['id'], f'{size // 1024} KB', f'NOT SEEN: {" ".join(gone)}' if gone else ''); bad += bool(gone)
    sys.exit(bool(bad))
