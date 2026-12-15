"""A lagoon's depths from one true-colour satellite picture of it (north up, no labels): Bora Bora's,
from a Pleiades picture, half a metre a pixel.

Over the white coral sand of a lagoon the water's colour says how deep it is: light comes back
from the bottom less the deeper it lies, green light most clearly (Lyzenga's model): the green of a
pixel G, of the sand under a few centimetres Gb, of water too deep to see the bottom Gd, give
depth = ln((Gb - Gd) / (G - Gd)) / 2K, with 2K = 0.13 per metre (clear lagoon water). Gb and Gd
are the picture's own (the brightest and darkest of its lagoon). Where the bottom itself is dark
(coral heads, their blue under their green), it is taken as shallow.

The picture is laid on the map by its vegetation against the elevation model's land; the lagoon is
what its reef encloses (`reef_rim.r32` < 0), its land the model's. Writes, beside the map:
`lagoon_depth.u16` (centimetres, 65535 where there is none) on its own grid of `cell` metres,
and `lagoon_depth.json` (where that grid lies on the map's: its first cell's middle in the map's
fractional columns and rows, and map cells per texel). The game uses it in the lagoon in place of
its made-up depths (`Dem::sea_depth`).

The picture is not kept with the map, nor anything but these two files.

Usage: python3 lagoon_depth.py assets/trade_wind/society picture.jpg -16.500 -151.741 [cell metres, 4]"""
import json
import os
import sys

import numpy as np
from PIL import Image
from scipy import ndimage, signal

folder, path = sys.argv[1], sys.argv[2]
lat, lon = float(sys.argv[3]), float(sys.argv[4])
cell = float(sys.argv[5]) if len(sys.argv) > 5 else 4.0
meta = json.load(open(os.path.join(folder, "height.json")))
H = np.memmap(os.path.join(folder, "height.r32"), "<f4", mode="r", shape=(meta["height"], meta["width"]))
lw, lh = meta["leeward_width"], meta["leeward_height"]
rim = np.fromfile(os.path.join(folder, "reef_rim.r32"), "<f4").reshape(lh, lw)
me, ms = 30.87 * np.cos(np.radians(abs(lat))), 30.72  # true metres a map cell here

# The picture, decoded small enough to work with (a JPEG decodes straight to 1/2, 1/4, 1/8)
Image.MAX_IMAGE_PIXELS = None
im = Image.open(path)
shrink = 1
while im.size[0] // (shrink * 2) >= 3000:
    shrink *= 2
im.draft("RGB", (im.size[0] // shrink, im.size[1] // shrink))
a = np.asarray(im.convert("RGB")).astype(np.float32)
r, g, b = a[..., 0], a[..., 1], a[..., 2]
print(f"{os.path.basename(path)}: {a.shape[1]} x {a.shape[0]} pixels as read")

# Its vegetation (green over blue), less the reef crest's thin green edge, against the model's land
veg = (b < 0.88 * g) & (g > 35) & (g < 200)
veg = ndimage.binary_opening(veg, iterations=3)
row_c, col_c = (meta["lat0"] - lat) / meta["dlat"], (lon - meta["lon0"]) / meta["dlon"]
half = int(12000.0 / 30.0)
r0, c0 = int(row_c) - half, int(col_c) - half
sub = (np.array(H[r0:r0 + 2 * half, c0:c0 + 2 * half]) > 0.5).astype(np.float32)


def search(scales, q):
    L = ndimage.gaussian_filter(ndimage.zoom(veg.astype(np.float32), 1 / q, order=1), 1.5)
    L -= L.mean()
    best = None
    for s in scales:
        sr, sc = s * q / ms, s * q / me
        ny, nx = int(sub.shape[0] / sr), int(sub.shape[1] / sc)
        if ny < L.shape[0] or nx < L.shape[1]:
            continue
        gy, gx = np.mgrid[0:ny, 0:nx]
        S = ndimage.gaussian_filter(ndimage.map_coordinates(sub, [gy * sr, gx * sc], order=1), 1.5)
        S -= S.mean()
        cc = signal.fftconvolve(S, L[::-1, ::-1], mode="valid")
        k = np.unravel_index(np.argmax(cc), cc.shape)
        window = S[k[0]:k[0] + L.shape[0], k[1]:k[1] + L.shape[1]]
        score = cc[k] / (np.sqrt((L * L).sum() * (window * window).sum()) + 1e-6)
        if best is None or score > best[0]:
            best = (score, s, r0 + k[0] * sr, c0 + k[1] * sc)
    return best


coarse = search(np.geomspace(1.0, 12.0, 60), 8)
score, s, row0, col0 = search(np.linspace(coarse[1] * 0.96, coarse[1] * 1.04, 17), 4)
print(f"  laid on the map: {s:.2f} m a pixel, correlation {score:.3f}")

# The depth from the water's colour
lagoon_px = None
gy, gx = np.mgrid[0:a.shape[0], 0:a.shape[1]]
rows, cols = row0 + gy * s / ms, col0 + gx * s / me
ri, ci = np.clip(rows.astype(int), 0, lh - 1), np.clip(cols.astype(int), 0, lw - 1)
Hl = np.array(H[:lh, :lw])
inside = (rim[ri, ci] < 0.0) & (Hl[ri, ci] <= 0.5) & (rows >= 0) & (cols >= 0) & (rows < lh) & (cols < lw)
gl = ndimage.median_filter(g, size=3)
Gd = np.percentile(gl[inside], 2.0)
Gb = np.percentile(gl[inside], 99.7)
depth = np.log((Gb - Gd) / np.maximum(gl - Gd, 0.8)) / 0.13
depth = np.clip(depth, 0.25, 35.0)
# (a dark bottom in shallow water: coral heads and their rubble, their blue no stronger than their green)
dark_bottom = (b < 0.97 * g) & (gl < Gb * 0.8) & inside
depth = np.where(dark_bottom, np.minimum(depth, 1.8), depth)
depth = ndimage.median_filter(depth, size=5)
print(f"  lagoon's green: bright sand {Gb:.0f}, deep water {Gd:.0f}; depths over the lagoon: "
      f"median {np.median(depth[inside]):.1f} m, 10th {np.percentile(depth[inside], 10):.1f}, 90th {np.percentile(depth[inside], 90):.1f}")

# Onto a grid of `cell` metres laid on the map's: its first texel's middle at map (row, col) = (R0, C0)
top, left = rows.min(), cols.min()
nrow = int((rows.max() - top) * ms / cell)
ncol = int((cols.max() - left) * me / cell)
tr = np.arange(nrow) * cell / ms + top
tc = np.arange(ncol) * cell / me + left
py = (tr - row0) * ms / s
px = (tc - col0) * me / s
PY, PX = np.meshgrid(py, px, indexing="ij")
d = ndimage.map_coordinates(depth, [PY, PX], order=1, cval=0.0)
ok = ndimage.map_coordinates(inside.astype(np.float32), [PY, PX], order=1, cval=0.0) > 0.5
out = np.where(ok, np.clip(d * 100.0, 0, 65534), 65535).astype("<u2")
out.tofile(os.path.join(folder, "lagoon_depth.u16"))
json.dump({"row0": float(top), "col0": float(left), "rows": nrow, "cols": ncol,
           "row_step": cell / ms, "col_step": cell / me, "cell": cell}, open(os.path.join(folder, "lagoon_depth.json"), "w"), indent=1)
print(f"  {ncol} x {nrow} texels of {cell:.0f} m, {ok.mean() * 100:.0f} % of them lagoon")

# a look at it
if os.environ.get("DEPTH_DEBUG"):
    view = np.where(ok, d, np.nan)
    v = np.clip(view / 25.0, 0, 1)
    rgb = np.stack([0.6 * (1 - v) + 0.05, 0.95 * (1 - v) + 0.2 * v, 0.95 * (1 - v * 0.4)], -1)
    rgb[~ok] = (0.08, 0.1, 0.12)
    Image.fromarray((rgb * 255).astype(np.uint8)).save(os.environ["DEPTH_DEBUG"])
