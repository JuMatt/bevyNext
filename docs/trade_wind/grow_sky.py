"""Grows the high clouds: what lies under a trade-wind sky's top, six to eight kilometres up, and is
what a sunset is painted on.

`high_clouds.bin`, 2048 x 2048, two bytes a texel, repeating, its values evenly spread from 0 to 1
(a cloud is where they are over 1 less its share of the sky, so the shader can thicken and thin them
without one of their edges going soft):

- *altocumulus*, the first byte, 16 km a tile: a thin sheet of cloud cooled from above and warmed
  from below turns over in cells a few hundred metres across, each a small heap of billows with clear
  air sinking round it. They stand in rows where waves run through the layer, closer here and further
  apart there, and no two are as large.
- *cirrus*, the second, 25 km a tile: ice falling out of small tufts, drawn out for kilometres by the
  wind that changes on the way down. Grains are smeared along a wind that bends (a line integral),
  dense at the tuft and thinning down its trail: filaments at every width, hooked at their heads.

Usage, from the repository's root: python3 docs/trade_wind/grow_sky.py [preview.png]
(numpy, OpenCV, Pillow)"""
import os, sys
import numpy as np
import cv2

OUT = "assets/trade_wind/grown"
N = 2048


def waves(n):
    k = np.fft.fftfreq(n) * n
    return np.meshgrid(k, k)


def noise(rng, n, at, wide=0.35, stretch=1.0):
    """A repeating random field of waves about `at` across the tile, its spread 1."""
    kx, ky = waves(n)
    k = np.hypot(kx * stretch, ky / stretch)
    f = np.fft.fft2(rng.standard_normal((n, n))) * np.exp(-0.5 * (np.log(np.maximum(k, 1e-6) / at) / wide) ** 2)
    f[0, 0] = 0
    a = np.fft.ifft2(f).real
    return (a / a.std()).astype(np.float32)


def fractal(rng, n, first, last, fall):
    """Waves from `first` to `last` across the tile, their height falling as k ** -fall."""
    kx, ky = waves(n)
    k = np.maximum(np.hypot(kx, ky), 1e-6)
    f = np.fft.fft2(rng.standard_normal((n, n))) * k ** -(fall + 1.0) * (k >= first) * (k <= last)
    f[0, 0] = 0
    a = np.fft.ifft2(f).real
    return (a / a.std()).astype(np.float32)


def moved(a, dx, dy):
    """`a` read `dx`, `dy` texels away, repeating."""
    n = a.shape[0]
    x, y = np.meshgrid(np.arange(n, dtype=np.float32), np.arange(n, dtype=np.float32))
    return cv2.remap(a, (x + dx) % n, (y + dy) % n, cv2.INTER_LINEAR, borderMode=cv2.BORDER_WRAP)


def curl(psi, strength):
    """The eddies of a stream function: texels of way along x and y, `strength` at their spread."""
    u = np.roll(psi, -1, 0) - np.roll(psi, 1, 0)
    v = np.roll(psi, 1, 1) - np.roll(psi, -1, 1)
    s = strength / np.sqrt((u * u + v * v).mean() / 2)
    return u * s, v * s


def even(a):
    """The same field with its values evenly spread over 0 to 1."""
    order = np.argsort(a, axis=None, kind="stable")
    out = np.empty(a.size, np.float32)
    out[order] = (np.arange(a.size, dtype=np.float32) + 0.5) / a.size
    return out.reshape(a.shape)


def altocumulus(rng):
    # Where the cells stand: rows across the wind, drawn about by slow eddies and gathered by them
    rows, columns = 46, 40
    j, i = np.meshgrid(np.arange(rows), np.arange(columns), indexing="ij")
    x = (i + 0.5 * (j % 2) + rng.normal(0, 0.16, i.shape)) / columns
    y = (j + rng.normal(0, 0.13, i.shape)) / rows
    for at, strength in ((2.6, 0.030), (6.0, 0.010)):
        psi, phi = noise(rng, 512, at), noise(rng, 512, at)
        ex, ey = curl(psi, strength)
        gx, gy = np.roll(phi, -1, 1) - np.roll(phi, 1, 1), np.roll(phi, -1, 0) - np.roll(phi, 1, 0)
        s = strength * 0.6 / gx.std()
        u, v = (x % 1 * 512).astype(int) % 512, (y % 1 * 512).astype(int) % 512
        x, y = x + ex[v, u] + gx[v, u] * s, y + ey[v, u] + gy[v, u] * s
    # Each a heap of a few billows
    out = np.zeros((N, N), np.float32)
    cell = N / columns
    for cx, cy in zip(x.ravel(), y.ravel()):
        size = cell * np.clip(rng.lognormal(-0.95, 0.28), 0.2, 0.62)
        high = rng.uniform(0.55, 1.0)
        turned = rng.uniform(0, np.pi)
        for k in range(rng.integers(4, 9)):
            r, a = size * 0.85 * np.sqrt(rng.uniform()), rng.uniform(0, 2 * np.pi)
            dx, dy = r * np.cos(a) * 1.25, r * np.sin(a) * 0.8
            px = cx * N + dx * np.cos(turned) - dy * np.sin(turned)
            py = cy * N + dx * np.sin(turned) + dy * np.cos(turned)
            wide = size * rng.uniform(0.36, 0.72)
            reach = int(wide * 2.2) + 1
            u, v = np.arange(int(px) - reach, int(px) + reach + 1), np.arange(int(py) - reach, int(py) + reach + 1)
            d = ((u - px)[None, :] ** 2 + (v - py)[:, None] ** 2) / wide ** 2
            heap = high * np.exp(-d * 1.1).astype(np.float32)
            at = np.ix_(v % N, u % N)
            # (billows lie against each other: the higher of two, with a little of both)
            old = out[at]
            out[at] = np.maximum(old, heap) + 0.35 * np.minimum(old, heap)
    for at, strength in ((26.0, 3.2), (80.0, 0.9)):
        dx, dy = curl(noise(rng, N, at), strength)
        out = moved(out, dx, dy)
    # Between them a veil, thicker here and there; wisps at their edges
    return out + 0.10 * noise(rng, N, 9.0, 0.5) + 0.05 * noise(rng, N, 60.0, 0.4) + 0.055 * fractal(rng, N, 80, 800, 0.8)


def drawn(rng, source, bend, steps, stride):
    """`source` smeared down the wind: along x, bent by the stream function `bend`."""
    du, dv = curl(bend, 1.0)
    u, v = 1.0 + du * 0.11, dv * 0.11
    s = np.hypot(u, v)
    u, v = u / s, v / s
    x, y = np.meshgrid(np.arange(N, dtype=np.float32), np.arange(N, dtype=np.float32))
    total = np.zeros((N, N), np.float32)
    for k in range(steps):
        t = k / steps
        # (thick where it leaves the tuft, thinning down the trail)
        w = (1.0 - t) ** 1.5 * (1.0 - np.exp(-k / 5.0))
        total += w * cv2.remap(source, x % N, y % N, cv2.INTER_LINEAR, borderMode=cv2.BORDER_WRAP)
        a = cv2.remap(u, x % N, y % N, cv2.INTER_LINEAR, borderMode=cv2.BORDER_WRAP)
        b = cv2.remap(v, x % N, y % N, cv2.INTER_LINEAR, borderMode=cv2.BORDER_WRAP)
        x = x - a * stride
        y = y - b * stride
    return (total - total.mean()) / total.std()


def cirrus(rng):
    bend = noise(rng, N, 1.4, 0.2)
    family = np.clip(noise(rng, N, 5.0, 0.5) * 0.55 + 0.5, 0, 1.6)
    total = np.zeros((N, N), np.float32)
    # Trails of every width, the widest the faintest; those of one level a little across another's
    for at, over, weight, steps in ((45.0, 0.7, 0.5, 420), (110.0, 1.2, 0.7, 460), (260.0, 1.3, 0.9, 480), (520.0, 1.0, 0.8, 360)):
        tufts = np.clip(noise(rng, N, at, 0.5) - over, 0, None) * family
        level = bend + noise(rng, N, 1.6, 0.2) * 0.3
        total += weight * drawn(rng, tufts.astype(np.float32), level, steps, 2.0)
    dx, dy = curl(noise(rng, N, 8.0), 1.2)
    total = moved(total, dx, dy)
    # (the threads lie in the haze they have shed)
    soft = lambda s: cv2.GaussianBlur(np.pad(total, 64, mode="wrap"), (0, 0), s)[64:-64, 64:-64]
    return 0.5 * soft(1.1) + 0.7 * soft(5.0) + 0.7 * soft(16.0)


def main():
    rng = np.random.default_rng(6)
    a, b = even(altocumulus(rng)), even(cirrus(rng))
    data = np.stack([a, b], -1)
    data = (data * 255.0 + 0.5).astype(np.uint8)
    os.makedirs(OUT, exist_ok=True)
    data.tofile(f"{OUT}/high_clouds.bin")
    print("high_clouds.bin:", data.shape)
    if len(sys.argv) > 1:
        from PIL import Image
        smooth = lambda lo, hi, v: (lambda t: t * t * (3 - 2 * t))(np.clip((v - lo) / (hi - lo), 0, 1))
        rows = []
        mass = even(noise(rng, N, 3.0, 0.5))
        for v, share in ((a, 0.75), (b, 0.5)):
            s = share * smooth(0.25, 0.8, mass)
            d = (smooth(1 - s, 1 - s + 0.55, v) * smooth(0.0, 0.25, s))[..., None] * 0.85
            c = np.array([86, 108, 148]) * (1 - d) + np.array([232, 176, 150]) * d
            rows.append(c[300:1100, 200:1600])
        Image.fromarray(np.concatenate(rows, 0).clip(0, 255).astype(np.uint8)).save(sys.argv[1])


if __name__ == "__main__":
    main()
