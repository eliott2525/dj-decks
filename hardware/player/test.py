"""Puts mistakes into the model on purpose. The check must find every one of them, and nothing in the model without mistakes."""
import copy
import sys

import cadquery as cq

from check import Checker, mesh
from model import Part, Player, Sizes, block, one, rod


def again(c, change):
    """The same checker with a few parts changed (or taken out with None), without building everything again."""
    d = copy.copy(c); d.parts, d.m, d.faults, d.facts = dict(c.parts), dict(c.m), [], {}
    for key, part in change.items():
        if part is None: del d.parts[key], d.m[key]
        else: d.parts[key] = part; d.m[key] = mesh(part.shape)
    return d


def moved(c, key, x=0, y=0, z=0):
    q = copy.copy(c.parts[key]); q.shape = q.shape.moved(cq.Location(cq.Vector(x, y, z))); return {key: q}


def longer(c, key, long, r=1.5):
    q = copy.copy(c.parts[key]); q.screw = {**q.screw, 'long': long}; q.shape = one(cq.Workplane('XY').circle(r).extrude(-long)).moved(q.screw['loc']); return {key: q}


def extra(shape, module='base'): return {'X1.0': Part('X1', 0, 'Something that does not belong here', one(shape), module, ('C1',))}


def main():
    c = Checker(Player()); clean = c.all() if len(sys.argv) < 2 else []; bad = 0
    print(f'without mistakes: {len(clean)} faults'); bad += bool(clean)
    for f in clean: print('  ', f)
    f1 = c.parts['F13.2'].screw['loc'].toTuple()[0]
    odd = Checker(Player(Sizes(move={'K1': (8, 0)}, vent_floor=(2.5, 6.5))))
    odd_plan = again(c, {}); odd_plan.p = Player(Sizes(front=43))
    tries = [
        ('a key switch 1 to the side', again(c, moved(c, '19.4', 1)), 'inside', 'INSIDE'),
        ('the test sound card 3 to the left', again(c, moved(c, '5.0', -3)), 'inside', 'INSIDE'),
        ('a cap 0.4 nearer to the edge of its hole', again(c, moved(c, 'K5.0', 0.4)), 'close', 'TOO NEAR'),
        ('Browse hangs 1 straight down, and presses on the edge of its hole', again(c, moved(c, '20.0', 0, 0, -1)), 'inside', 'INSIDE'),
        ('the board of Browse hangs 1 below its spacers, square to the sheet', again(c, moved(c, '20b.0', 0, 0.375, -0.927)), 'held', 'LOOSE'),
        ('no screw holds the floor', again(c, {f'F2.{i}': None for i in range(1, 7)}), 'fixed', 'FIXED'),
        ('one screw of a tray is forgotten', again(c, {'F6.3': None}), 'fixed', 'FIXED'),
        ('the wheel has no screws', again(c, {'M2.0': None}), 'fixed', 'FIXED'),
        ('a nut is forgotten', again(c, {'F19n.1': None}), 'fixed', 'FIXED'),
        ('a floor screw 1 too long: it still fits, but no tap cuts that deep', again(c, longer(c, 'F2.1', 9)), 'threads', 'THREAD'),
        ('a corner block is forgotten', again(c, {'C9.1': None, 'C9.2': None}), 'held', 'LOOSE'),
        ('a screw of 16 in the end of the bar instead of 8', again(c, longer(c, 'F1.9', 16)), 'threads', 'THREAD'),
        ('a screw of 12 at a corner instead of 16', again(c, longer(c, 'F3.1', 12)), 'threads', 'THREAD'),
        ('a post stands over a screw of the computer', again(c, extra(rod(f1[0], f1[1], 3, f1[2] + 12, f1[2] + 20))), 'tools', 'TOOL'),
        ('a ledge under the floor', again(c, extra(block(-152, -148, -20, 20, 1, 3.9), 'shell')), 'moves', 'MOVE'),
        ('a post through the hole of the wheel plate', again(c, extra(block(-60, -56, 20, 24, 7, 64), 'shell')), 'inside', 'INSIDE'),
        ('a box where the power plug comes out', again(c, extra(block(-16, -6, 140, 150, 13, 19))), 'rooms', 'ROOM'),
        ('a box on a cable', again(c, extra(block(40, 50, 4, 9, 7.2, 30))), 'rooms', 'CABLE'),
        ('the cap of 4 beat 0.35 to the side: free on top, but it rubs on its switch', again(c, moved(c, 'K5.0', 0.35)), 'moves', 'MOVE'),
        ('the plan of the inside finds a fault', odd_plan, 'plan', 'PLAN'),
        ('Cue 8 nearer to the wheel', odd, 'hands', 'HAND'),
        ('small air holes in the floor', odd, 'air', 'AIR')]
    tries = [t for t in tries if len(sys.argv) < 2 or sys.argv[1] in t[0]]  # test.py bar: only the mistakes with this word
    for name, d, what, word in tries:
        d.faults = []; getattr(d, what)(); hit = [f for f in d.faults if f.startswith(word)]
        print(f'{"found " if hit else "MISSED"}  {name}: {hit[0] if hit else d.faults[:2]}'); bad += not hit
    print(f'{len(tries)} mistakes, {"all found" if not bad else "NOT all right"}')
    return bad


if __name__ == '__main__': sys.exit(main())
