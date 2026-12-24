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
    c = Checker(Player()); clean = c.all(); bad = 0
    print(f'without mistakes: {len(clean)} faults'); bad += bool(clean)
    for f in clean: print('  ', f)
    f1 = c.parts['F13.2'].screw['loc'].toTuple()[0]
    odd = Checker(Player(Sizes(move={'K1': (8, 0)}, vent_floor=(2.5, 6.5))))
    tries = [
        ('a key switch 1 to the side', again(c, moved(c, '19.4', 1)), 'inside', 'INSIDE'),
        ('the test sound card 3 to the left', again(c, moved(c, '5.0', -3)), 'inside', 'INSIDE'),
        ('a cap 0.4 nearer to the edge of its hole', again(c, moved(c, 'K5.0', 0.4)), 'close', 'TOO NEAR'),
        ('Browse hangs 1 straight down, and presses on the edge of its hole', again(c, moved(c, '20.0', 0, 0, -1)), 'inside', 'INSIDE'),
        ('Browse hangs 1 below its sheet, square to it', again(c, moved(c, '20.0', 0, 0.375, -0.927)), 'held', 'LOOSE'),
        ('a corner block is forgotten', again(c, {'C9.1': None, 'C9.2': None}), 'held', 'LOOSE'),
        ('a screw of 12 at the joint instead of 8', again(c, longer(c, 'F5.1', 12)), 'threads', 'THREAD'),
        ('a screw of 12 at a corner instead of 16', again(c, longer(c, 'F3.1', 12)), 'threads', 'THREAD'),
        ('a post stands over a screw of the computer', again(c, extra(rod(f1[0], f1[1], 3, f1[2] + 12, f1[2] + 20))), 'tools', 'TOOL'),
        ('a ledge under the floor', again(c, extra(block(-152, -148, -20, 20, 1, 3.9), 'shell')), 'moves', 'MOVE'),
        ('a post through the hole of the wheel plate', again(c, extra(block(-60, -56, 20, 24, 7, 64), 'shell')), 'inside', 'INSIDE'),
        ('a box where the power plug comes out', again(c, extra(block(-16, -6, 140, 150, 13, 19))), 'rooms', 'ROOM'),
        ('a box on a cable', again(c, extra(block(40, 50, 4, 9, 7.2, 30))), 'rooms', 'CABLE'),
        ('Cue 8 nearer to the wheel', odd, 'hands', 'HAND'),
        ('small air holes in the floor', odd, 'air', 'AIR')]
    for name, d, what, word in tries:
        d.faults = []; getattr(d, what)(); hit = [f for f in d.faults if f.startswith(word)]
        print(f'{"found " if hit else "MISSED"}  {name}: {hit[0] if hit else d.faults[:2]}'); bad += not hit
    print(f'{len(tries)} mistakes, {"all found" if not bad else "NOT all right"}')
    return bad


if __name__ == '__main__': sys.exit(main())
