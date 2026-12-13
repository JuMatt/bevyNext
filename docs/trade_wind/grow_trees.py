"""Grows the island's trees, shrubs and fern thickets: crowns built as real canopy is, seen from the
air as from a branch.

A crown is a dome of *lobes* (the foliage of one limb, 1 to 3 m), each a cluster of *sprigs'*
heads (30 to 60 cm), as a distance field. Everything else is made from that one field, so that
near and far are the same tree:

- *leaves* (near): sprigs of leaves set on its surface, each a folded leaf with the outline of its
  kind (`SHAPES`) and the photograph of a real one (Poly Haven's island trees, CC0), or a frond of
  leaflets; and behind them a *core*, the same surface a forearm further in: what is seen between
  leaves is more foliage. Each leaf in 20, in 12, in 6 and in 2 triangles, one outline sampled more
  and more coarsely and always as large; and all in patches of a few hundred neighbours, in
  order of how far out of the crown's surface they stand: with distance a patch loses its leaves
  one after the other from the end of that order, each shrinking into its stem, those first that
  the surface hides as it comes in, and those left grow (`MeshletMesh::from_foliage`);
- *shell* (far): its surface itself, closed, with the share of the sky each point sees baked in,
  drawn with the foliage tile below. It comes in behind the leaves before the first of them goes,
  and is all there is left once they are a pixel long: no holes, no shards, and it simplifies down
  to a few dozen triangles;
- *form* (far): two small pictures of that surface, seen from all sides at once from the crown's
  foot (a hemisphere unfolded on a square): which way each point of it faces and how open it is; and
  its own tone, how far out it stands and whether on a head or in a crease between two. Whatever is
  left of the shell's triangles at half a kilometre, its lobes are shaded as they were grown;
- *wood*: a trunk, limbs to the lobes, branches to the sprigs' heads.

A *foliage tile* per kind of leaf: some square metres of the same leaves, several deep, seen from
straight above: albedo, how open each point is, normal, height. Seamless. And two *canopy tiles*, a
patch of the island's wood (192 m) and one of its ferns and shrubs (48 m), planted with these same
plants and seen from above: what the land is drawn with past the last real ones.

Writes assets/trade_wind/grown/<name>.glb (wood, leaves), <name>.leaves, <name>.shell, <name>.stout (how many of
the wood's triangles are not twigs'), forms/<name>_{a,b}.png,
forms.bin (their sizes), tiles/*.png, atlas_*.png.
Usage, from the repository's root: python3 docs/trade_wind/grow_trees.py [name ...]   (numpy, scipy, numba, scikit-image, Pillow)
(names: the plants', `tiles`, `canopy`, `tops`; none: all)"""
import json, os, struct, sys, time
import numpy as np
import numba as nb
from PIL import Image
from scipy import ndimage
from scipy.spatial import cKDTree

ROOT = "assets/trade_wind"
OUT = f"{ROOT}/grown"
BANDS = 8

to_linear = lambda c: np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
to_srgb = lambda c: np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055)

# `leaf`: which leaves (`LEAVES`). `radius`, `crown` (its height above its widest level), `under`
# (below it), `trunk` (the widest level's height over the ground), in metres. `lobe`, `head`: the
# spacing of the lobes and of the sprigs' heads. `flat`: how flat the dome's top is (2 an
# ellipsoid, more a table). `uneven`: how far from round. `sprigs`: metres between sprigs.
SPECIES = {
    # the great dark domes of the valleys and slopes (mape, mango)
    "Mape_A": dict(leaf="broad", seed=1, radius=7.2, crown=5.6, under=2.6, trunk=9.0, lobe=2.5, head=0.85, flat=2.3, uneven=0.16, sprigs=0.34),
    "Mape_B": dict(leaf="broad", seed=2, radius=6.2, crown=6.4, under=3.0, trunk=8.2, lobe=2.2, head=0.8, flat=2.1, uneven=0.2, sprigs=0.34),
    "Mape_C": dict(leaf="broad", seed=3, radius=8.2, crown=5.2, under=2.2, trunk=10.0, lobe=2.8, head=0.9, flat=2.5, uneven=0.2, sprigs=0.36),
    # purau: lower, paler, sprawling, its foliage near the ground
    "Purau_A": dict(leaf="purau", seed=11, radius=5.0, crown=3.6, under=2.2, trunk=3.4, lobe=1.9, head=0.7, flat=2.2, uneven=0.24, sprigs=0.3),
    "Purau_B": dict(leaf="purau", seed=12, radius=4.2, crown=4.0, under=2.0, trunk=3.6, lobe=1.7, head=0.7, flat=2.0, uneven=0.26, sprigs=0.3),
    "Purau_C": dict(leaf="purau", seed=13, radius=5.8, crown=3.2, under=1.9, trunk=3.0, lobe=2.1, head=0.75, flat=2.5, uneven=0.28, sprigs=0.32),
    # albizia: wide, thin umbrellas on pale limbs above the rest
    "Albizia_A": dict(leaf="feather", seed=21, radius=9.5, crown=2.6, under=0.7, trunk=15.0, lobe=2.9, head=0.95, flat=2.4, uneven=0.26, sprigs=0.42, layers=True),
    "Albizia_B": dict(leaf="feather", seed=22, radius=8.0, crown=3.0, under=0.8, trunk=13.5, lobe=2.6, head=0.9, flat=2.2, uneven=0.3, sprigs=0.42, layers=True),
    # the small trees between them
    "Small_A": dict(leaf="broad", seed=31, radius=3.0, crown=3.4, under=1.8, trunk=3.2, lobe=1.4, head=0.62, flat=2.0, uneven=0.2, sprigs=0.3),
    "Small_B": dict(leaf="purau", seed=32, radius=2.6, crown=2.6, under=1.6, trunk=2.4, lobe=1.25, head=0.6, flat=2.0, uneven=0.24, sprigs=0.28),
    "Small_C": dict(leaf="broad", seed=33, radius=3.4, crown=3.0, under=1.6, trunk=2.8, lobe=1.5, head=0.65, flat=2.2, uneven=0.24, sprigs=0.3),
    # the shrubs of ridges and steep slopes, foliage to the ground
    "Scrub_A": dict(leaf="scrub", seed=41, radius=2.2, crown=1.5, under=0.6, trunk=0.35, lobe=0.95, head=0.42, flat=2.0, uneven=0.3, sprigs=0.2),
    "Scrub_B": dict(leaf="scrub", seed=42, radius=1.7, crown=1.7, under=0.5, trunk=0.3, lobe=0.85, head=0.4, flat=1.9, uneven=0.3, sprigs=0.2),
    "Scrub_C": dict(leaf="scrub", seed=43, radius=2.8, crown=1.2, under=0.5, trunk=0.25, lobe=1.05, head=0.45, flat=2.3, uneven=0.34, sprigs=0.22),
    # thickets of false staghorn fern (anuhe, Dicranopteris): low, rounded, bright
    "Fern_A": dict(leaf="fern", seed=51, radius=3.8, crown=0.95, under=0.5, trunk=0.05, lobe=1.05, head=0.44, flat=2.2, uneven=0.42, sprigs=0.28),
    "Fern_B": dict(leaf="fern", seed=52, radius=3.0, crown=1.15, under=0.5, trunk=0.05, lobe=0.95, head=0.42, flat=2.0, uneven=0.4, sprigs=0.28),
}

# `size`: a leaf's length in metres, from and to. `wide`: its breadth beside the photograph's (a
# frond's); a leaf's is in its shape (`SHAPES`).
# `count`: leaves on a sprig. `green`: their mean albedo (linear), and `seen`: the cut out
# leaves' beside it. `droop`: how far they hang.
# `gloss`: their roughness. `tile`: the foliage tile's side in metres.
LEAVES = {
    "broad": dict(source="broad", size=(0.21, 0.33), area=0.301, count=7, green=(0.038, 0.060, 0.022), seen=(1.033, 1.028, 1.11), droop=0.35, tile=9.0),
    "purau": dict(source="broad", size=(0.17, 0.26), area=0.472, count=6, green=(0.064, 0.094, 0.032), seen=(1.045, 1.044, 1.15), droop=0.45, tile=7.5),
    "feather": dict(source="feather", size=(0.42, 0.64), wide=1.0, count=7, green=(0.060, 0.086, 0.034), droop=0.25, tile=9.0),
    "scrub": dict(source="broad", size=(0.1, 0.165), area=0.288, count=8, green=(0.060, 0.078, 0.029), seen=(1.029, 1.027, 1.11), droop=0.2, tile=5.0),
    "fern": dict(source="feather", size=(0.3, 0.48), wide=0.85, count=6, green=(0.106, 0.116, 0.037), droop=0.5, tile=5.0),
}
LAYERS = list(LEAVES)


# ---- the crown as a distance field -----------------------------------------------------------

def smooth_noise(rng, waves=10, low=0.6, high=2.2):
    """A smooth random field over directions or places, about -1 to 1."""
    k = rng.standard_normal((waves, 3)); k *= rng.uniform(low, high, (waves, 1)) / np.linalg.norm(k, axis=1, keepdims=True)
    phase = rng.uniform(0, 2 * np.pi, waves)
    return lambda p: np.sin(p @ k.T * 2.0 + phase).sum(1) / np.sqrt(waves / 2) * 0.6


def spread(points, spacing, rng):
    """A subset of `points`, in random order, no two closer than `spacing` (an array or one)."""
    order = rng.permutation(len(points))
    spacing = np.broadcast_to(spacing, len(points))
    tree = cKDTree(points)
    taken, blocked = [], np.zeros(len(points), bool)
    for i in order:
        if blocked[i]:
            continue
        taken.append(i)
        blocked[tree.query_ball_point(points[i], spacing[i])] = True
    return np.array(taken)


def sphere_points(n):
    k = np.arange(n) + 0.5
    y = 1 - 2 * k / n
    a = np.pi * (1 + 5 ** 0.5) * k
    r = np.sqrt(1 - y * y)
    return np.c_[r * np.cos(a), y, r * np.sin(a)]


def grow_balls(spec, rng):
    """The crown's lobes and their heads: centres, radii, and each head's lobe. The crown's
    widest level is at y = 0."""
    d = sphere_points(6000)
    R, up, under, flat = spec["radius"], spec["crown"], spec["under"], spec["flat"]
    high = np.where(d[:, 1] > 0, up, under)
    # (a superellipsoid: `flat` over 2 squares its shoulders)
    level = (np.hypot(d[:, 0], d[:, 2]) / R) ** flat + (np.abs(d[:, 1]) / high) ** flat
    p = d * (level ** (-1 / flat))[:, None]
    n = np.c_[np.sign(p[:, 0]) * np.abs(p[:, 0]) / R ** 2, p[:, 1] / high ** 2, np.sign(p[:, 2]) * np.abs(p[:, 2]) / R ** 2]
    n /= np.linalg.norm(n, axis=1, keepdims=True)
    bulge = smooth_noise(rng)(d)
    grow = 1 + spec["uneven"] * bulge
    p = p * np.c_[grow, 1 + 0.6 * (grow - 1), grow]
    if spec.get("layers"):
        # (umbrellas: lobes at two or three levels, each flat)
        p[:, 1] += 0.5 * smooth_noise(rng, low=0.8, high=1.6)(d * 1.5) * up
    # Few lobes underneath: nothing grows in the shade of its own crown
    keep = p[:, 1] > -under * rng.uniform(0.5, 1.0, len(p))
    p, n = p[keep], n[keep]
    size = spec["lobe"] * rng.uniform(0.6, 1.45, len(p))
    i = spread(p, size, rng)
    lobes, lobe_n, lobe_r = p[i], n[i], size[i] * 0.68
    lobe_r = np.minimum(lobe_r, 0.45 * min(up + under, 2 * R))
    # (each set in by part of itself, some standing out, some sunk: the crown's dark hollows)
    lobes = lobes - lobe_n * (lobe_r * rng.uniform(0.25, 1.35, len(i)))[:, None]
    squash = np.array([1.0, 0.62 if spec.get("layers") else 0.86, 1.0])
    heads, head_r, head_lobe = [], [], []
    unit = sphere_points(260)
    for k, (c, m, r) in enumerate(zip(lobes, lobe_n, lobe_r)):
        u = unit[(unit @ m > -0.35) | (unit[:, 1] > 0.5)]
        q = c + u * r * squash
        # (heads of every size, the small ones crowding in between the large)
        gap = spec["head"] * rng.lognormal(0.0, 0.38, len(q)).clip(0.45, 1.8)
        j = spread(q, gap, rng)
        rr = gap[j] * rng.uniform(0.42, 0.66, len(j))
        heads.append(c + (q[j] - c) * (1 + rng.uniform(-0.14, 0.12, (len(j), 1)))); head_r.append(rr); head_lobe.append(np.full(len(j), k))
    return lobes, lobe_r, np.vstack(heads), np.concatenate(head_r), np.concatenate(head_lobe)


@nb.njit(fastmath=True)
def splat(field, lo, voxel, c, r, squash, soft):
    """The union of balls into a distance field, edges between them a little rounded."""
    nx, ny, nz = field.shape
    for b in range(len(c)):
        reach = r[b] + 0.7
        i0 = max(int((c[b, 0] - reach - lo[0]) / voxel), 0); i1 = min(int((c[b, 0] + reach - lo[0]) / voxel) + 2, nx)
        j0 = max(int((c[b, 1] - reach - lo[1]) / voxel), 0); j1 = min(int((c[b, 1] + reach - lo[1]) / voxel) + 2, ny)
        k0 = max(int((c[b, 2] - reach - lo[2]) / voxel), 0); k1 = min(int((c[b, 2] + reach - lo[2]) / voxel) + 2, nz)
        for i in range(i0, i1):
            x = lo[0] + i * voxel - c[b, 0]
            for j in range(j0, j1):
                y = (lo[1] + j * voxel - c[b, 1]) / squash
                for k in range(k0, k1):
                    z = lo[2] + k * voxel - c[b, 2]
                    d = ((x * x + y * y + z * z) ** 0.5 - r[b]) * (squash if squash < 1 else 1.0)
                    e = field[i, j, k]
                    h = max(soft - abs(d - e), 0.0) / soft
                    field[i, j, k] = min(d, e) - h * h * soft * 0.25


def crown_field(spec, rng):
    lobes, lobe_r, heads, head_r, head_lobe = grow_balls(spec, rng)
    voxel = float(np.clip(spec["radius"] / 40, 0.075, 0.17))
    lo = np.minimum(heads.min(0), lobes.min(0)) - 1.2
    hi = np.maximum(heads.max(0), lobes.max(0)) + 1.2
    size = np.ceil((hi - lo) / voxel).astype(int)
    field = np.full(size, 0.75, np.float32)
    flat = 0.62 if spec.get("layers") else 0.86
    splat(field, lo, voxel, lobes, lobe_r * 0.98, flat, 0.12)
    splat(field, lo, voxel, heads, head_r, 0.85, 0.16)
    if not spec.get("layers"):
        # The inside is solid: what is seen between two lobes is foliage further in
        g = [lo[a] + np.arange(size[a]) * voxel for a in range(3)]
        high = np.where(g[1] > 0, spec["crown"], spec["under"])
        e = np.sqrt((g[0][:, None, None] / spec["radius"]) ** 2 + (g[1] / high)[None, :, None] ** 2 + (g[2][None, None, :] / spec["radius"]) ** 2)
        field = np.minimum(field, ((e - 0.74) * min(spec["radius"], spec["crown"])).astype(np.float32))
    # Foliage is not smooth at a hand's breadth, nor at an arm's
    for wide, deep in ((0.42, 0.1), (0.2, 0.07), (0.1, 0.04)):
        wide, deep = wide * spec["head"] / 0.8, deep * spec["head"] / 0.8
        n = ndimage.gaussian_filter(rng.standard_normal(size).astype(np.float32), max(wide / voxel, 0.6))
        field = field + n / n.std() * deep
    return dict(field=field, lo=lo, voxel=voxel, lobes=lobes, lobe_r=lobe_r, heads=heads, head_r=head_r, head_lobe=head_lobe)


@nb.njit(fastmath=True)
def sample(s, x, y, z):
    nx, ny, nz = s.shape
    if x < 0 or y < 0 or z < 0 or x >= nx - 1.001 or y >= ny - 1.001 or z >= nz - 1.001:
        return 0.7
    i, j, k = int(x), int(y), int(z)
    fx, fy, fz = x - i, y - j, z - k
    a = (s[i, j, k] * (1 - fx) + s[i + 1, j, k] * fx) * (1 - fy) + (s[i, j + 1, k] * (1 - fx) + s[i + 1, j + 1, k] * fx) * fy
    b = (s[i, j, k + 1] * (1 - fx) + s[i + 1, j, k + 1] * fx) * (1 - fy) + (s[i, j + 1, k + 1] * (1 - fx) + s[i + 1, j + 1, k + 1] * fx) * fy
    return a * (1 - fz) + b * fz


@nb.njit(fastmath=True, parallel=True)
def openness(s, lo, voxel, p, n, reach, floor):
    """The share of the sky each point sees past its own crown, weighted as light falls on it. The
    neighbours' crowns count as a wall up to `floor`, where the sky begins."""
    out = np.zeros(len(p), np.float32)
    rays = 48
    for a in nb.prange(len(p)):
        seen = 0.0; total = 0.0
        for r in range(rays):
            c = (r + 0.5) / rays; s_ = (1 - c * c) ** 0.5; f = r * 2.399963
            dx = s_ * np.cos(f); dz = s_ * np.sin(f); dy = c
            w = dx * n[a, 0] + dy * n[a, 1] + dz * n[a, 2]
            w = max(w, 0.0) + 0.12
            total += w
            t = 0.22; clear = 1.0
            while t < reach:
                x = p[a, 0] + dx * t + n[a, 0] * 0.1; y = p[a, 1] + dy * t + n[a, 1] * 0.1; z = p[a, 2] + dz * t + n[a, 2] * 0.1
                d = sample(s, (x - lo[0]) / voxel, (y - lo[1]) / voxel, (z - lo[2]) / voxel)
                if d < 0.0:
                    clear = 0.0
                    break
                t += max(d, 0.12)
            # (towards the horizon the canopy around closes the view of what lies low in it)
            rise = (p[a, 1] - floor) / 3.0 + dy * 2.2
            seen += w * clear * min(max(0.25 + rise, 0.0), 1.0)
        out[a] = seen / total
    return out


# ---- meshes ----------------------------------------------------------------------------------

def surface(c, soft):
    """The crown's surface: vertices, normals, triangles. The normals are the surface's over some
    `soft` metres: single bumps are the foliage tile's to shade, and a coarse level of detail that
    kept the normal of whichever bump each of its vertices came from looked like crumpled paper."""
    from skimage import measure
    v, f, _, _ = measure.marching_cubes(c["field"], 0.0)
    g = np.stack(np.gradient(ndimage.gaussian_filter(c["field"], soft / c["voxel"])), -1)
    i = np.clip(np.round(v).astype(int), 0, np.array(c["field"].shape) - 1)
    n = g[i[:, 0], i[:, 1], i[:, 2]]
    n /= np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-9)
    p = v * c["voxel"] + c["lo"]
    # Facing out
    face = np.cross(p[f[:, 1]] - p[f[:, 0]], p[f[:, 2]] - p[f[:, 0]])
    if (face * n[f].sum(1)).sum() < 0:
        f = f[:, ::-1]
    return p, n, f


def core(c, deep):
    """The surface `deep` metres inside the crown's, coarse: the foliage behind the leaves."""
    from skimage import measure
    step = max(1, int(round(0.34 / c["voxel"])))
    field = ndimage.gaussian_filter(c["field"], step / 2.5)[::step, ::step, ::step]
    v, f, _, _ = measure.marching_cubes(np.pad(field, 1, constant_values=0.75), -deep)
    p = (v - 1) * c["voxel"] * step + c["lo"]
    n = vertex_normals(p, f)
    g = np.stack(np.gradient(field), -1); i = np.clip(np.round(v - 1).astype(int), 0, np.array(field.shape) - 1)
    if (n * g[i[:, 0], i[:, 1], i[:, 2]]).sum() < 0:
        f, n = f[:, ::-1], -n
    return p, n, f


def scatter(p, n, f, per_m2, rng):
    """Points spread evenly over a surface, with its normal."""
    e1, e2 = p[f[:, 1]] - p[f[:, 0]], p[f[:, 2]] - p[f[:, 0]]
    a = np.linalg.norm(np.cross(e1, e2), axis=1) / 2
    k = rng.choice(len(f), int(a.sum() * per_m2), p=a / a.sum())
    u = rng.random((len(k), 2)); over = u.sum(1) > 1; u[over] = 1 - u[over]
    q = p[f[k, 0]] + e1[k] * u[:, :1] + e2[k] * u[:, 1:]
    m = n[f[k, 0]] * (1 - u.sum(1))[:, None] + n[f[k, 1]] * u[:, :1] + n[f[k, 2]] * u[:, 1:]
    return q, m / np.maximum(np.linalg.norm(m, axis=1, keepdims=True), 1e-9), a.sum()


# A leaf's outline, one side of it from the stem to the tip: how far out and how far along, in its own
# lengths. (`area` in `LEAVES` is what the whole leaf covers, of its length squared.)
SHAPES = {
    # mape: oblong, round at the foot, drawn out to a point
    "broad": [(0, 0), (0.085, 0.01), (0.165, 0.1), (0.205, 0.27), (0.21, 0.47), (0.185, 0.65), (0.125, 0.81), (0.055, 0.925), (0, 1)],
    # purau: a heart, its foot behind the stalk, with a short tip
    "purau": [(0, 0), (0.09, -0.07), (0.22, -0.065), (0.33, 0.05), (0.375, 0.22), (0.37, 0.4), (0.315, 0.58), (0.215, 0.75), (0.1, 0.88), (0.03, 0.955), (0, 1)],
    # the shrubs': small ellipses
    "scrub": [(0, 0), (0.07, 0.05), (0.15, 0.2), (0.185, 0.42), (0.165, 0.64), (0.1, 0.84), (0.035, 0.96), (0, 1)],
}


def outline_rows(kind, rows):
    """A kind's outline with `rows` points a side between the stem and the tip: those that keep nearest
    to its curve, set as far out as it takes for the leaf to be as large as it. (half width, along)"""
    from scipy.interpolate import CubicSpline
    c = np.array(SHAPES[kind], float)
    s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(c, axis=0), axis=1))]
    curve = CubicSpline(s, c)(np.linspace(0, s[-1], 241))
    curve[:, 0] = np.maximum(curve[:, 0], 0)
    area = lambda q: abs(np.sum(q[:-1, 0] * q[1:, 1] - q[1:, 0] * q[:-1, 1]))  # (of both sides)
    curve[:, 0] *= LEAVES[kind]["area"] / area(curve)
    # (the points along the curve by the least sum of what each chord cuts off, squared)
    k = np.arange(0, 241, 4); n = len(k)
    cost = np.full((n, n), np.inf)
    for i in range(n):
        for j in range(i + 1, n):
            a, b = curve[k[i]], curve[k[j]]
            between = curve[k[i]:k[j] + 1]; d = b - a
            off = np.abs((between[:, 0] - a[0]) * d[1] - (between[:, 1] - a[1]) * d[0]) / np.hypot(*d)
            cost[i, j] = (off ** 2).sum() * (k[j] - k[i]) / 241
    best = np.full((rows + 2, n), np.inf); back = np.zeros((rows + 2, n), int); best[0, 0] = 0
    for r in range(1, rows + 2):
        for j in range(1, n):
            through = best[r - 1, :j] + cost[:j, j]
            back[r, j] = through.argmin(); best[r, j] = through.min()
    at = [n - 1]
    for r in range(rows + 1, 0, -1):
        at.append(back[r, at[-1]])
    q = curve[k[at[::-1]]]
    q[:, 0] *= LEAVES[kind]["area"] / area(q)
    return q[1:-1]


def leaf_outlines():
    """The photographed leaves' places in their atlas, at 33 places from the stem to the tip: their left
    edge, their midrib, their right edge (texture space), from the island trees' own leaf grid, the
    edges as far out as there is leaf in the photograph."""
    path = f"{ROOT}/pbr/Tree_Island_03_A.glb"
    if not os.path.exists(path):
        path = f"{ROOT}/pbr/Tree_Island_03.glb"
    with open(path, "rb") as fh:
        fh.read(12); length, _ = struct.unpack("<II", fh.read(8)); doc = json.loads(fh.read(length)); length, _ = struct.unpack("<II", fh.read(8)); blob = fh.read(length)
    for prim in doc["meshes"][0]["primitives"]:
        if "lea" in doc["materials"][prim["material"]]["name"].lower():
            a = doc["accessors"][prim["attributes"]["TEXCOORD_0"]]; v = doc["bufferViews"][a["bufferView"]]
            uv = np.frombuffer(blob, "<f4", a["count"] * 2, v.get("byteOffset", 0) + a.get("byteOffset", 0)).reshape(-1, 2)
    left, mid, right = [4, 6, 0, 2, 8, 10, 12], [16, 17, 14, 15, 18, 19, 20], [5, 7, 1, 3, 9, 11, 13]
    grid = uv[: len(uv) // 21 * 21].reshape(-1, 21, 2)
    key = np.round(grid[:, mid[3]] * 200).astype(int)
    _, first = np.unique(key, axis=0, return_index=True)
    photo = np.asarray(Image.open(f"{ROOT}/pbr/textures/Tree_Island_03_leaf_albedo.png").convert("RGB")).astype(float).sum(2)
    leaf = ndimage.binary_erosion(ndimage.binary_opening(photo > 60, iterations=2), iterations=3)
    th, tw = leaf.shape
    bright = lambda q: ndimage.map_coordinates(photo, [q[..., 1] * th - 0.5, q[..., 0] * tw - 0.5], order=1, mode="wrap")
    there = lambda q: leaf[(q[..., 1] * th).astype(int) % th, (q[..., 0] * tw).astype(int) % tw]
    out = []
    for i in first:
        l, m, r = (grid[i][side].astype(float) for side in (left, mid, right))
        along = np.linalg.norm(m - m[0], axis=1)
        # (some of the mesh's leaves are laid out otherwise, and this grid is nonsense on them)
        if (np.diff(along) <= 0).any() or along[-1] < 0.2:
            continue
        t = np.linspace(0, along[-1], 33)
        at = lambda a: np.stack([np.interp(t, along, a[:, k]) for k in (0, 1)], 1)
        l, r = at(l), at(r); across = np.linspace(0, 1, 129)
        seen = np.stack([there(l + (r - l) * a) for a in across], 1)
        first_, last_ = [np.array([(np.flatnonzero(row)[e] if row.any() else 64) for row in seen], float) for e in (0, -1)]
        first_, last_ = (ndimage.gaussian_filter1d(ndimage.median_filter(e, 5, mode="nearest"), 1.0, mode="nearest") for e in (first_, last_))
        # (the midrib: the lighter line down its middle, the brightest way through that bends little)
        light = ndimage.gaussian_filter(np.stack([bright((l + (r - l) * a)) for a in across], 1), (1.0, 1.2))
        ridge = light - ndimage.gaussian_filter1d(light, 9, axis=1)
        middle = (first_ + last_) / 2; wide = np.maximum(last_ - first_, 1)
        score = ridge / (np.abs(ridge).max() + 1e-9) - 6.0 * ((np.arange(129)[None] - middle[:, None]) / wide[:, None]) ** 2
        total, back = score[0].copy(), np.zeros((33, 129), int)
        for k in range(1, 33):
            moves = np.stack([np.roll(total, s) - 0.12 * abs(s) + (0 if s == 0 else 0) for s in range(-3, 4)])
            back[k] = np.arange(129) - (moves.argmax(0) - 3); total = moves.max(0) + score[k]
        way = [int(total.argmax())]
        for k in range(32, 0, -1):
            way.append(int(np.clip(back[k, way[-1]], 0, 128)))
        way = ndimage.gaussian_filter1d(np.array(way[::-1], float), 1.5, mode="nearest")
        on = lambda a: l + (r - l) * (a / 128)[:, None]
        out.append((on(np.minimum(first_ + 1.5, way - 1)), on(way), on(np.maximum(last_ - 1.5, way + 1))))
    return out


def frames(axis, rng):
    """Two directions across each axis, turned at random."""
    other = np.where(np.abs(axis[:, 1:2]) < 0.9, [[0.0, 1.0, 0.0]], [[1.0, 0.0, 0.0]])
    a = np.cross(axis, other); a /= np.linalg.norm(a, axis=1, keepdims=True)
    b = np.cross(axis, a)
    t = rng.uniform(0, 2 * np.pi, len(axis))[:, None]
    return a * np.cos(t) + b * np.sin(t), b * np.cos(t) - a * np.sin(t)


def sprig_leaves(at, out_dir, kind, rng):
    """The leaves of sprigs standing at `at`, pointing `out_dir`: each leaf's stem, direction,
    facing and length."""
    L = LEAVES[kind]
    count = L["count"]
    a, b = frames(out_dir, rng)
    n = len(at)
    k = np.tile(np.arange(count), n)
    s = np.repeat(np.arange(n), count)
    # (leaves turn round their twig by the golden angle, the last ones nearest its end, and open
    # outwards; the twig's end is at the surface)
    turn = k * 2.399963 + rng.uniform(-0.35, 0.35, len(k))
    along = (k / count) ** 0.8
    open_ = (0.45 + 0.85 * (1 - along)) * rng.uniform(0.8, 1.2, len(k))
    side = a[s] * np.cos(turn)[:, None] + b[s] * np.sin(turn)[:, None]
    direction = out_dir[s] * np.cos(open_)[:, None] + side * np.sin(open_)[:, None]
    direction[:, 1] -= L["droop"] * rng.uniform(0.3, 1.3, len(k))
    direction /= np.linalg.norm(direction, axis=1, keepdims=True)
    length = rng.uniform(*L["size"], len(k)) * (1.1 - 0.35 * along)
    stem = at[s] - out_dir[s] * ((1 - along) * L["size"][1] * 0.8)[:, None] + side * 0.015
    # The face a leaf turns up: towards the sky and away from the sprig
    face = out_dir[s] * 0.5 + np.array([0, 0.75, 0]) + rng.standard_normal((len(k), 3)) * 0.22
    face -= direction * (face * direction).sum(1, keepdims=True)
    face /= np.maximum(np.linalg.norm(face, axis=1, keepdims=True), 1e-9)
    return stem, direction, face, length


class Leaves:
    """Broad leaves, each with its own bend, curl, breadth and photograph: what every level of detail
    of them is drawn from."""

    def __init__(self, kind, stem, direction, face, length, band, outlines, rng):
        n = len(stem)
        self.kind, self.stem, self.direction, self.face, self.length, self.band = kind, stem, direction, face, length, band
        self.across = np.cross(direction, face)
        # (of fourteen: the limbs are drawn from the same chance, and the bark is kept as it was)
        self.which = rng.integers(0, 14, n) % len(outlines)
        self.curl = rng.uniform(0.04, 0.16, n)
        # (what else tells one leaf from the next draws on chance of its own: the wood comes after)
        own = np.random.default_rng(n * 31 + 7)
        self.bend, self.wide = own.uniform(-0.075, 0.075, n), own.uniform(0.88, 1.12, n)
        self.wave = own.uniform(-1, 1, (n, 2, 2))
        self.photo = np.array(outlines)  # leaf, (left, mid, right), along, uv

    def at(self, out, along):
        """Where on each leaf `out` across (to its right above 0) and `along` is, and its place in the
        photograph. The blade rises either side of its midrib and curls down to its tip."""
        length, half = self.length, abs(out)
        p = self.stem + self.direction * (length * along)[:, None] + self.across * ((out * self.wide + self.bend * along * along) * length)[:, None]
        side = 0 if out < 0 else 1
        wave = self.wave[:, side, 0] * np.sin(7.0 * along + 3.0 * self.wave[:, side, 1]) * 0.03 * min(1.0, half / 0.15)
        p = p + self.face * ((half * self.wide * 0.35 + wave - self.curl * along * along) * length)[:, None]
        t = (0.14 + 0.82 * np.clip(along, 0.0, 1.0)) * 32
        k = min(int(t), 31); f = t - k
        row = lambda side: self.photo[self.which, side, k] * (1 - f) + self.photo[self.which, side, k + 1] * f
        uv = row(1) if out == 0 else row(1) + (row(0 if out < 0 else 2) - row(1)) * 0.94
        uv = uv.copy(); uv[:, 0] = (uv[:, 0] + self.band) / BANDS
        return p, uv

    def mesh(self, rows):
        """Folded along the midrib, `rows` points a side: 0 the stem, then left, middle, right, then the
        tip. Points and texture coordinates a leaf, and its triangles."""
        q = outline_rows(self.kind, rows)
        pts = [self.at(0.0, 0.0)]
        for half, along in q:
            middle = np.clip(along, 0.06, 0.96)
            pts += [self.at(-half, along), self.at(0.0, middle), self.at(half, along)]
        pts.append(self.at(0.0, 1.0))
        tri = [[0, 2, 1], [0, 3, 2]]
        for k in range(rows - 1):
            l, m, r = 3 * k + 1, 3 * k + 2, 3 * k + 3
            tri += [[l, m, m + 3], [l, m + 3, l + 3], [m, r, r + 3], [m, r + 3, m + 3]]
        last = 3 * rows - 2
        tri += [[last, last + 1, last + 3], [last + 1, last + 2, last + 3]]
        return np.stack([p for p, _ in pts], 1), np.stack([u for _, u in pts], 1), np.array(tri)

    def levels(self):
        """In 20, in 12, in 6 triangles (flat, with the outline it had) and in 2 (a rhombus as large). Each
        level: points, texture coordinates, normals, triangles, pieces a leaf."""
        out = []
        for rows in (5, 3):
            p, u, tri = self.mesh(rows)
            out.append((p, u, level_normals(p, tri), tri, 1))
        p, u, n, _, _ = out[1]
        flat = [0, 1, 3, 4, 6, 7, 9, 10]
        out.append((p[:, flat], u[:, flat], n[:, flat], np.array([[0, 2, 4], [0, 4, 3], [0, 3, 1], [3, 4, 6], [3, 6, 5], [5, 6, 7]]), 1))
        # (as wide as it has to be: half of its length times its breadth)
        widest = 0.42
        half = LEAVES[self.kind]["area"]
        (pl, ul), (pr, ur) = self.at(-half, widest), self.at(half, widest)
        rhombus = np.stack([p[:, 0], pr, p[:, 10], pl], 1)
        side = lambda a: n[:, [a, a + 3, a + 6]].mean(1)
        out.append((rhombus, np.stack([u[:, 0], ur, u[:, 10], ul], 1), unit(np.stack([n[:, 0], side(3), n[:, 10], side(1)], 1)), np.array([[0, 1, 2], [0, 2, 3]]), 1))
        return out


# A frond's outline in its photograph (Poly Haven's jacaranda, the first of three): the stalk from
# its foot to its tip, and its half width at six places
FROND = dict(foot=(0.32, 0.272), tip=(0.975, 0.205), half=[0.03, 0.13, 0.2, 0.21, 0.17, 0.06], at=[0.0, 0.18, 0.4, 0.62, 0.84, 1.0])


def frond_blades(stem, direction, face, length, wide, band, curl, pairs, thick_share):
    """A compound frond as leaflets either side of its stalk: pairs of narrow blades, its gaps
    real, two triangles each. Points and texture coordinates a frond, and its triangles."""
    n = len(stem)
    across = np.cross(direction, face)
    foot, tip = np.array(FROND["foot"]), np.array(FROND["tip"])
    stalk = tip - foot; wide_uv = np.array([-stalk[1], stalk[0]])
    pts, uvs, tri = [], [], []
    for k in range(pairs):
        t = 0.1 + 0.85 * k / (pairs - 1)
        half = np.interp(t, FROND["at"], FROND["half"]) * 1.35
        root = stem + direction * (length * t)[:, None] - face * (length * curl * t * t)[:, None]
        for side in (-1, 1):
            # (leaflets lean forward and hang a little)
            end = root + across * (side * half * wide * length)[:, None] + direction * (0.16 * length * (0.5 + half))[:, None] - face * (half * 0.35 * length)[:, None]
            blade = unit(end - root)
            thick = unit(direction - blade * (direction * blade).sum(1, keepdims=True)) * (length * thick_share)[:, None]
            mid = root + (end - root) * 0.45
            base = len(pts)
            pts += [root, mid - thick, end, mid + thick]
            w = side * half / 1.35
            uv0, uv1 = foot + stalk * t, foot + stalk * (t + 0.1) + wide_uv * w * 1.5
            uvm = (uv0 + uv1) / 2
            uvs += [np.broadcast_to(u, (n, 2)) for u in (uv0, uvm - stalk * 0.02, uv1, uvm + stalk * 0.02)]
            tri += [[base, base + 1, base + 2], [base, base + 2, base + 3]]
    pts, uvs = np.stack(pts, 1), np.stack(uvs, 1).copy()
    uvs[..., 0] = (uvs[..., 0] + band[:, None]) / BANDS
    return pts, uvs, np.array(tri)


def frond_chevrons(stem, direction, face, length, wide, band, curl, pairs, deep):
    """The same frond with each pair of leaflets as one arrowhead over the stalk, two triangles a pair:
    as slender as they are, `deep` along the stalk (as a share of the frond) where they meet."""
    across = np.cross(direction, face)
    foot, tip = np.array(FROND["foot"]), np.array(FROND["tip"])
    stalk = tip - foot; wide_uv = np.array([-stalk[1], stalk[0]])
    on = lambda t: stem + direction * (length * t)[:, None] - face * (length * curl * t * t)[:, None]
    pts, uvs, tri = [], [], []
    for k in range(pairs):
        t = 0.1 + 0.85 * k / (pairs - 1)
        half = np.interp(t, FROND["at"], FROND["half"]) * 1.35
        base = len(pts)
        ends = [on(t) + across * (side * half * wide * length)[:, None] + direction * (0.16 * length * (0.5 + half))[:, None] - face * (half * 0.35 * length)[:, None] for side in (-1, 1)]
        pts += [on(t - deep / 2), ends[0], on(t + deep / 2), ends[1]]
        w = half / 1.35
        uvs += [np.broadcast_to(u, (len(stem), 2)) for u in (foot + stalk * t, foot + stalk * (t + 0.1) - wide_uv * w * 1.5, foot + stalk * (t + 0.04), foot + stalk * (t + 0.1) + wide_uv * w * 1.5)]
        tri += [[base, base + 1, base + 2], [base, base + 2, base + 3]]
    pts, uvs = np.stack(pts, 1), np.stack(uvs, 1).copy()
    uvs[..., 0] = (uvs[..., 0] + band[:, None]) / BANDS
    return pts, uvs, np.array(tri)


def frond_levels(stem, direction, face, length, wide, band, curl):
    """The fronds in 12 pairs of leaflets on a stalk, the same as arrowheads, in 7 of those and in 2
    blades (52, 24, 14 and 4 triangles): as much wider as they are fewer."""
    levels = []
    across = np.cross(direction, face)
    foot, tip = np.array(FROND["foot"]), np.array(FROND["tip"])
    stalk = tip - foot; wide_uv = np.array([-stalk[1], stalk[0]])
    p, u, tri = frond_blades(stem, direction, face, length, wide, band, curl, 12, 0.0265)
    rib, ribs = [], []
    for t, half in ((0.0, 0.007), (0.5, 0.006), (1.0, 0.0015)):
        for side in (-1, 1):
            rib.append(stem + direction * (length * t)[:, None] - face * (length * (curl * t * t - 0.004))[:, None] + across * (side * half * length)[:, None])
            at = np.broadcast_to(foot + stalk * (0.04 + 0.9 * t) + wide_uv * side * 0.004, (len(stem), 2)).copy()
            at[:, 0] = (at[:, 0] + band) / BANDS; ribs.append(at)
    first = p.shape[1]; more = np.array([[0, 1, 3], [0, 3, 2], [2, 3, 5], [2, 5, 4]])
    rib = np.stack(rib, 1)
    levels.append((np.concatenate([p, rib], 1), np.concatenate([u, np.stack(ribs, 1)], 1), np.concatenate([level_normals(p, tri), level_normals(rib, more)], 1), np.vstack([tri, more + first]), 1))
    for pairs, deep in ((12, 0.063), (7, 0.11)):
        p, u, tri = frond_chevrons(stem, direction, face, length, wide, band, curl, pairs, deep)
        levels.append((p, u, level_normals(p, tri), tri, 1))
    pts, uvs = [], []
    for side in (-1, 1):
        for t, half in ((0.08, 0.0), (0.4, 0.14), (0.82, 0.11), (1.0, 0.0)):
            pts.append(stem + direction * (length * (t + 0.1 * (half > 0)))[:, None] - face * (length * (curl * t * t + half * 0.35))[:, None] + across * (side * half * wide * length)[:, None])
            uvs.append(np.broadcast_to(foot + stalk * t + wide_uv * side * half, (len(stem), 2)))
    p, u = np.stack(pts, 1), np.stack(uvs, 1).copy()
    u[..., 0] = (u[..., 0] + band[:, None]) / BANDS
    tri = np.array([[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]])
    levels.append((p, u, level_normals(p, tri), tri, 2))
    return levels


def unit(v):
    return v / np.maximum(np.linalg.norm(v, axis=-1, keepdims=True), 1e-9)


def level_normals(p, tri):
    """Each leaf's normals at its points: (leaves, points, 3), the same triangles in each."""
    face = np.cross(p[:, tri[:, 1]] - p[:, tri[:, 0]], p[:, tri[:, 2]] - p[:, tri[:, 0]])
    n = np.zeros_like(p)
    for k in range(3):
        for t in range(len(tri)):
            n[:, tri[t, k]] += face[:, t]
    return unit(n)


def patches(at, size):
    """The leaves' numbers in runs of about `size` neighbours, each run in an order drawn at random
    (where `save_leaves` starts thinning them)."""
    out = []

    def split(i, parts):
        if parts <= 1:
            out.append(i)
            return
        axis = np.ptp(at[i], axis=0).argmax()
        i = i[np.argsort(at[i, axis], kind="stable")]
        left = parts // 2
        cut = round(len(i) * left / parts)
        split(i[:cut], left); split(i[cut:], parts - left)

    split(np.arange(len(at)), max(1, int(np.ceil(len(at) / size))))
    return out


def save_leaves(path, at, levels, core, length, out):
    """`MeshletMesh::from_foliage`'s leaves: how many, how long on average, how many patches and
    where each ends; then for each level the points and the triangles a leaf has, the pieces it
    can lose one by one, its triangles, and every leaf's points (position, normal, texture
    coordinates). Then the core: points, triangles. `out`: how far out each leaf stands, by which
    they are kept."""
    size = 512 // levels[-1][4]
    runs = patches(at, size)
    order = np.concatenate([r[np.argsort(-out[r])] for r in runs])
    with open(path, "wb") as h:
        h.write(b"TWLV" + struct.pack("<IfI", len(at), float(length), len(runs)))
        h.write(np.cumsum([len(r) for r in runs]).astype("<u4").tobytes())
        h.write(struct.pack("<I", len(levels)))
        for p, u, n, tri, pieces in levels:
            h.write(struct.pack("<III", p.shape[1], len(tri), pieces) + tri.astype("<u4").tobytes())
            h.write(np.concatenate([p, n, u], 2)[order].astype("<f4").tobytes())
        cp, cn, cu, ct = core
        h.write(struct.pack("<II", len(cp), ct.size) + np.c_[cp, cn, cu].astype("<f4").tobytes() + ct.astype("<u4").tobytes())


def leaf_mesh(kind, stem, direction, face, length, band, outlines, rng):
    """The leaves' mesh (in a dozen or two triangles each), and their levels of detail (`save_leaves`)."""
    L = LEAVES[kind]
    if L["source"] == "broad":
        leaves = Leaves(kind, stem, direction, face, length, band, outlines, rng)
        p, u, tri = leaves.mesh(3)
        levels = leaves.levels
    else:
        curl = rng.uniform(0.08, 0.3, len(stem))
        p, u, tri = frond_blades(stem, direction, face, length, L["wide"], band, curl, 7, 0.052)
        levels = lambda: frond_levels(stem, direction, face, length, L["wide"], band, curl)
    ids = np.arange(len(stem))[:, None, None] * p.shape[1] + tri[None]
    return (p.reshape(-1, 3), u.reshape(-1, 2), ids.reshape(-1, 3)), levels


# ---- the wood -----------------------------------------------------------------------------------

def tube(points, radii, sides, v_per_m=0.45):
    """A bent tube: vertices, texture coordinates, triangles."""
    points, radii = np.asarray(points, float), np.asarray(radii, float)
    ahead = np.gradient(points, axis=0); ahead /= np.maximum(np.linalg.norm(ahead, axis=1, keepdims=True), 1e-9)
    side = np.cross(ahead[0], [0.31, 0.2, 0.93]); side /= np.linalg.norm(side)
    q, uv = [], []
    far = np.r_[0, np.cumsum(np.linalg.norm(np.diff(points, axis=0), axis=1))]
    around = max(1, round(2 * np.pi * radii[0] * v_per_m * 2))
    for i in range(len(points)):
        side = side - ahead[i] * (side @ ahead[i]); side /= np.linalg.norm(side)
        other = np.cross(ahead[i], side)
        a = np.arange(sides + 1) / sides * 2 * np.pi
        q.append(points[i] + radii[i] * (np.cos(a)[:, None] * side + np.sin(a)[:, None] * other))
        uv.append(np.c_[np.arange(sides + 1) / sides * around, np.full(sides + 1, far[i] * v_per_m)])
    t = []
    for i in range(len(points) - 1):
        for s in range(sides):
            a, b = i * (sides + 1) + s, i * (sides + 1) + s + 1
            t += [[a, b + sides + 1, b], [a, a + sides + 1, b + sides + 1]]
    return np.vstack(q), np.vstack(uv), np.array(t)


def curve(a, b, c, n):
    t = np.linspace(0, 1, n)[:, None]
    return a * (1 - t) ** 2 + 2 * b * t * (1 - t) + c * t * t


def wood(spec, c, rng):
    """Trunk, limbs to groups of lobes, branches to the lobes, twigs to their heads: the twigs last.
    And how many triangles come before them, which are all that is drawn from afar."""
    from scipy.cluster.vq import kmeans2
    lobes, parts, twigs = c["lobes"], [], []
    height = spec["trunk"]
    thick = 0.05 + 0.032 * spec["radius"] + 0.012 * height
    fork = np.array([0.0, -min(spec["under"] * 0.9, height * 0.3) if not spec.get("layers") else -height * 0.42, 0.0])
    lean = rng.uniform(-0.06, 0.06, 2) * height
    foot = np.array([lean[0], -height - 0.8, lean[1]])
    bend = (foot + fork) / 2 + np.array([rng.uniform(-0.04, 0.04) * height, 0, rng.uniform(-0.04, 0.04) * height])
    path = curve(foot, bend, fork, 9)
    flare = 1 + 0.7 * np.exp(-np.linspace(0, 1, 9) * 9)
    parts.append(tube(path, np.linspace(thick, thick * 0.72, 9) * flare, 11))
    groups = max(3, min(8, round(len(lobes) / 6)))
    centres, which = kmeans2(lobes + rng.normal(0, 0.01, lobes.shape), groups, minit="++", seed=int(rng.integers(1 << 30)))
    for g in range(groups):
        mine = np.flatnonzero(which == g)
        if not len(mine):
            continue
        goal = fork + (centres[g] - fork) * 0.62
        start = fork + (path[-2] - fork) * rng.uniform(0, 0.9)
        out = goal - start
        knee = start + out * np.array([0.35, 0.65, 0.35])
        limb_r = thick * 0.62 * np.sqrt(len(mine) / len(lobes) * 2.2)
        limb = curve(start, knee, goal, 7)
        parts.append(tube(limb, np.linspace(limb_r, limb_r * 0.55, 7), 7))
        for l in mine:
            a = limb[rng.integers(3, 7)]
            b = lobes[l]
            mid = (a + b) / 2 + np.array([0, 0.12 * np.linalg.norm(b - a), 0])
            r = limb_r * 0.42
            branch = curve(a, mid, b, 5)
            parts.append(tube(branch, np.linspace(r, r * 0.35, 5), 5))
            for h in np.flatnonzero(c["head_lobe"] == l):
                s = branch[rng.integers(2, 5)]
                e = c["heads"][h]
                twigs.append(tube(curve(s, (s + e) / 2 + rng.normal(0, 0.05, 3), e, 3), [r * 0.3, r * 0.2, r * 0.07], 3))
    return join(parts + twigs), sum(len(t) for _, _, t in parts)


FORM = 256


def form(name, c, spec):
    """The crown seen from its foot, the hemisphere over it unfolded on a square (the octahedral
    map's upper half: x + z and x - z across, over |x| + y + |z|), in a space where it is a ball:
    x and z over its radius, the height over its foot over its whole height."""
    s = (np.arange(FORM) + 0.5) / FORM * 2 - 1
    u, v = np.meshgrid(s, s)
    x, z = (u + v) / 2, (u - v) / 2
    d = np.stack([x, 1 - np.abs(x) - np.abs(z), z], -1).reshape(-1, 3)
    d /= np.linalg.norm(d, axis=1, keepdims=True)
    foot, size = np.array([0.0, -spec["under"], 0.0]), np.array([spec["radius"], spec["crown"] + spec["under"], spec["radius"]])
    field, lo, voxel = c["field"], c["lo"], c["voxel"]
    smooth = ndimage.gaussian_filter(field, 0.13 / voxel)
    at = lambda f, p: ndimage.map_coordinates(f, ((p - lo) / voxel).T, order=1, mode="nearest")
    # From well outside inwards, to where foliage is first met
    far = 1.9
    r = np.zeros(len(d)); met = np.zeros(len(d), bool); before = np.full(len(d), 0.7)
    step = 0.012
    for t in np.arange(far, 0.04, -step):
        i = np.flatnonzero(~met)
        if not len(i):
            break
        f = at(smooth, foot + d[i] * size * t)
        hit = f <= 0
        j = i[hit]
        r[j] = t + step * np.clip(-f[hit] / np.maximum(before[j] - f[hit], 1e-6), 0, 1); met[j] = True
        before[i] = f
    # (the few ways out that meet none take after their neighbours)
    near = ndimage.distance_transform_edt(~met.reshape(FORM, FORM), return_distances=False, return_indices=True)
    k = (near[0] * FORM + near[1]).ravel()
    r = r[k]; p = foot + d * size * r[:, None]
    g = np.stack([at(a, p) for a in np.gradient(smooth)], -1)
    n = g / np.maximum(np.linalg.norm(g, axis=1, keepdims=True), 1e-9)
    floor = spec["crown"] * 0.15 if spec["trunk"] > 1 else -9.0
    sky = openness(field, lo, voxel, p, n, 7.0, floor)
    # On a head or in a crease: what is around it, over a forearm and over an arm's length
    crease = sum(w * np.clip(at(ndimage.gaussian_filter(field, reach * spec["head"] / 0.8 / voxel), p) / (deep * spec["head"] / 0.8), -1, 1)
                 for reach, deep, w in ((0.22, 0.09, 0.5), (0.5, 0.24, 0.5)))
    crease = np.clip(0.5 + 0.5 * crease, 0, 1)
    # A tone a head, and one a lobe
    rng = np.random.default_rng(spec["seed"] * 31 + 7)
    _, head = cKDTree(c["heads"]).query(p)
    tone = np.exp(rng.normal(0, 0.16, len(c["heads"]))[head] + rng.normal(0, 0.12, len(c["lobes"]))[c["head_lobe"][head]])
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8).reshape(FORM, FORM)
    os.makedirs(f"{OUT}/forms", exist_ok=True)
    Image.fromarray(np.dstack([to8(n[:, 0] * 0.5 + 0.5), to8(n[:, 1] * 0.5 + 0.5), to8(n[:, 2] * 0.5 + 0.5), to8(sky)])).save(f"{OUT}/forms/{name}_a.png")
    Image.fromarray(np.dstack([to8(tone * 0.5), to8(r / 2), to8(crease), to8(np.ones_like(r))])).save(f"{OUT}/forms/{name}_b.png")
    return met.mean()


def form_sizes():
    """For the shader: each plant's radius, its crown's foot over the ground, its height over that."""
    rows = [(s["radius"], s["trunk"] - s["under"], s["crown"] + s["under"], 0.0) for s in SPECIES.values()]
    np.array(rows, "<f4").tofile(f"{OUT}/forms.bin")


def join(parts):
    ps, us, ts, base = [], [], [], 0
    for p, u, t in parts:
        ps.append(p); us.append(u); ts.append(t + base); base += len(p)
    return np.vstack(ps), np.vstack(us), np.vstack(ts)


def vertex_normals(p, t):
    face = np.cross(p[t[:, 1]] - p[t[:, 0]], p[t[:, 2]] - p[t[:, 0]])
    _, w = np.unique(np.round(p * 1e4).astype(np.int64), axis=0, return_inverse=True)
    w = w.ravel(); n = np.zeros((w.max() + 1, 3))
    for k in range(3):
        np.add.at(n, w[t[:, k]], face)
    n = n[w]; l = np.linalg.norm(n, axis=1, keepdims=True)
    return np.where(l > 1e-12, n / np.maximum(l, 1e-12), [0.0, 1.0, 0.0])


def save_glb(path, name, parts):
    blob, views, accessors = bytearray(), [], []

    def add(arr, target, kind, shape):
        while len(blob) % 4:
            blob.append(0)
        data = arr.astype("<f4" if kind == 5126 else "<u4").tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(data), "target": target}); blob.extend(data)
        acc = {"bufferView": len(views) - 1, "componentType": kind, "count": int(arr.shape[0]), "type": shape}
        if shape == "VEC3":
            acc["min"], acc["max"] = arr.astype("<f4").min(0).tolist(), arr.astype("<f4").max(0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    prims = [{"attributes": {"POSITION": add(p, 34962, 5126, "VEC3"), "NORMAL": add(n, 34962, 5126, "VEC3"), "TEXCOORD_0": add(u, 34962, 5126, "VEC2")},
              "indices": add(t.reshape(-1), 34963, 5125, "SCALAR"), "material": i} for i, (p, n, u, t) in enumerate(parts)]
    while len(blob) % 4:
        blob.append(0)
    doc = {"asset": {"version": "2.0", "generator": "grow_trees.py"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0, "name": name}],
           "meshes": [{"name": name, "primitives": prims}], "materials": [{"name": f"{name}_bark"}, {"name": f"{name}_leaves", "doubleSided": True}],
           "buffers": [{"byteLength": len(blob)}], "bufferViews": views, "accessors": accessors}
    js = json.dumps(doc).encode(); js += b" " * (-len(js) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(js) + len(blob)))
        f.write(struct.pack("<II", len(js), 0x4E4F534A)); f.write(js); f.write(struct.pack("<II", len(blob), 0x004E4942)); f.write(bytes(blob))


def grow(name, outlines):
    spec = SPECIES[name]; start = time.time()
    rng = np.random.default_rng(spec["seed"] * 7919 + 5)
    c = crown_field(spec, rng)
    p, n, f = surface(c, 0.36 * spec["head"])
    floor = spec["crown"] * 0.15 if spec["trunk"] > 1 else -9.0
    sky = openness(c["field"], c["lo"], c["voxel"], p, n, 7.0, floor)
    # Sprigs, evenly over the surface; none in the deepest hollows
    q, m, area = scatter(p, n, f, 300.0, rng)
    i = spread(q, spec["sprigs"] * 0.86, rng)
    q, m = q[i], m[i]
    tree = cKDTree(p)
    dark = sky[tree.query(q)[1]]
    keep = dark > 0.05
    q, m, dark = q[keep], m[keep], dark[keep]
    point = m * 0.8 + np.array([0, 0.45, 0]) + rng.standard_normal(m.shape) * 0.28
    point /= np.linalg.norm(point, axis=1, keepdims=True)
    stem, direction, face, length = sprig_leaves(q + m * rng.uniform(-0.12, 0.1, (len(q), 1)), point, spec["leaf"], rng)
    count = LEAVES[spec["leaf"]]["count"]
    # (how deep in the shade each leaf is picks its band of the atlas, the first the lightest)
    open_ = np.repeat(dark, count) * rng.uniform(0.75, 1.2, len(stem)) * (0.72 + 0.4 * np.tile(np.arange(count) / count, len(q)))
    band = np.clip(((0.72 - open_) / 0.72 * BANDS), 0, BANDS - 1).astype(int)
    (lp, lu, lt), levels = leaf_mesh(spec["leaf"], stem, direction, face, length, band, outlines, rng)
    (wp, wu, wt), stout = wood(spec, c, rng)
    with open(f"{OUT}/{name}.stout", "wb") as h:
        h.write(struct.pack("<I", stout))
    up = np.array([0.0, spec["trunk"], 0.0])
    layer = LAYERS.index(spec["leaf"])
    lu = lu.copy(); lu[:, 1] = (lu[:, 1] + layer) / len(LAYERS)
    # The core behind them, as the shell has its texture coordinates (below), and darker
    cp, cn, cf = core(c, 0.16 + 0.1 * spec["head"])
    reach = lambda q: (q[:, 1] - p[:, 1].min()) / np.ptp(p[:, 1])
    cs = sky[tree.query(cp)[1]] * 0.42
    code = 8.0 * (1 + list(SPECIES).index(name)) + layer
    cu = np.c_[code + 0.02 + 0.93 * np.clip(reach(cp), 0, 1), cs]
    leaves_and_core = [np.vstack([lp, cp]) + up, np.vstack([vertex_normals(lp, lt), cn]), np.vstack([lu, cu]), np.vstack([lt, cf + len(lp)])]
    # (each leaf says which plant it is on, for its crown's form: 2 a plant over its place in the
    # atlas, which repeats)
    plant = list(SPECIES).index(name)
    place = lambda u: np.stack([u[..., 0], (u[..., 1] + layer) / len(LAYERS) + 2.0 * plant], -1)
    # (how far out of the surface its middle is, in leaf lengths, and some chance)
    levels = levels()
    middle = levels[0][0].mean(1)
    stands = ndimage.map_coordinates(c["field"], ((middle - c["lo"]) / c["voxel"]).T, order=1, mode="nearest")
    stands = stands / length.mean() + np.random.default_rng(spec["seed"] + 99).uniform(0, 0.35, len(stands))
    save_leaves(f"{OUT}/{name}.leaves", stem, [(a + up, place(u), n_, t, k) for a, u, n_, t, k in levels], (cp + up, cn, cu, cf), length.mean(), stands)
    wp, p = wp + up, p + up
    save_glb(f"{OUT}/{name}.glb", name, [(wp, vertex_normals(wp, wt), wu, wt), leaves_and_core])
    # The shell: position, normal, and where a leaf has texture coordinates: 8 for each plant up to
    # this one (the first has 8), its tile's layer, and how high it is in the crown; how open it is
    with open(f"{OUT}/{name}.shell", "wb") as h:
        h.write(b"TWSH" + struct.pack("<II", len(p), f.size))
        # (the layer's fraction: how high in the crown, 0.02 to 0.95)
        rank = (p[:, 1] - p[:, 1].min()) / np.ptp(p[:, 1])
        uv = np.c_[code + 0.02 + 0.93 * rank, sky]
        h.write(np.c_[p, n, uv].astype("<f4").tobytes()); h.write(f.astype("<u4").tobytes())
    seen = form(name, c, spec)
    print(f"{name}: form {100 * seen:.0f} % met, {len(c['lobes'])} lobes, {len(c['heads'])} heads, {area:.0f} m2 of surface, {len(stem)} leaves ({len(lt)} triangles), core {len(cf)}, wood {len(wt)}, "
          f"shell {len(f)}, openness {sky.mean():.2f}, {time.time() - start:.1f} s", flush=True)
    return c, (p - up, n, f, sky)


# ---- leaf photographs and foliage tiles --------------------------------------------------------

SOURCES = {"broad": "Tree_Island_03", "feather": "Tree_Jacaranda"}


def photograph(kind, side=512):
    """A leaf kind's photographs: albedo (linear, at the kind's mean green, the space between the
    leaves filled from their edges), normal and roughness maps."""
    L = LEAVES[kind]
    maps = [np.asarray(Image.open(f"{ROOT}/pbr/textures/{SOURCES[L['source']]}_leaf_{m}.png").convert("RGB").resize((side, side), Image.LANCZOS)).astype(np.float64) / 255
            for m in ("albedo", "normal", "arm")]
    albedo = to_linear(maps[0]); light = albedo.sum(2)
    leaf = ndimage.binary_opening(light > max(0.012, 0.2 * np.median(light[light > 0.012])))
    core = ndimage.binary_erosion(leaf)
    near = ndimage.distance_transform_edt(~core, return_distances=False, return_indices=True)
    a = albedo[near[0], near[1]]
    # (fresh leaves: no browner than a yellow green)
    g = np.maximum(a[..., 1], 1e-4); ratio = a[..., 0] / g
    a[..., 0] = g * np.where(ratio > 0.66, 0.66 + 0.18 * np.tanh((ratio - 0.66) / 0.5), ratio)
    a *= np.array(L["green"]) / a[core].mean(0)
    a *= np.clip(a.mean(2, keepdims=True) / np.mean(L["green"]), 0.2, 5) ** -0.2
    if L["source"] == "broad":
        # (and what the leaves show of it, as they are cut out (`Leaves.at`), at that green)
        photo = np.array(leaf_outlines())[:, :, :, None]  # leaf, edge, along, -, uv
        rows = outline_rows(kind, 9); k = np.linspace(0, 1, 33)
        wide = np.interp((k - 0.14) / 0.82, np.r_[0, rows[:, 1], 1], np.r_[0, rows[:, 0], 0], left=0, right=0)
        share = np.linspace(0, 0.94, 24)[:, None]
        uv = np.concatenate([photo[:, 1] + (photo[:, e] - photo[:, 1]) * share for e in (0, 2)], 2)
        shown = a[(uv[..., 1] * side).astype(int) % side, (uv[..., 0] * side).astype(int) % side]
        a *= np.array(L["green"]) * np.array(L["seen"]) / ((shown.mean((0, 2)) * wide[:, None]).sum(0) / wide.sum())
    normal, arm = maps[1][near[0], near[1]], maps[2][near[0], near[1]]
    arm[..., 1] = np.clip(arm[..., 1], 0.5, 0.85); arm[..., 2] = 0.0
    return np.clip(a, 0, 1), normal, arm


def make_atlas():
    """All kinds' photographs in one: a row a kind, 8 times across (the band a leaf is in says how
    open to the sky it is)."""
    rows = [photograph(kind) for kind in LAYERS]
    light = [1.0] * BANDS  # (the shader darkens them: `trade_wind_tree.wesl`)
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    Image.fromarray(to8(np.vstack([np.hstack([to_srgb(a * k) for k in light]) for a, _, _ in rows]))).save(f"{OUT}/atlas_albedo.png")
    Image.fromarray(to8(np.vstack([np.hstack([n] * BANDS) for _, n, _ in rows]))).save(f"{OUT}/atlas_normal.png")
    arms = []
    for _, _, arm in rows:
        row = []
        for k in light:
            a = arm.copy(); a[..., 0] = np.clip(a[..., 0], 0.6, 1) * (0.2 + 0.8 * k); row.append(a)
        arms.append(np.hstack(row))
    Image.fromarray(to8(np.vstack(arms))).save(f"{OUT}/atlas_arm.png")


@nb.njit(fastmath=True)
def rasterise(p, n, uv, tri, texture, side, metres, height, albedo, normal):
    """Seen from straight above, on a square that repeats: the highest leaf at each point."""
    k = side / metres; th, tw = texture.shape[:2]
    for t in range(len(tri)):
        a, b, c = tri[t]
        x0, y0, x1, y1, x2, y2 = p[a, 0] * k, p[a, 2] * k, p[b, 0] * k, p[b, 2] * k, p[c, 0] * k, p[c, 2] * k
        area = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
        if abs(area) < 1e-6:
            continue
        for j in range(int(np.floor(min(y0, y1, y2))), int(np.ceil(max(y0, y1, y2))) + 1):
            for i in range(int(np.floor(min(x0, x1, x2))), int(np.ceil(max(x0, x1, x2))) + 1):
                u = ((x1 - i) * (y2 - j) - (x2 - i) * (y1 - j)) / area; v = ((x2 - i) * (y0 - j) - (x0 - i) * (y2 - j)) / area; w = 1 - u - v
                if u < 0 or v < 0 or w < 0:
                    continue
                y = p[a, 1] * u + p[b, 1] * v + p[c, 1] * w
                q, r = j % side, i % side
                if y <= height[q, r]:
                    continue
                height[q, r] = y
                s = int((uv[a, 0] * u + uv[b, 0] * v + uv[c, 0] * w) * tw) % tw; e = int((uv[a, 1] * u + uv[b, 1] * v + uv[c, 1] * w) * th) % th
                m0 = n[a, 0] * u + n[b, 0] * v + n[c, 0] * w; m1 = n[a, 1] * u + n[b, 1] * v + n[c, 1] * w; m2 = n[a, 2] * u + n[b, 2] * v + n[c, 2] * w
                if m1 < 0:
                    m0, m1, m2 = -m0, -m1, -m2
                for z in range(3):
                    albedo[q, r, z] = texture[e, s, z]
                normal[q, r, 0] = m0; normal[q, r, 1] = m1; normal[q, r, 2] = m2


def make_tile(kind, outlines, side=1024):
    """The foliage tile of a kind of leaf (see the top)."""
    L = LEAVES[kind]; metres = L["tile"]; rng = np.random.default_rng(900 + LAYERS.index(kind))
    big = side * 2
    # Sprigs three deep, on a bed that swells and sinks by a hand or two over a forearm's length
    bed = np.zeros((128, 128))
    for wide, deep in ((0.55, 0.16), (0.24, 0.08)):
        f = ndimage.gaussian_filter(rng.standard_normal((128, 128)), wide / metres * 128, mode="wrap"); bed += f / f.std() * deep * min(1.0, L["size"][1] / 0.2)
    gx = (np.roll(bed, -1, 1) - np.roll(bed, 1, 1)) / (2 * metres / 128); gz = (np.roll(bed, -1, 0) - np.roll(bed, 1, 0)) / (2 * metres / 128)
    gap = L["size"][1] * 1.15
    count = int((3.2 if L["source"] == "broad" else 7.5) * metres ** 2 / gap ** 2)
    at = np.c_[rng.uniform(0, metres, count), np.zeros(count), rng.uniform(0, metres, count)]
    i, j = (at[:, 2] / metres * 128).astype(int) % 128, (at[:, 0] / metres * 128).astype(int) % 128
    at[:, 1] = bed[i, j] - rng.exponential(L["size"][1] * 0.55, count)
    point = np.c_[-gx[i, j], np.full(count, 1.0), -gz[i, j]] + rng.standard_normal((count, 3)) * 0.35
    point /= np.linalg.norm(point, axis=1, keepdims=True)
    stem, direction, face, length = sprig_leaves(at, point, kind, rng)
    (p, u, t), _ = leaf_mesh(kind, stem, direction, face, length, np.zeros(len(stem)), outlines, rng)
    u = u.copy(); u[:, 0] *= BANDS
    tint = photograph(kind)[0]
    height = np.full((big, big), -9.0); albedo = np.zeros((big, big, 3)); normal = np.zeros((big, big, 3)); normal[..., 1] = 1
    # (leaves of one sprig share a tone: new growth is lighter)
    rasterise(p, vertex_normals(p, t), u, t, tint, big, metres, height, albedo, normal)
    bare = height < -8
    if bare.any():
        # (between the leaves: deep, and dark)
        height[bare] = np.percentile(height[~bare], 2) - 0.12; albedo[bare] = np.array(L["green"]) * 0.45
    k = big / metres
    open_ = np.ones((big, big))
    for reach, deep in ((0.05, 0.05), (0.14, 0.11), (0.34, 0.2)):
        around = ndimage.gaussian_filter(height, reach * k, mode="wrap")
        open_ *= 1 / (1 + np.clip(around - height, 0, None) / deep * 1.15)
    half = lambda a: a.reshape(side, 2, side, 2, *a.shape[2:]).mean((1, 3))
    normal /= np.linalg.norm(normal, axis=2, keepdims=True)
    h = half(height); h = (h - np.percentile(h, 1)) / (np.percentile(h, 99) - np.percentile(h, 1))
    albedo, normal, open_ = half(albedo), half(normal), half(open_)
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    Image.fromarray(np.dstack([to8(to_srgb(np.clip(albedo, 0, 1))), to8(open_)])).save(f"{OUT}/tiles/{kind}_albedo.png")
    Image.fromarray(np.dstack([to8(normal[..., [0, 2, 1]] * [0.5, 0.5, 1.0] + [0.5, 0.5, 0.0]), to8(h)])).save(f"{OUT}/tiles/{kind}_normal.png")
    print(f"tile {kind}: {len(stem)} leaves, covered {100 * (1 - bare.mean()):.0f} %, openness {open_.mean():.2f}, albedo {albedo.mean((0, 1)).round(3)}", flush=True)


# ---- patches of wood and heath seen from above ----------------------------------------------------

TEXEL = 0.1


def from_above(name):
    """A plant seen from straight above, every 10 cm: the height of its foliage over the ground (-9
    where there is none), its normal, how open it is, its tone (the sprig's, and darker in creases)."""
    spec = SPECIES[name]
    c = crown_field(spec, np.random.default_rng(spec["seed"] * 7919 + 5))
    field, lo, voxel = c["field"], c["lo"], c["voxel"]
    smooth = ndimage.gaussian_filter(field, 0.11 / voxel)
    half = spec["radius"] * 1.35 + 0.4
    n = int(np.ceil(2 * half / TEXEL))
    g = (np.arange(n) + 0.5) * TEXEL - n * TEXEL / 2
    x, z = np.meshgrid(g, g); x, z = x.ravel(), z.ravel()
    at = lambda f, p: ndimage.map_coordinates(f, ((p - lo) / voxel).T, order=1, mode="nearest")
    y = np.full(len(x), -99.0); met = np.zeros(len(x), bool); before = np.full(len(x), 0.7)
    step = 0.05
    for h in np.arange(lo[1] + field.shape[1] * voxel - 0.3, -spec["under"] - 0.4, -step):
        i = np.flatnonzero(~met)
        f = at(smooth, np.c_[x[i], np.full(len(i), h), z[i]])
        hit = f <= 0; j = i[hit]
        y[j] = h + step * np.clip(-f[hit] / np.maximum(before[j] - f[hit], 1e-6), 0, 1); met[j] = True; before[i] = f
    i = np.flatnonzero(met); p = np.c_[x[i], y[i], z[i]]
    nrm = np.stack([at(a, p) for a in np.gradient(smooth)], -1); nrm /= np.maximum(np.linalg.norm(nrm, axis=1, keepdims=True), 1e-9)
    sky = openness(field, lo, voxel, p, nrm, 7.0, spec["crown"] * 0.15 if spec["trunk"] > 1 else -9.0)
    crease = np.clip(0.5 + 0.5 * np.clip(at(ndimage.gaussian_filter(field, 0.3 * spec["head"] / 0.8 / voxel), p) / (0.13 * spec["head"] / 0.8), -1, 1), 0, 1)
    rng = np.random.default_rng(spec["seed"] * 31 + 7)
    _, head = cKDTree(c["heads"]).query(p)
    tone = np.exp(rng.normal(0, 0.16, len(c["heads"]))[head] + rng.normal(0, 0.12, len(c["lobes"]))[c["head_lobe"][head]])
    out = np.zeros((n * n, 7), np.float32); out[:, 0] = -9.0; out[:, 2] = 1.0
    out[i] = np.c_[y[i] + spec["trunk"], nrm, sky, crease, tone]
    return out.reshape(n, n, 7)


TOP = 48


def make_tops():
    """tops.bin: how high each plant stands over its foot, seen from above: half the side of its
    square in metres, then TOP x TOP heights (-9 where there is nothing). What casts shade, for
    the shade the game traces over the forest (`canopy_shade.rs`)."""
    with open(f"{OUT}/tops.bin", "wb") as h:
        for name in SPECIES:
            y = from_above(name)[:, :, 0]
            half = len(y) * TEXEL / 2
            at = np.minimum((np.arange(len(y)) + 0.5) / len(y) * TOP, TOP - 1).astype(int)
            rows, cols = np.meshgrid(at, at, indexing="ij")
            k = (rows * TOP + cols).ravel(); met = (y > -8).ravel()
            n = np.bincount(k, minlength=TOP * TOP); m = np.bincount(k, met, TOP * TOP)
            s = np.bincount(k, np.where(met, y.ravel(), 0), TOP * TOP)
            out = np.where(m > 0.4 * n, s / np.maximum(m, 1), -9.0)
            h.write(struct.pack("<f", half) + out.astype("<f4").tobytes())
            print(f"{name}: {2 * half:.1f} m across, up to {out.max():.1f} m, {100 * (out > -8).mean():.0f} % covered", flush=True)


@nb.njit(fastmath=True)
def stand(tile, metres, plant, x, z, turn, scale, tall, colour):
    """Sets a plant into the patch: where it is the highest thing."""
    side = tile.shape[0]; k = side / metres; n = plant.shape[0]
    half = n * TEXEL / 2 * scale
    c, s = np.cos(turn), np.sin(turn)
    for j in range(int(np.floor((z - half) * k)), int(np.ceil((z + half) * k)) + 1):
        for i in range(int(np.floor((x - half) * k)), int(np.ceil((x + half) * k)) + 1):
            dx, dz = ((i + 0.5) / k - x) / scale, ((j + 0.5) / k - z) / scale
            u, v = (dx * c + dz * s) / TEXEL + n / 2 - 0.5, (-dx * s + dz * c) / TEXEL + n / 2 - 0.5
            a, b = int(np.floor(u)), int(np.floor(v))
            if a < 0 or b < 0 or a >= n - 1 or b >= n - 1:
                continue
            near = plant[int(round(v)), int(round(u))]
            h = near[0] * tall
            q, r = j % side, i % side
            if near[0] < -5 or h <= tile[q, r, 0]:
                continue
            tile[q, r, 0] = h
            nx, ny, nz = near[1] / scale, near[2] / tall, near[3] / scale
            l = (nx * nx + ny * ny + nz * nz) ** 0.5
            tile[q, r, 1] = (nx * c - nz * s) / l; tile[q, r, 2] = ny / l; tile[q, r, 3] = (nx * s + nz * c) / l
            tile[q, r, 4] = near[4] * (0.35 + 0.75 * near[5])
            for w in range(3):
                tile[q, r, 5 + w] = colour[w] * near[6]


def make_canopy(kind, metres, plan, seed, side=1024):
    """A patch `metres` across, repeating, of the plants of `plan`: for each size of them, the largest
    first, their names, how far apart they stand, the range of their scale."""
    rng = np.random.default_rng(seed); fine = side * 2
    views = {name: from_above(name) for _, names, _, _, _ in plan for name in names}
    tile = np.zeros((fine, fine, 8), np.float64); tile[..., 2] = 1; tile[..., 0] = -0.5
    placed = np.zeros((0, 3)); count = 0
    wrap = lambda d: d - metres * np.round(d / metres)
    for size, names, gap, (least, most), chance in plan:
        tries = int(metres ** 2 / gap ** 2 * 14)
        own = np.zeros((0, 3))
        for _ in range(tries):
            p = rng.uniform(0, metres, 2)
            # (stands of one age, as `planting.rs` has them)
            age = 0.88 + 0.2 * np.sin(2 * np.pi * (p[0] + 0.6 * np.sin(2 * np.pi * p[1] / metres) * metres / 6) / metres) * np.sin(2 * np.pi * p[1] / metres + 1)
            scale = rng.uniform(least, most) * age
            name = names[rng.integers(len(names))]; radius = SPECIES[name]["radius"] * scale
            if len(own) and (np.hypot(*wrap(own[:, :2] - p).T) < gap * np.clip((own[:, 2] + scale) / 2, 0.5, 1.15)).any():
                continue
            if len(placed) and (np.hypot(*wrap(placed[:, :2] - p).T) < placed[:, 2] * (0.86 if size == 3 else 0.74) + radius * 0.42).any():
                continue
            if rng.random() > chance:
                continue
            own = np.vstack([own, [p[0], p[1], scale]])
            spec = SPECIES[name]; h, g = rng.random(2)
            # (a tone of its own, as the trees' shader gives each)
            green = np.array(LEAVES[spec["leaf"]]["green"]) * np.array([0.84 + 0.34 * h, 0.98 + 0.06 * h, 1.08 - 0.22 * h]) * (0.74 + 0.58 * (g * g * 0.6 + g * 0.4))
            stand(tile, metres, views[name], p[0], p[1], rng.uniform(0, 2 * np.pi), scale, scale, green)
            placed = np.vstack([placed, [p[0], p[1], radius]]); count += 1
        placed = placed if len(placed) else placed
    height = tile[..., 0]
    bare = height <= -0.5
    tile[bare, 5:8] = np.array([0.03, 0.035, 0.014]); tile[bare, 4] = 0.3
    # What stands around takes of the sky too
    k = fine / metres; open_ = np.clip(tile[..., 4], 0, 1)
    for reach, deep in ((0.8, 0.9), (2.2, 2.2), (5.5, 4.6)):
        if reach * 6 > metres:
            continue
        around = ndimage.gaussian_filter(np.maximum(height, 0), reach * k, mode="wrap")
        open_ = open_ / (1 + np.clip(around - height, 0, None) / deep)
    half = lambda a: a.reshape(side, 2, side, 2, *a.shape[2:]).mean((1, 3))
    h = half(height); h = np.clip((h - np.percentile(h, 1)) / (np.percentile(h, 99) - np.percentile(h, 1)), 0, 1)
    albedo, normal, open_ = half(tile[..., 5:8]), half(tile[..., 1:4]), half(open_)
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    Image.fromarray(np.dstack([to8(to_srgb(np.clip(albedo, 0, 1))), to8(open_)])).save(f"{OUT}/tiles/{kind}_albedo.png")
    Image.fromarray(np.dstack([to8(normal[..., [0, 2, 1]] * [0.5, 0.5, 1.0] + [0.5, 0.5, 0.0]), to8(h)])).save(f"{OUT}/tiles/{kind}_normal.png")
    print(f"canopy {kind}: {count} plants on {metres:.0f} m, bare {100 * bare.mean():.1f} %, openness {open_.mean():.2f}, albedo {albedo.mean((0, 1)).round(3)}", flush=True)


def make_canopies():
    mape, small, scrub = ["Mape_A", "Mape_B", "Mape_C"], ["Small_A", "Small_B", "Small_C"], ["Scrub_A", "Scrub_B", "Scrub_C"]
    make_canopy("wood", 192.0, [(0, mape * 3 + ["Albizia_A"], 7.4, (0.7, 1.25), 0.85), (1, ["Purau_A", "Purau_B", "Purau_C"], 5.0, (0.8, 1.3), 1.0), (2, small, 3.1, (0.75, 1.35), 1.0)], 77)
    make_canopy("heath", 48.0, [(2, small, 9.0, (0.6, 0.9), 0.35), (3, ["Fern_A", "Fern_B"] * 2 + scrub, 2.1, (0.7, 1.3), 1.0)], 78)


if __name__ == "__main__":
    os.makedirs(f"{OUT}/tiles", exist_ok=True)
    names = sys.argv[1:] or list(SPECIES) + ["tiles", "canopy", "tops"]
    outlines = leaf_outlines()
    if "tiles" in names:
        make_atlas()
        for kind in LAYERS:
            make_tile(kind, outlines)
    form_sizes()
    if "canopy" in names:
        make_canopies()
    if "tops" in names:
        make_tops()
    for name in names:
        if name in SPECIES:
            grow(name, outlines)
