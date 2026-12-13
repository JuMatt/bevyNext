"""Grows the tower of cloud over the high island: what the canoe steers by from the first day to
the last, seen from a hundred and thirty kilometres out to sea (`Weather::Tower` in `journey.rs`,
`tall` in `trade_wind_weather.wesl`).

A solid shape, as the trade wind's cumulus are (`grow_clouds.py`), but of another family: the trade
wind is lifted by the mountains all day, so a whole bank of cumulus stands over them, and out of
the bank a few great towers, the tallest going on up to where the air is too thin to climb. Each is a
column of heads on heads, broader at its shoulders, leaning a little downwind.

Writes assets/trade_wind/grown/tower.bin: `TWTO`, the volume's size x, y, z (u32), then the distances
(f16, in widths of the volume, inside negative; x fastest, then y up, then z).

Usage, from the repository's root: python3 docs/trade_wind/grow_tower.py [preview.png] (numpy, scipy, numba)"""
import os, struct, sys, time
import numpy as np
from scipy import ndimage
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import grow_clouds as gc

NX, NY, NZ = 176, 108, 176
FINE = 2
OUT = "assets/trade_wind/grown/tower.bin"
# The flat base's height in the volume, and how many metres the volume is wide in the game
BASE = 0.03
METRES = 24_000.0

# Towers: where (over the width, from the middle), how tall, how wide, how much the head swells.
# The way there is from the west, so what matters is what they make against the sky along z (north
# on the left): two heads, the northern one the taller, and the sky between them. No other cloud
# has that: it is known at a glance from the first day to the last
TOWERS = [
    (0.000, -0.060, 0.535, 0.047, 1.45),
    (0.015, 0.068, 0.425, 0.043, 1.40),
    (-0.020, -0.155, 0.290, 0.041, 1.20),
    (0.040, 0.160, 0.250, 0.040, 1.15),
    (0.115, 0.000, 0.260, 0.044, 1.10),
    (-0.110, 0.015, 0.215, 0.042, 1.10),
    (0.000, -0.240, 0.165, 0.037, 1.00),
    (0.015, 0.250, 0.140, 0.036, 1.00),
]
# The bank they stand in: how many small towers, its half length (z) and half breadth (x)
BANK, LONG, BROAD = 110, 0.36, 0.23
LEAN = np.array([-0.03, -0.11])


def column(x, z, tall, radius, swell, rng, C, R):
    """A column of balls from the base to a head, its sides uneven: bulges where one thermal has
    overtaken another, waists between them."""
    y = BASE + radius * 0.3
    top = BASE + tall - radius * swell * 0.8
    a = rng.uniform(0, 2 * np.pi, 3)
    while True:
        t = np.clip((y - BASE) / tall, 0, 1)
        # (broad at the foot, a waist, shoulders, the head)
        q = radius * (1.15 - 0.35 * np.exp(-((t - 0.42) / 0.2) ** 2) + (swell - 1.0) * gc_smooth(0.55, 0.9, t)) * rng.uniform(0.86, 1.14)
        wander = radius * 0.35 * np.array([np.sin(7.0 * t + a[0]), np.sin(6.0 * t + a[1])])
        c = np.array([x, z]) + LEAN * (y - BASE) + wander
        C.append([c[0], y, c[1]]); R.append(q)
        # (and two or three more beside it: a tower is a bundle of them, not a pole)
        for _ in range(3):
            b = rng.uniform(0, 2 * np.pi); e = q * rng.uniform(0.45, 0.85); s = q * rng.uniform(0.5, 0.8)
            C.append([c[0] + e * np.cos(b), y + rng.uniform(-0.4, 0.4) * q, c[1] + e * np.sin(b)]); R.append(s)
        if y >= top:
            break
        y = min(y + q * rng.uniform(0.5, 0.75), max(top, y + 1e-4))


def gc_smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def balls(rng):
    C, R = [], []
    for x, z, tall, radius, swell in TOWERS:
        column(x, z, tall, radius, swell, rng, C, R)
    # The bank: thickest and tallest round the towers, thinning to single heads at its ends
    feet = []
    for _ in range(BANK):
        for _ in range(30):
            a, d = rng.uniform(0, 2 * np.pi), np.sqrt(rng.uniform(0, 1))
            p = np.array([BROAD * d * np.cos(a), LONG * d * np.sin(a)])
            if all(np.linalg.norm(p - q) > 0.028 for q in feet):
                break
        feet.append(p)
        near = max(np.exp(-((p[0] - t[0]) ** 2 + (p[1] - t[1]) ** 2) / (2 * 0.09 ** 2)) * t[2] for t in TOWERS)
        tall = 0.035 + 0.30 * near * rng.uniform(0.45, 1.0) + 0.05 * rng.uniform(0, 1) ** 2
        column(p[0], p[1], tall, rng.uniform(0.020, 0.034) * (0.8 + 1.1 * near), 1.0, rng, C, R)
    C, R = np.array(C), np.array(R)
    all_c, all_r = [C], [R]
    c, r = C, R
    # Heads on heads, three times over
    for least, up, gap, size, out, count in ((0.0, 0.75, 0.62, 0.55, 0.88, 200), (0.010, 0.7, 0.7, 0.5, 0.9, 90), (0.0075, 0.6, 0.8, 0.5, 0.92, 40)):
        new_c, new_r = [], []
        for a, b in zip(c, r):
            if b < least:
                continue
            x, y = gc.buds(a, b, up, gap, size, out, rng, count)
            new_c.append(x); new_r.append(y)
        c, r = np.vstack(new_c), np.concatenate(new_r)
        all_c.append(c); all_r.append(r)
    c, r = np.vstack(all_c), np.concatenate(all_r)
    # (nothing in the air is as round as a ball: the whole pulled about by slow swirls)
    for size, far in ((0.22, 0.016), (0.09, 0.008), (0.04, 0.0035)):
        k = rng.standard_normal((6, 3)); k *= rng.uniform(0.7, 1.4, (6, 1)) * 2 * np.pi / size / np.linalg.norm(k, axis=1, keepdims=True)
        phase = rng.uniform(0, 2 * np.pi, (6, 3)); way = rng.standard_normal((6, 3))
        c = c + far * sum(way[n] * np.sin(c @ k[n] + phase[n, 0])[:, None] for n in range(6)) / 2.4
    return c, r


def grow():
    rng = np.random.default_rng(4242)
    c, r = balls(rng)
    n = (NX * FINE, NY * FINE, NZ * FINE); step = 1.0 / (NX * FINE)
    f = np.full(n, 99.0, np.float32)
    gc.fill(f, step, c, r)
    y = (np.arange(n[1]) * step)[None, :, None]
    solid = (f < 0) & (y > BASE)
    lab, _ = ndimage.label(solid); sizes = np.bincount(lab.ravel()); keep = sizes > 3000; keep[0] = False
    solid = keep[lab]
    d = (ndimage.distance_transform_edt(~solid) - ndimage.distance_transform_edt(solid)) * step
    d = ndimage.gaussian_filter(d.astype(np.float32), 0.8)
    return d.reshape(NX, FINE, NY, FINE, NZ, FINE).mean((1, 3, 5)).astype(np.float32)


def picture(d, path):
    from PIL import Image
    noise = gc.noise_volume()
    sun = np.array([-0.62, 0.50, -0.35]); sun /= np.linalg.norm(sun)
    rows = []
    for yaw in (1.45, 1.85):
        W, H = 900, 760
        out = np.zeros((H, W, 3)); p = np.radians(3.0)
        fwd = np.array([np.sin(yaw) * np.cos(p), np.sin(p), np.cos(yaw) * np.cos(p)]); right = np.array([np.cos(yaw), 0, -np.sin(yaw)]); up = np.cross(fwd, right)
        gc.render(d, noise, W, H, np.array([0.5, 0.31, 0.5]) - fwd * 3.2, fwd, right, up, 0.12, sun, METRES, out)
        L, A, T = out[..., 0], out[..., 1], out[..., 2]
        v = np.linspace(1, 0, H)[:, None]
        sky = np.dstack([0.16 + 0.2 * (1 - v), 0.34 + 0.2 * (1 - v), 0.72 + 0.08 * (1 - v)]) * np.ones((H, W, 1))
        c = L[..., None] * np.array([0.80, 0.78, 0.74]) * 0.62 + A[..., None] * np.array([0.17, 0.22, 0.31]) + sky * T[..., None]
        rows.append((np.clip(np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055), 0, 1) * 255).astype(np.uint8))
    Image.fromarray(np.hstack(rows)).save(path)


if __name__ == "__main__":
    start = time.time()
    d = grow()
    with open(OUT, "wb") as f:
        f.write(b"TWTO" + struct.pack("<3I", NX, NY, NZ))
        f.write(np.clip(d, -1, 1).transpose(2, 1, 0).astype("<f2").tobytes())
    inside = d < 0
    print(f"the tower in {time.time() - start:.1f} s; top at {np.flatnonzero(inside.any((0, 2))).max() / NX:.3f} of the width, {inside.mean() * 100:.1f} % of the volume")
    if len(sys.argv) > 1:
        picture(d, sys.argv[1])
