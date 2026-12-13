"""Grows the sea of cloud the journey climbs out above (chapters 5 and 6; `cloud_sea` in
`trade_wind_weather.wesl`): a square of it that repeats, as a solid shape.

Not a plain of domes: it has a plan. Long banks of cloud lie across the wind, their crests high and
their flanks running down in folds into valleys between them, which wander, meet and end; here and there
a tower stands up out of a bank. All of it is made as cumulus are (`grow_clouds.py`): heads packed over
the banks, smaller ones budding from each, and from those, always towards the light and up the slope, so
that a flank is drapery and a crest a cauliflower.

Writes assets/trade_wind/grown/cloudsea.bin: `TWCS`, the volume's size x, y, z (u32), metres a texel
(f32), then the distances (i8, 127 for 500 m, inside negative; x fastest, then y up, then z).

Usage, from the repository's root: python3 docs/trade_wind/grow_cloudsea.py [preview.png] (numpy, scipy, numba)"""
import os, struct, sys, time
import numpy as np
import numba as nb
from scipy import ndimage

SIDE, TALL = 18_000.0, 1_620.0  # metres
TEXEL = 45.0
NX, NY = int(SIDE / TEXEL), int(TALL / TEXEL)
FINE = 2
OUT = "assets/trade_wind/grown/cloudsea.bin"


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def field(n, rng, size, stretch=1.0, turn=0.0, spread=0.45):
    """Smooth noise that repeats over the square, features `size` metres across, longer along `turn`."""
    f = np.fft.fftfreq(n, 1.0 / n)
    kx, kz = np.meshgrid(f, f, indexing="ij")
    c, s = np.cos(turn), np.sin(turn)
    k = np.sqrt(((kx * c + kz * s) * stretch) ** 2 + (-kx * s + kz * c) ** 2)
    k0 = SIDE / size
    v = np.real(np.fft.ifft2(np.fft.fft2(rng.standard_normal((n, n))) * np.exp(-((k - k0) / (spread * k0)) ** 2)))
    return v / v.std()


def banks(n, rng):
    """The plan: how high the cloud's body stands, metres over the volume's floor."""
    # Valleys: where two slow noises cross nought, so that they run on, branch and close
    a = field(n, rng, 6200, 1.7, 0.35)
    b = field(n, rng, 3400, 1.5, 0.9)
    valley = np.minimum(np.abs(a) / 0.75, 0.35 + np.abs(b) / 0.6)
    body = smooth(0.0, 1.0, valley) ** 0.8
    # Crests along the middle of each bank, and the whole rising and falling
    roll = field(n, rng, 7800) * 0.5 + field(n, rng, 2300, 1.4, 0.5) * 0.35
    return 250.0 + body * 590.0 + roll * 95.0 * (0.35 + 0.65 * body), body


def normals(h, step):
    gx = (np.roll(h, -1, 0) - np.roll(h, 1, 0)) / (2 * step); gz = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) / (2 * step)
    n = np.stack([-gx, np.ones_like(h), -gz], -1)
    return n / np.linalg.norm(n, axis=-1, keepdims=True)


def scatter(rng, spacing):
    """Points over the square (repeating), no two nearer than `spacing(x, z)`."""
    from scipy.spatial import cKDTree
    n = int((SIDE / 130.0) ** 2 * 3)
    p = rng.uniform(0, SIDE, (n, 2)); r = spacing(p)
    tree = cKDTree(p, boxsize=SIDE); blocked = np.zeros(n, bool); out = []
    for i in range(n):
        if not blocked[i]:
            out.append(i); blocked[tree.query_ball_point(p[i], r[i])] = True
    return p[out], r[out]


def sphere_points(n):
    k = np.arange(n) + 0.5
    y = 1 - 2 * k / n; a = np.pi * (1 + 5 ** 0.5) * k; r = np.sqrt(1 - y * y)
    return np.c_[r * np.cos(a), y, r * np.sin(a)]


def bud(c, r, n, rng, size, gap, count, least):
    """Smaller heads on heads: on the sides that face out of the cloud and up."""
    from scipy.spatial import cKDTree
    u = sphere_points(count)
    C, R, N = [], [], []
    for p, q, m in zip(c, r, n):
        if q < least:
            continue
        w = u[(u @ m) + 0.55 * u[:, 1] + rng.uniform(-0.35, 0.35, count) > 0.25]
        if len(w) == 0:
            continue
        g = gap * q * rng.lognormal(0, 0.3, len(w)).clip(0.6, 1.7)
        tree = cKDTree(w * q); blocked = np.zeros(len(w), bool); take = []
        for i in rng.permutation(len(w)):
            if not blocked[i]:
                take.append(i); blocked[tree.query_ball_point(w[i] * q, g[i])] = True
        rr = g[take] * size * rng.uniform(0.8, 1.2, len(take))
        C.append(p + w[take] * (q * 0.9 + rr * rng.uniform(-0.1, 0.3, len(take)))[:, None]); R.append(rr); N.append(w[take])
    return np.vstack(C), np.concatenate(R), np.vstack(N)


@nb.njit(fastmath=True, parallel=False)
def fill(solid, step, c, r):
    n, m = solid.shape[0], solid.shape[1]
    for b in range(len(c)):
        q = r[b] / step; x0, y0, z0 = c[b, 0] / step, c[b, 1] / step, c[b, 2] / step
        for i in range(int(np.floor(x0 - q)), int(np.ceil(x0 + q)) + 1):
            for k in range(int(np.floor(z0 - q)), int(np.ceil(z0 + q)) + 1):
                e = q * q - (i + 0.5 - x0) ** 2 - (k + 0.5 - z0) ** 2
                if e <= 0.0:
                    continue
                e = e ** 0.5
                for j in range(max(int(y0 - e), 0), min(int(y0 + e) + 1, m)):
                    solid[i % n, j, k % n] = True


def grow():
    rng = np.random.default_rng(90210)
    n = 400
    h, body = banks(n, rng)
    step = SIDE / n
    nrm = normals(h, step)
    at = lambda f, p: ndimage.map_coordinates(f, (p / step - 0.5).T, order=1, mode="grid-wrap")
    # The heads over the banks: the larger on the crests, small ones in the valleys
    p, s = scatter(rng, lambda p: 150.0 + 210.0 * at(body, p) * rng.uniform(0.6, 1.25, len(p)))
    r = s * 0.92 * rng.uniform(0.85, 1.15, len(p))
    y = at(h, p) - 0.45 * r + rng.uniform(-0.15, 0.25, len(p)) * r
    N = np.stack([at(nrm[..., k], p) for k in range(3)], -1); N /= np.linalg.norm(N, axis=1, keepdims=True)
    C = [np.c_[p[:, 0], y, p[:, 1]]]; R = [r]; Ns = [N]
    # Towers, few, on the banks
    tops = p[np.argsort(-at(body, p) * rng.uniform(0.3, 1, len(p)))][:9]
    for t in tops:
        tall = rng.uniform(260, 560); w = rng.uniform(190, 300); y0 = float(at(h, t[None])[0]); k = y0
        a = rng.uniform(0, 2 * np.pi)
        while k < y0 + tall:
            f = (k - y0) / tall; q = w * (1.1 - 0.45 * f) * rng.uniform(0.85, 1.15)
            o = 0.5 * w * np.array([np.sin(4 * f + a), np.cos(3 * f + a)]) + np.array([0.18, 0.06]) * (k - y0)
            C.append(np.array([[t[0] + o[0], k, t[1] + o[1]]])); R.append(np.array([q])); Ns.append(np.array([[0.0, 1.0, 0.0]]))
            k += q * 0.6
    c, r, nn = np.vstack(C), np.concatenate(R), np.vstack(Ns)
    all_c, all_r = [c], [r]
    for size, gap, count, least in ((0.55, 0.62, 130, 60.0), (0.52, 0.7, 70, 55.0), (0.5, 0.8, 36, 48.0)):
        c, r, nn = bud(c, r, nn, rng, size, gap, count, least)
        all_c.append(c); all_r.append(r)
    c, r = np.vstack(all_c), np.concatenate(all_r)
    # Pulled about by slow swirls that repeat with the square: nothing in the air is as round as a ball
    for size, far in ((3000.0, 90.0), (1100.0, 45.0), (500.0, 18.0)):
        m = max(int(round(SIDE / size)), 1)
        for _ in range(5):
            k = rng.integers(-m, m + 1, 2) * 2 * np.pi / SIDE; ky = rng.uniform(-1, 1) * 2 * np.pi / size
            way = rng.standard_normal(3) * np.array([1, 0.6, 1])
            c = c + far / 2.2 * way * np.sin(c[:, :1] * k[0] + c[:, 2:] * k[1] + c[:, 1:2] * ky + rng.uniform(0, 6.3))
    print(f"{len(c)} heads, the smallest {r.min():.0f} m, the highest top {np.max(c[:, 1] + r):.0f} m")
    f = NX * FINE; fs = TEXEL / FINE
    solid = np.zeros((f, NY * FINE, f), bool)
    fill(solid, fs, c, r)
    # (and solid below)
    hf = ndimage.zoom(np.pad(h, 4, mode="wrap"), f / n, order=1)[int(4 * f / n):int(4 * f / n) + f, int(4 * f / n):int(4 * f / n) + f]
    yy = (np.arange(NY * FINE) + 0.5) * fs
    solid |= yy[None, :, None] < (hf - 120.0)[:, None, :]
    pad = 30
    s = np.pad(solid, ((pad, pad), (0, 0), (pad, pad)), mode="wrap")
    # (nothing loose)
    lab, count = ndimage.label(s); keep = np.bincount(lab.ravel()) > 4000; keep[0] = False; s = keep[lab]; del lab
    d = (ndimage.distance_transform_edt(~s) - ndimage.distance_transform_edt(s)) * fs
    d = ndimage.gaussian_filter(d.astype(np.float32), 0.85)[pad:-pad, :, pad:-pad]
    return d.reshape(NX, FINE, NY, FINE, NX, FINE).mean((1, 3, 5)).astype(np.float32)


# ---- a look at it
@nb.njit(fastmath=True)
def at3(d, x, y, z):
    n, m = d.shape[0], d.shape[1]
    j = y / TEXEL - 0.5; over = 0.0
    if j > m - 1.001:
        over = (j - (m - 1.001)) * TEXEL; j = m - 1.001
    if j < 0:
        over = j * TEXEL; j = 0.0
    i, k = x / TEXEL - 0.5, z / TEXEL - 0.5
    i0, j0, k0 = int(np.floor(i)), int(j), int(np.floor(k)); fi, fj, fk = i - i0, j - j0, k - k0
    s = 0.0
    for a in (0, 1):
        for b in (0, 1):
            for c in (0, 1):
                s += d[(i0 + a) % n, j0 + b, (k0 + c) % n] * (fi if a else 1 - fi) * (fj if b else 1 - fj) * (fk if c else 1 - fk)
    return s + over


@nb.njit(fastmath=True, parallel=True)
def render(d, W, H, eye, yaw, pitch, tanf, sun, out):
    f = np.array([np.sin(yaw) * np.cos(pitch), np.sin(pitch), np.cos(yaw) * np.cos(pitch)]); rt = np.array([np.cos(yaw), 0.0, -np.sin(yaw)]); up = np.cross(f, rt)
    for py in nb.prange(H):
        for px in range(W):
            a = (px + 0.5 - W / 2) / (H / 2) * tanf; b = (H / 2 - py - 0.5) / (H / 2) * tanf
            v = f + rt * a + up * b; v = v / (v[0] ** 2 + v[1] ** 2 + v[2] ** 2) ** 0.5
            t = 0.0; T = 1.0; L = 0.0; A = 0.0; m = 0.0
            for _ in range(260):
                x, y, z = eye[0] + v[0] * t, eye[1] + v[1] * t, eye[2] + v[2] * t
                if (y > TALL and v[1] > 0) or t > 60000:
                    break
                e = at3(d, x, y, z)
                if e > 0:
                    t += max(e * 0.8, 6 + t * 0.002); continue
                tau = 0.0; q = 0.0
                for g in (35.0, 70.0, 150.0, 330.0, 800.0):
                    w = at3(d, x + sun[0] * (q + g / 2), y + sun[1] * (q + g / 2), z + sun[2] * (q + g / 2)); q += g
                    tau += min(max((10 - w) / 70, 0), 1) * g * 0.016
                sky = min(max(0.5 + at3(d, x, y + 260.0, z) / 520.0, 0.08), 1.0)
                dens = min(-e / 45 + 0.1, 1.0); dt = 16.0 + t * 0.002; k = T * (1 - np.exp(-dens * 0.05 * dt)); T *= np.exp(-dens * 0.05 * dt)
                L += k * (np.exp(-tau) + 0.42 * np.exp(-0.35 * tau) + 0.18 * np.exp(-0.1 * tau)); A += k * sky; m += k * t; t += dt
                if T < 0.02:
                    break
            out[py, px, 0] = L; out[py, px, 1] = A; out[py, px, 2] = T; out[py, px, 3] = m / max(1 - T, 1e-3)


def picture(d, path):
    from PIL import Image
    ims = []
    for eye, yaw, pitch, tanf in ((np.array([9000.0, 1750.0, 2000.0]), 0.4, -0.16, 0.6), (np.array([3000.0, 1250.0, 8000.0]), 2.2, -0.05, 0.6)):
        W, H = 1200, 675; out = np.zeros((H, W, 4)); sun = np.array([0.8, 0.5, 0.25]); sun /= np.linalg.norm(sun)
        render(d, W, H, eye, yaw, pitch, tanf, sun, out)
        L, A, T, m = out[..., 0], out[..., 1], out[..., 2], out[..., 3]
        c = L[..., None] * np.array([0.82, 0.78, 0.72]) * 0.62 + A[..., None] * np.array([0.18, 0.21, 0.30])
        haze = 1 - np.exp(-m / 30000)[..., None]; c = c * (1 - haze) + np.array([0.55, 0.62, 0.74]) * haze
        sky = np.array([0.22, 0.38, 0.72]) * np.ones((H, W, 1)); c = c + sky * T[..., None]
        ims.append((np.clip(np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055), 0, 1) * 255).astype(np.uint8))
    Image.fromarray(np.vstack(ims)).save(path)


if __name__ == "__main__":
    start = time.time()
    d = grow()
    with open(OUT, "wb") as f:
        f.write(b"TWCS" + struct.pack("<3I", NX, NY, NX) + struct.pack("<f", TEXEL))
        # (a byte a texel: half a kilometre either way is as far as a stride goes)
        f.write((np.clip(d / 500.0, -1, 1) * 127).round().astype(np.int8).transpose(2, 1, 0).tobytes())
    print(f"the sea of cloud in {time.time() - start:.0f} s, {os.path.getsize(OUT) / 1e6:.1f} MB")
    if len(sys.argv) > 1:
        picture(d, sys.argv[1])
