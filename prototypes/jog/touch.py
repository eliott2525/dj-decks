"""Estimate hover coupling in the proposed stack. This does not model a touch IC."""

import json
from pathlib import Path

import numpy as np
from scipy import sparse
from scipy.sparse.linalg import splu

# Millimetres. Replace the four strips with an annulus of similar area.
parts = {p["id"]: p["box"] for p in json.loads(Path("dist/parts.json").read_text())}
metal_r, _, top = parts["01"][3:]
metal_base = parts["01"][2]
_, rim_r, plastic_top = parts["02"][3:]
gap = plastic_top - 4
inner = 37
outer = np.sqrt(inner**2 + (4 * 25 * 75 - 4 * 2.5**2) / np.pi)
assert abs(gap - 1.6) < 1e-5 and metal_r == 75 and rim_r == 95


def grid(points, step):
    result = [points[0]]
    for a, b, h in zip(points[:-1], points[1:], step, strict=True):
        result.extend(np.linspace(a, b, 1 + int(np.ceil((b - a) / h - 1e-8)))[1:])
    return np.array(result)


def capacitance(relative, hover=None):
    """Solve the axisymmetric field for two conductors at unit potential in turn."""
    r = grid([0, inner, 45, outer, metal_r, 89, rim_r, 110, 200, 500], [2, 1, 1, 1, 1, 1, 1, 5, 20])
    z = grid(
        [
            -400,
            -120,
            -11,
            -5,
            0,
            0.08,
            gap,
            plastic_top,
            metal_base,
            top,
            top + 2,
            top + 5,
            top + 35,
            80,
            200,
            500,
        ],
        [30, 8, 1, 0.5, 0.08, 0.2, 0.4, 0.2, 0.4, 0.25, 0.25, 1, 3, 10, 25],
    )
    # Each cell supplies dielectric-weighted fluxes to its four edges.
    dr, dz = np.diff(r)[:, None], np.diff(z)[None, :]
    rc, zc = r[:-1, None] + dr / 2, z[None, :-1] + dz / 2
    plastic = (
        ((rc < rim_r) & (zc > gap) & (zc < plastic_top))
        | ((rc > 89) & (rc < rim_r) & (zc > -11) & (zc < gap))
        | ((rc < 73) & (zc > -5) & (zc < 0))
    )
    adhesive = (rc < metal_r) & (zc > plastic_top) & (zc < metal_base)
    eps = np.where(plastic, relative, np.where(adhesive, 3.0, 1.0))
    nodes = np.arange(r.size * z.size).reshape(r.size, z.size)
    rows, cols, values = [], [], []

    def edges(a, b, w):
        rows.extend([a, b, a, b])
        cols.extend([a, b, b, a])
        values.extend([w, w, -w, -w])

    radial = np.pi * rc * eps * dz / dr
    edges(nodes[:-1, :-1], nodes[1:, :-1], radial)
    edges(nodes[:-1, 1:], nodes[1:, 1:], radial)
    edges(nodes[:-1, :-1], nodes[:-1, 1:], np.pi * eps * (rc**2 - r[:-1, None] ** 2) / dz)
    edges(nodes[1:, :-1], nodes[1:, 1:], np.pi * eps * (r[1:, None] ** 2 - rc**2) / dz)
    matrix = sparse.csr_matrix(
        (np.ravel(values), (np.ravel(rows), np.ravel(cols))), shape=(nodes.size, nodes.size)
    )
    rr, zz = np.repeat(r, z.size), np.tile(z, r.size)
    copper = (rr >= inner) & (rr <= outer) & (zz >= 0) & (zz <= 0.08)
    plate = (rr <= metal_r) & (zz >= metal_base) & (zz <= top)
    ground = (rr == 500) | (zz == -400) | (zz == 500)
    if hover is not None:
        ground |= (rr <= 45) & (zz >= top + hover) & (zz <= top + hover + 30)
    free = ~(copper | plate | ground)
    solve = splu(matrix[free][:, free].tocsc())
    potentials = np.column_stack([copper, plate]).astype(float)
    potentials[free] = solve.solve(-(matrix[free] @ potentials))
    charge = matrix @ potentials * 8.854e-3  # vacuum permittivity, pF/mm
    c = np.vstack([charge[copper].sum(axis=0), charge[plate].sum(axis=0)])
    assert np.allclose(c, c.T) and np.linalg.det(c) > 0
    floating = c[0, 0] - c[0, 1] * c[1, 0] / c[1, 1]
    return floating, c[0, 0]


if __name__ == "__main__":
    for relative in (2.0, 2.9):
        idle, contact = capacitance(relative)
        far, near = [capacitance(relative, h)[0] for h in (5, 2)]
        assert idle < far < near < contact
        print(
            "PETG",
            relative,
            "idle pF, then increase at 5 mm, 2 mm, grounded contact:",
            np.round([idle, far - idle, near - idle, contact - idle], 2),
        )
