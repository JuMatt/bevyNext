"""Grows what lies on the sea: its foam's pattern and the wind's marks.

- *foam* (`sea_foam.bin`): foam is carried by the water under it. Where water wells up it is pushed
  aside, and gathers where the cells of rising water meet: not the straight walls of a honeycomb but
  a net of threads and knots round holes of every size, as light gathers into the net on a pool's
  floor (it is the same sum: the density of points each moved a little along a random field's
  slopes). Then eddies draw the net out and fold it. 256 x 256, repeating, its values evenly spread
  from 0 to 1, as the sea's shader (`bevy_fft`) wants them: foam is where they are over 1 less its
  share of the surface.
- *marks* (`sea_marks.bin`): from the air the open sea is never one blue. Rows of smooth and ruffled
  water along the wind, gusts' dark paws, and slicks: thin lines kilometres long that wander where
  two waters meet. 1024 x 1024 of 30 m, repeating: how much of the sun's light the sea sends back
  there, 0 to 1 (over 255), for `sea.rs` to lay on the map.

Usage, from the repository's root: python3 docs/trade_wind/grow_sea.py [preview.png]   (numpy, Pillow)"""
import os, sys
import numpy as np

OUT = "assets/trade_wind/grown"


def waves(n):
    k = np.fft.fftfreq(n) * n
    return np.meshgrid(k, k)


def field(rng, n, spectrum):
    """A repeating random field with that spectrum (a function of the waves along x and y, in waves
    across the tile), its spread 1; in Fourier space."""
    kx, ky = waves(n)
    f = np.fft.fft2(rng.standard_normal((n, n))) * spectrum(kx, ky)
    f[0, 0] = 0
    return f / np.fft.ifft2(f).real.std()


def band(at, wide):
    return lambda kx, ky: np.exp(-0.5 * (np.log(np.maximum(np.hypot(kx, ky), 1e-6) / at) / wide) ** 2)


def sample(a, x, y):
    """`a` at texture places, repeating."""
    n = a.shape[0]
    x, y = x * n - 0.5, y * n - 0.5
    i, j = np.floor(x).astype(np.int64), np.floor(y).astype(np.int64)
    fx, fy = x - i, y - j
    i0, i1, j0, j1 = i % n, (i + 1) % n, j % n, (j + 1) % n
    return (a[j0, i0] * (1 - fx) + a[j0, i1] * fx) * (1 - fy) + (a[j1, i0] * (1 - fx) + a[j1, i1] * fx) * fy


def slopes(f):
    """The slopes of a field given in Fourier space, per tile."""
    kx, ky = waves(f.shape[0])
    return np.fft.ifft2(2j * np.pi * kx * f).real, np.fft.ifft2(2j * np.pi * ky * f).real


def gather(x, y, n):
    """How many points fall on each of n x n cells, each shared between four."""
    u, v = (x % 1) * n - 0.5, (y % 1) * n - 0.5
    i, j = np.floor(u).astype(np.int64), np.floor(v).astype(np.int64)
    fx, fy = u - i, v - j
    out = np.zeros(n * n)
    for di, dj, w in ((0, 0, (1 - fx) * (1 - fy)), (1, 0, fx * (1 - fy)), (0, 1, (1 - fx) * fy), (1, 1, fx * fy)):
        out += np.bincount(((j + dj) % n) * n + (i + di) % n, w, n * n)
    return out.reshape(n, n)


def foam(n=256):
    rng = np.random.default_rng(5)
    fine = 1024
    total = np.zeros((n, n))
    # Two ages of it: an old wide net, and a young small one in its holes
    for cells, drawn, share in ((7.5, 1.05, 1.0), (19.0, 0.95, 0.45)):
        side = 2600
        g = (np.arange(side) + 0.5) / side
        x, y = np.meshgrid(g, g); x = x.ravel() + rng.uniform(-0.5, 0.5, side * side) / side; y = y.ravel() + rng.uniform(-0.5, 0.5, side * side) / side
        # Pushed along the slopes of where the water wells up
        sx, sy = slopes(field(rng, fine, band(cells, 0.42)))
        reach = drawn / (2 * np.pi * cells) ** 2
        x, y = x + sample(sx, x, y) * reach, y + sample(sy, x, y) * reach
        # Drawn out and folded by eddies, large and small
        for turn, pull in ((3.2, 0.030), (8.0, 0.013), (20.0, 0.0045)):
            ex, ey = slopes(field(rng, fine, band(turn, 0.35)))
            scale = np.sqrt((ex ** 2 + ey ** 2).mean())
            for _ in range(4):
                dx, dy = sample(ey, x, y) / scale, -sample(ex, x, y) / scale
                x, y = x + dx * pull / 4, y + dy * pull / 4
        d = gather(x, y, n); d /= d.mean()
        total += share * np.log1p(d * 1.6)
    # (a breath of blur: two texels are the finest the shader can draw without a crawl)
    kx, ky = waves(n)
    total = np.fft.ifft2(np.fft.fft2(total) * np.exp(-0.5 * (np.hypot(kx, ky) / n * 2 * np.pi * 0.55) ** 2)).real
    rank = np.empty(n * n); rank[np.argsort(total, axis=None)] = np.arange(n * n) / (n * n - 1)
    return rank.reshape(n, n)


def marks(n=1024):
    rng = np.random.default_rng(9)
    # The trade wind's way over the map (`WIND` in `cumulus.rs`): 3 east to 1 south
    along = lambda kx, ky: (3 * kx + ky) / 10 ** 0.5
    across = lambda kx, ky: (-kx + 3 * ky) / 10 ** 0.5
    # (a tile is 30.7 km across: waves across it, so 340 is 90 m)
    rows = lambda wide, length, loose: lambda kx, ky: np.exp(-0.5 * (along(kx, ky) / (30720 / length)) ** 2) * np.exp(-0.5 * (np.log(np.maximum(np.abs(across(kx, ky)), 1e-6) / (30720 / wide)) / loose) ** 2)
    real = lambda f: np.fft.ifft2(f).real
    fine = real(field(rng, n, rows(230, 2600, 0.5)))
    broad = real(field(rng, n, rows(900, 6500, 0.5)))
    gusts = real(field(rng, n, lambda kx, ky: np.exp(-0.5 * ((along(kx, ky) / (30720 / 2400)) ** 2 + (across(kx, ky) / (30720 / 1100)) ** 2))))
    # Where two waters meet: along the level lines of a slow field, here and there
    slow = real(field(rng, n, lambda kx, ky: band(2.6, 0.5)(0.6 * along(kx, ky) * 2.2, across(kx, ky)))) + 0.05 * real(field(rng, n, band(16.0, 0.4)))
    sx = (np.roll(slow, -1, 1) - np.roll(slow, 1, 1)) / 2; sy = (np.roll(slow, -1, 0) - np.roll(slow, 1, 0)) / 2
    steep = np.maximum(np.hypot(sx, sy), 1e-4)
    some = np.clip(real(field(rng, n, band(6.0, 0.5))) * 1.1 - 0.1, 0, 1)
    slick = sum(np.exp(-0.5 * ((slow - level) / steep / wide) ** 2) for level, wide in ((0.15, 2.6), (-0.9, 1.5), (1.2, 1.7))) * some
    light = np.exp(0.13 * fine * (0.6 + 0.4 * np.tanh(gusts)) + 0.14 * broad + 0.16 * gusts) * (1 - 0.34 * np.clip(slick, 0, 1))
    return np.clip(light / np.percentile(light, 99.5), 0.2, 1)


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    f, m = foam(), marks()
    (f * 255 + 0.5).astype(np.uint8).tofile(f"{OUT}/sea_foam.bin")
    (m * 255 + 0.5).astype(np.uint8).tofile(f"{OUT}/sea_marks.bin")
    print(f"foam {f.shape}, marks {m.shape}: mean {m.mean():.2f}, 5 to 95 % {np.percentile(m, 5):.2f} to {np.percentile(m, 95):.2f}")
    if len(sys.argv) > 1:
        from PIL import Image
        to = lambda a: Image.fromarray((np.clip(a, 0, 1) * 255).astype(np.uint8))
        s = Image.new("L", (1560, 1040))
        for k, cover in enumerate((0.1, 0.25, 0.5)):
            t = np.tile(f, (2, 2)); s.paste(to(np.clip((t - (1 - cover)) / 0.12 + 0.5, 0, 1)), (k * 520, 0))
        s.paste(to(np.tile(f, (2, 2))), (0, 520)); s.paste(to(m).resize((512, 512)), (520, 520)); s.paste(to(m[:256, :256]).resize((512, 512)), (1040, 520))
        s.save(sys.argv[1])
