"""Grows the trade wind's cumulus: solid shapes, not noise cut off at a height.

A cumulus is what is left of a handful of thermals: each rises from the level where its vapour
turns to cloud (one level for all of them: the flat base), and rolls over at its top into a head
like a cauliflower's, smaller heads budding from larger ones. So: towers on a footprint, each a
column of balls; buds on their upper sides, and buds on those; the whole cut flat below.

Each is stored as a distance field, which lets the shader (`trade_wind_cumulus.wesl`) stride
through clear air, find the surface exactly, and spend its samples in the last metres of cloud and
on the way to the sun. What is smaller than some thirty metres is the shader's noise.

Writes assets/trade_wind/grown/clouds.bin: `TWCL`, the number of clouds, a volume's size x, y, z
(u32); then each cloud's distances (f16, in widths of the cloud, inside negative; x fastest, then
y up, then z), and before them, for each, how tall it is (f32, its top over its width).

Usage, from the repository's root: python3 docs/trade_wind/grow_clouds.py [preview.png] (numpy, scipy, numba)"""
import os, struct, sys, time
import numpy as np
import numba as nb
from scipy import ndimage

NX, NY, NZ = 112, 80, 112  # what is stored; the width is 1, so the height it holds is NY / NX
FINE = 2  # grown this much finer
OUT = "assets/trade_wind/grown/clouds.bin"
BASE = 0.045  # the flat base's height in the volume

# `towers`: how many, how far from the middle (over the half width), their radius and height
# (over the width). `buds`: how much they bulge. `stretch`: the footprint along x beside z.
CLOUDS = [
    dict(seed=1, towers=16, spread=0.86, radius=(0.045, 0.115), height=(0.10, 0.56), stretch=1.5, heads=2),  # a tall one, one head over the rest
    dict(seed=2, towers=20, spread=0.92, radius=(0.04, 0.10), height=(0.07, 0.36), stretch=1.8, heads=3),  # broad, uneven
    dict(seed=3, towers=11, spread=0.66, radius=(0.055, 0.135), height=(0.14, 0.64), stretch=1.2, heads=1),  # a tower
    dict(seed=4, towers=22, spread=0.96, radius=(0.035, 0.085), height=(0.05, 0.22), stretch=2.4, heads=4),  # a long low bank
    dict(seed=5, towers=9, spread=0.62, radius=(0.06, 0.14), height=(0.10, 0.32), stretch=1.4, heads=1),  # a small fair-weather one
    dict(seed=6, towers=15, spread=0.84, radius=(0.04, 0.1), height=(0.05, 0.19), stretch=1.9, heads=3),  # a flat one
    dict(seed=7, towers=30, spread=0.98, radius=(0.04, 0.11), height=(0.10, 0.40), stretch=2.2, heads=4),  # the cap over a mountain
    dict(seed=8, towers=7, spread=0.6, radius=(0.045, 0.11), height=(0.05, 0.2), stretch=1.5, heads=2),  # a shred
]


def sphere_points(n):
    k = np.arange(n) + 0.5
    y = 1 - 2 * k / n
    a = np.pi * (1 + 5 ** 0.5) * k
    r = np.sqrt(1 - y * y)
    return np.c_[r * np.cos(a), y, r * np.sin(a)]


def spread_out(points, spacing, rng):
    from scipy.spatial import cKDTree
    order = rng.permutation(len(points)); spacing = np.broadcast_to(spacing, len(points))
    tree = cKDTree(points); taken, blocked = [], np.zeros(len(points), bool)
    for i in order:
        if not blocked[i]:
            taken.append(i); blocked[tree.query_ball_point(points[i], spacing[i])] = True
    return np.array(taken)


def buds(c, r, up, gap, size, out, rng, count=220):
    """Balls budding from the ball `c`, `r`: on its upper sides mostly."""
    u = sphere_points(count)
    lean = u[:, 1] * up + rng.uniform(-0.5, 0.5, count)
    u = u[lean > -0.25]
    g = gap * r * rng.lognormal(0, 0.3, len(u)).clip(0.6, 1.7)
    i = spread_out(u * r, g, rng)
    rr = g[i] * size * rng.uniform(0.8, 1.15, len(i))
    return c + u[i] * (r * out + rr * rng.uniform(-0.15, 0.3, len(i)))[:, None], rr


def balls(spec, rng):
    C, R = [], []
    half = 0.46 * spec["spread"]
    tall = spec["height"]
    foot = []
    # Where the strongest thermals are: the towers round them are the tall ones
    core = []
    for _ in range(spec["heads"]):
        a, d = rng.uniform(0, 2 * np.pi), half * rng.uniform(0.05, 0.7)
        core.append([d * np.cos(a) * np.sqrt(spec["stretch"]), d * np.sin(a) / np.sqrt(spec["stretch"]), rng.uniform(0.55, 1.0)])
    core[0][2] = 1.0
    for k in range(spec["towers"]):
        for _ in range(40):
            a, d = rng.uniform(0, 2 * np.pi), half * np.sqrt(rng.uniform(0, 1))
            p = np.array([d * np.cos(a) * np.sqrt(spec["stretch"]), d * np.sin(a) / np.sqrt(spec["stretch"])])
            if all(np.linalg.norm(p - q) > 0.062 for q in foot):
                break
        foot.append(p)
        middle = max(g * np.exp(-((p[0] - x) ** 2 + (p[1] - z) ** 2) / (2 * 0.105 ** 2)) for x, z, g in core)
        h = tall[0] + (tall[1] - tall[0]) * np.clip(middle * rng.uniform(0.75, 1.1) + rng.uniform(-0.05, 0.1), 0, 1) ** 1.15
        r = rng.uniform(*spec["radius"]) * (0.75 + 0.5 * middle)
        # A column of balls from the base to the head, leaning a little downwind
        lean = rng.uniform(-0.12, 0.12, 2) + np.array([0.1, 0.0])
        y = BASE + r * 0.35
        top = BASE + h - r * 0.8
        while True:
            t = np.clip((y - BASE) / max(h, 1e-3), 0, 1)
            q = r * (0.92 + 0.3 * np.sin(3.0 * t + rng.uniform(-0.4, 0.4))) * rng.uniform(0.82, 1.12) * (1.0 if y < top else 0.82)
            C.append([p[0] + lean[0] * (y - BASE) + rng.uniform(-0.25, 0.25) * r, y, p[1] + lean[1] * (y - BASE) + rng.uniform(-0.25, 0.25) * r]); R.append(q)
            if y >= top:
                break
            y = min(y + q * rng.uniform(0.6, 0.85), max(top, y + 1e-4))
    C, R = np.array(C), np.array(R)
    all_c, all_r = [C], [R]
    c2, r2 = [], []
    for c, r in zip(C, R):
        a, b = buds(c, r, 0.9, 0.62, 0.56, 0.86, rng)
        c2.append(a); r2.append(b)
    C2, R2 = np.vstack(c2), np.concatenate(r2)
    all_c.append(C2); all_r.append(R2)
    c3, r3 = [], []
    for c, r in zip(C2, R2):
        if r < 0.018:
            continue
        a, b = buds(c, r, 0.8, 0.7, 0.5, 0.88, rng, 90)
        c3.append(a); r3.append(b)
    C3, R3 = np.vstack(c3), np.concatenate(r3)
    all_c.append(C3); all_r.append(R3)
    c4, r4 = [], []
    for c, r in zip(C3, R3):
        if r < 0.012 or rng.uniform() < 0.35:
            continue
        a, b = buds(c, r, 0.7, 0.8, 0.5, 0.9, rng, 40)
        c4.append(a); r4.append(b)
    all_c.append(np.vstack(c4)); all_r.append(np.concatenate(r4))
    c, r = np.vstack(all_c), np.concatenate(all_r)
    # Nothing in the air is as round as that: the whole pulled about by slow swirls
    for size, far in ((0.28, 0.030), (0.12, 0.014), (0.055, 0.006)):
        k = rng.standard_normal((6, 3)); k *= rng.uniform(0.7, 1.4, (6, 1)) * 2 * np.pi / size / np.linalg.norm(k, axis=1, keepdims=True)
        phase = rng.uniform(0, 2 * np.pi, (6, 3)); way = rng.standard_normal((6, 3))
        c = c + far * sum(way[n] * np.sin(c @ k[n] + phase[n, 0])[:, None] for n in range(6)) / 2.4
    return c, r


@nb.njit(fastmath=True)
def fill(solid, step, c, r):
    nx, ny, nz = solid.shape
    for b in range(len(c)):
        x0, y0, z0 = (c[b, 0] + 0.5) / step, c[b, 1] / step, (c[b, 2] + 0.5) / step
        q = r[b] / step
        for i in range(max(int(x0 - q), 0), min(int(x0 + q) + 2, nx)):
            for j in range(max(int(y0 - q), 0), min(int(y0 + q) + 2, ny)):
                for k in range(max(int(z0 - q), 0), min(int(z0 + q) + 2, nz)):
                    d = ((i - x0) ** 2 + (j - y0) ** 2 + (k - z0) ** 2) ** 0.5 - q
                    if d < solid[i, j, k]:
                        solid[i, j, k] = d


def grow(spec):
    rng = np.random.default_rng(spec["seed"] * 101 + 3)
    c, r = balls(spec, rng)
    # Inside the volume, whatever came of it
    over = max(1.0, np.max((np.abs(c[:, [0, 2]]).max(1) + r)) / 0.47, np.max(c[:, 1] + r) / (NY / NX - 0.03))
    c[:, [0, 2]] /= over; c[:, 1] = BASE + (c[:, 1] - BASE) / over; r /= over
    n = (NX * FINE, NY * FINE, NZ * FINE); step = 1.0 / (NX * FINE)
    f = np.full(n, 99.0, np.float32)
    fill(f, step, c, r)
    y = (np.arange(n[1]) * step)[None, :, None]
    noise = ndimage.gaussian_filter(rng.standard_normal((n[0], n[2])), 9, mode="nearest"); noise /= noise.std()
    base = BASE + 0.0035 * noise[:, None, :]
    solid = (f < 0) & (y > base)
    # (one body: loose crumbs go)
    lab, count = ndimage.label(solid); sizes = np.bincount(lab.ravel()); keep = sizes > 600; keep[0] = False
    solid = keep[lab]
    d = (ndimage.distance_transform_edt(~solid) - ndimage.distance_transform_edt(solid)) * step
    d = ndimage.gaussian_filter(d.astype(np.float32), 0.9)
    d = d.reshape(NX, FINE, NY, FINE, NZ, FINE).mean((1, 3, 5))
    height = float((np.flatnonzero((d < 0).any((0, 2))).max() + 1) / NX)
    return d.astype(np.float32), height


# ---- a look at them --------------------------------------------------------------------------

@nb.njit(fastmath=True)
def at(s, x, y, z):
    nx, ny, nz = s.shape
    x = min(max(x * nx - 0.5, 0.0), nx - 1.001); y = min(max(y * nx - 0.5, 0.0), ny - 1.001); z = min(max(z * nx - 0.5, 0.0), nz - 1.001)
    i, j, k = int(x), int(y), int(z); fx, fy, fz = x - i, y - j, z - k
    a = (s[i, j, k] * (1 - fx) + s[i + 1, j, k] * fx) * (1 - fy) + (s[i, j + 1, k] * (1 - fx) + s[i + 1, j + 1, k] * fx) * fy
    b = (s[i, j, k + 1] * (1 - fx) + s[i + 1, j, k + 1] * fx) * (1 - fy) + (s[i, j + 1, k + 1] * (1 - fx) + s[i + 1, j + 1, k + 1] * fx) * fy
    return a * (1 - fz) + b * fz


@nb.njit(fastmath=True)
def look(s, x, y, z):
    """The distance at a point, outside the volume too (from its box)."""
    h = s.shape[1] / s.shape[0]
    qx = min(max(x, 0.004), 0.996); qy = min(max(y, 0.004), h - 0.004); qz = min(max(z, 0.004), 0.996)
    off = ((x - qx) ** 2 + (y - qy) ** 2 + (z - qz) ** 2) ** 0.5
    return at(s, qx, qy, qz) + off


NOISE = 128


def noise_volume():
    """The fine structure, a cube that repeats: r: heads on heads (round bulges with creases
    between them, three sizes: a cauliflower's), g: the same finer, b: smooth swirls, for what
    is torn and thin."""
    rng = np.random.default_rng(77)
    n = NOISE
    g = np.stack(np.meshgrid(*[(np.arange(n) + 0.5) / n] * 3, indexing="ij"), -1).astype(np.float32)

    def heads(cells, seed):
        from scipy.spatial import cKDTree
        r = np.random.default_rng(seed)
        i = np.stack(np.meshgrid(*[np.arange(cells)] * 3, indexing="ij"), -1).reshape(-1, 3)
        p = (i + r.uniform(0.08, 0.92, i.shape)) / cells
        d, _ = cKDTree(p, boxsize=1.0).query(g.reshape(-1, 3), k=1, workers=-1)
        q = np.clip(d * cells / 0.95, 0, 1).reshape(n, n, n)
        return np.sqrt(np.clip(1 - q * q, 0, 1))

    def swirl(freq):
        f = np.fft.fftfreq(n) * n; r = np.sqrt(f[:, None, None] ** 2 + f[None, :, None] ** 2 + f[None, None, :] ** 2)
        v = np.real(np.fft.ifftn(np.fft.fftn(rng.standard_normal((n, n, n))) * np.exp(-((r - freq) / (0.5 * freq)) ** 2)))
        return v / v.std()

    a, b, c, d = heads(4, 1), heads(8, 2), heads(16, 3), heads(31, 4)
    red = a * 0.54 + b * 0.3 + c * 0.16
    green = b * 0.2 + c * 0.45 + d * 0.35
    blue = swirl(3) * 0.5 + swirl(6) * 0.3 + swirl(13) * 0.2
    level = lambda v: np.clip((v - np.percentile(v, 0.5)) / (np.percentile(v, 99.5) - np.percentile(v, 0.5)), 0, 1)
    return np.stack([level(red), level(green), level(blue)], -1).astype(np.float32)


@nb.njit(fastmath=True)
def tiled(v, x, y, z, ch):
    n = v.shape[0]
    x = (x % 1.0) * n - 0.5; y = (y % 1.0) * n - 0.5; z = (z % 1.0) * n - 0.5
    i, j, k = int(np.floor(x)), int(np.floor(y)), int(np.floor(z)); fx, fy, fz = x - i, y - j, z - k
    s = 0.0
    for a in (0, 1):
        for b in (0, 1):
            for c in (0, 1):
                s += v[(i + a) % n, (j + b) % n, (k + c) % n, ch] * (fx if a else 1 - fx) * (fy if b else 1 - fy) * (fz if c else 1 - fz)
    return s


@nb.njit(fastmath=True)
def cloud(s, v, x, y, z, metres, fine):
    """Metres outside the cloud at a point of the volume (negative inside), its noise counted:
    the shader's own `cloud_distance`."""
    d = look(s, x, y, z) * metres
    if d > 130.0 or d < -160.0:
        return d
    h = (y - 0.045) * metres
    rise = min(max(h / 260.0, 0.0), 1.0)
    X, Y, Z = x * metres, y * metres, z * metres
    heads = tiled(v, X / 620.0, Y / 620.0, Z / 620.0, 0)
    d += (0.46 - heads) * (34.0 + 96.0 * rise)
    if fine and abs(d) < 60.0:
        torn = tiled(v, X / 900.0, Y / 900.0, Z / 900.0, 2)
        small = tiled(v, X / 260.0 + 0.3, Y / 260.0, Z / 260.0 + 0.7, 1)
        d += (0.5 - small) * (14.0 + 26.0 * rise) + max(torn - 0.5, 0.0) * 46.0 * (1.0 - 0.6 * rise)
    return max(d, -h * 0.9 + 6.0 * (heads - 0.5))


@nb.njit(fastmath=True, parallel=True)
def render(s, v3, W, H, eye, fwd, right, up, tanf, sun, metres, out):
    for py in nb.prange(H):
        for px in range(W):
            a = (px + 0.5 - W / 2) / (H / 2) * tanf; b = (H / 2 - py - 0.5) / (H / 2) * tanf
            d0 = fwd[0] + right[0] * a + up[0] * b; d1 = fwd[1] + right[1] * a + up[1] * b; d2 = fwd[2] + right[2] * a + up[2] * b
            l = (d0 * d0 + d1 * d1 + d2 * d2) ** 0.5; d0 /= l; d1 /= l; d2 /= l
            T = 1.0; L = 0.0; A = 0.0; t = 0.0
            for _ in range(160):
                x, y, z = eye[0] + d0 * t, eye[1] + d1 * t, eye[2] + d2 * t
                d = cloud(s, v3, x, y, z, metres, True)
                if d > 0.0:
                    t += max(d * 0.6, 9.0) / metres
                    if t > 6:
                        break
                    continue
                dt = 11.0
                dens = min(max(-d / 34.0, 0.0), 1.0)
                tau = 0.0; q = 0.0
                for e in (28.0, 46.0, 90.0, 190.0, 380.0):
                    q += e * 0.5
                    v = cloud(s, v3, x + sun[0] * q / metres, y + sun[1] * q / metres, z + sun[2] * q / metres, metres, False)
                    q += e * 0.5
                    tau += min(max((6.0 - v) / 50.0, 0.0), 1.0) * e * 0.024
                o = look(s, x, y + 160.0 / metres, z) * metres
                sky = min(max(0.5 + o / 260.0, 0.06), 1.0)
                li = np.exp(-tau) + 0.42 * np.exp(-0.35 * tau) + 0.18 * np.exp(-0.1 * tau)
                w = T * (1 - np.exp(-dens * 0.05 * dt)); T *= np.exp(-dens * 0.05 * dt)
                L += w * li; A += w * sky
                t += dt / metres
                if T < 0.02:
                    break
            out[py, px, 0] = L; out[py, px, 1] = A; out[py, px, 2] = T


def picture(volumes, path, noise):
    from PIL import Image
    rows = []
    sun = np.array([-0.62, 0.63, -0.2]); sun /= np.linalg.norm(sun)
    for k, (s, h) in enumerate(volumes):
        out = np.zeros((300, 460, 3)); p = np.radians(6.0)
        fwd = np.array([0, np.sin(p), np.cos(p)]); right = np.array([1.0, 0, 0]); up = np.cross(fwd, right)
        render(s, noise, 460, 300, np.array([0.5, 0.18, 0.5]) - fwd * 2.0, fwd, right, up, 0.25, sun, [2600.0, 2800.0, 2200.0, 2600.0, 1300.0, 1500.0, 4200.0, 900.0][k], out)
        L, A, T = out[..., 0], out[..., 1], out[..., 2]
        v = np.linspace(1, 0, 300)[:, None]
        sky = np.dstack([0.16 + 0.2 * (1 - v), 0.34 + 0.2 * (1 - v), 0.72 + 0.08 * (1 - v)]) * np.ones((300, 460, 1))
        c = L[..., None] * np.array([0.80, 0.78, 0.74]) * 0.62 + A[..., None] * np.array([0.17, 0.22, 0.31]) + sky * T[..., None]
        rows.append((np.clip(np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055), 0, 1) * 255).astype(np.uint8))
    Image.fromarray(np.vstack([np.hstack(rows[i:i + 4]) for i in range(0, 8, 4)])).save(path)


if __name__ == "__main__":
    start = time.time()
    volumes = [grow(spec) for spec in CLOUDS]
    with open(OUT, "wb") as f:
        f.write(b"TWCL" + struct.pack("<4I", len(volumes), NX, NY, NZ))
        f.write(struct.pack(f"<{len(volumes)}f", *[h for _, h in volumes]))
        for s, _ in volumes:
            f.write(np.clip(s, -1, 1).transpose(2, 1, 0).astype("<f2").tobytes())
    noise = noise_volume()
    with open(OUT.replace("clouds.bin", "cloud_noise.bin"), "wb") as f:
        rgba = np.concatenate([noise, np.ones((NOISE, NOISE, NOISE, 1), np.float32)], -1)
        f.write((rgba.transpose(2, 1, 0, 3) * 255 + 0.5).astype(np.uint8).tobytes())
    print(f"{len(volumes)} clouds in {time.time() - start:.1f} s, tops over widths", [round(h, 2) for _, h in volumes])
    if len(sys.argv) > 1:
        picture(volumes, sys.argv[1], noise)
