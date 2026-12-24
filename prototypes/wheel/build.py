"""Makes every file of the wheel. `build.py --wheel 200 --out folder`"""
import argparse
import json
import re
from pathlib import Path

import cadquery as cq

from draw import drawing, small
from wheel import COLOUR, Sizes, carrier, parts


def interface(s: Sizes):
    """The numbers that the box, the inside and the button board need."""
    H, m = s.base_half, s.mount_at
    return {
        'units': 'mm',
        'origin': 'middle of the wheel, on the top face of the front sheet. x right, y away from the DJ, z up, square to the sheet',
        'wheel': {'diameter': s.wheel, 'top': 2 * s.plate_r, 'above_sheet': s.high},
        'sheet': {'thick': s.sheet, 'hole': 2 * s.hole_r, 'screws': {'thread': 'M4', 'hole': 4.4, 'countersunk': 8.4, 'at': s.mounts}},
        'keep_free': {
            'base plate and spacers': {'x': [-H, H], 'y': [-H, H], 'z': [s.base_low - 1.7, -s.sheet]},
            'sensor': {'x': [-s.cup, s.cup], 'y': [-s.cup, s.cup], 'z': [round(s.sensor_low - s.solder, 2), s.base_low]},
            'brake': {'x': [-s.plunger[1] - 4.1, -s.plunger[1] + 4.1], 'y': [-4, 4], 'z': [round(s.brake_low, 2), s.base_low], 'note': 'a screwdriver reaches it from below'},
            'touch board': {'x': [s.touch_board_x - 13, s.touch_board_x + 13], 'y': [-17, 17], 'z': [s.base_low - 9, s.base_low]},
            'sensor cable': {'x': [-7, 7], 'y': [s.cup, s.cup + 20], 'z': [round(s.sensor_low - s.solder, 2), s.base_low - 1.7], 'note': 'leaves away from the DJ. The holder can be screwed on in four directions'},
        },
        'depth': round(-s.sensor_low + s.solder, 2),
    }


def write(s: Sizes, out: Path):
    out.mkdir(parents=True, exist_ok=True)
    name, list_ = f'wheel-{s.wheel:g}', parts(s)
    whole = cq.Assembly(name=name)
    for p in list_: whole.add(p.shape, name=f'{p.id} {p.name}', color=cq.Color(*COLOUR[p.material]))
    step = out / f'{name}.step'
    whole.export(str(step))
    step.write_text(re.sub(r"(FILE_NAME\('[^']*',')[^']*'", r"\g<1>2026-12-24T00:00:00'", step.read_text(), count=1))  # the same file every time
    for p in list_:
        file = f'{p.id}-{re.sub("[^a-z0-9]+", "-", p.name.lower()).strip("-")}'
        if p.how == 'printed': cq.exporters.export(cq.Workplane(obj=carrier(s, grooves=True).val() if p.id == 'W2' else p.shape), str(out / f'{file}.stl'), tolerance=0.05, angularTolerance=0.2)
        if p.how == 'turned': cq.exporters.export(cq.Workplane(obj=p.shape), str(out / f'{file}.step'))
        if p.how == 'cut': cq.exporters.export(flat(p.shape), str(out / f'{file}.dxf'))
    (out / f'{name}-section.svg').write_text(drawing(s))
    (out / f'{name}-interface.json').write_text(json.dumps(interface(s), indent=1) + '\n')


def flat(shape):
    """The outline of a flat part, for a laser cutter: seen from below, where no edge is broken."""
    return cq.Workplane('XY').add(shape).faces('<Z').wires()


if __name__ == '__main__':
    ask = argparse.ArgumentParser(description=__doc__)
    ask.add_argument('--wheel', type=float, default=Sizes().wheel, help='diameter in mm')
    ask.add_argument('--out', type=Path, default=Path(__file__).parent / 'out')
    ask.add_argument('--page', nargs='*', type=float, help='only print the outlines of these wheels, for a web page')
    told = ask.parse_args()
    if told.page: print(json.dumps({f'{w:g}': {'sizes': {k: getattr(Sizes(wheel=w), k) for k in ('wheel', 'plate_r', 'hole_r', 'mount_at', 'base_half')}, 'parts': small(Sizes(wheel=w))} for w in told.page}))
    else:
        write(Sizes(wheel=told.wheel), told.out)
        print(f'made the files of a {told.wheel:g} mm wheel')
