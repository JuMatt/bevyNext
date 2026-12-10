"""Raise Tahiti's summit massif to its real height (Trade Wind, chapter 5).

The four-island elevation model (Copernicus GLO-30, `assets/trade_wind/islands/height.r32`)
tops out at 1,836 m; Orohena is 2,241 m (the journey design's open question: chapter 5 ends on
that summit). The model is low over the whole summit massif (its sharp peaks smoothed away), so
its relief above 800 m is stretched about its highest point until that point stands at 2,241 m:
the full stretch within 2.5 km of it, easing to none at 7 km. Ridges keep their lines and steepen.
The cells authored to match a photograph (Tahiti Iti, `fit_skyline.py`) are 20 km away.

Run from the repository root: python3 docs/trade_wind/raise_summit.py
It keeps the model as it was in `height_before_summit.r32` and always works from that copy, so
running it twice gives the same result. The same is done to `height_orig.r32` (kept as
`height_orig_before_summit.r32`): the game takes the cells where the two differ for authored
(no sharpening, less detail), and the summit must not be.
"""
import json
import os
import shutil

import numpy as np

FOLDER = "assets/trade_wind/islands"
TOP = 2241.0      # Orohena, metres
BASE = 800.0      # what lies below this is left as it is
FULL = 2500.0     # metres from the summit within which the whole stretch applies
NONE = 7000.0     # and beyond which none does

meta = json.load(open(os.path.join(FOLDER, "height.json")))
w, h = meta["width"], meta["height"]


def kept(name):
    """The model in `name` as it was before this script, kept beside it."""
    path = os.path.join(FOLDER, name + ".r32")
    before = os.path.join(FOLDER, name + "_before_summit.r32")
    if not os.path.exists(before):
        shutil.copyfile(path, before)
    return path, np.fromfile(before, dtype="<f4").reshape(h, w)


path, z = kept("height")
row, col = np.unravel_index(np.argmax(z), z.shape)
peak = float(z[row, col])
k = (TOP - BASE) / (peak - BASE)
rows = (np.arange(h) - row)[:, None] * meta["metres_south"]
cols = (np.arange(w) - col)[None, :] * meta["metres_east"]
d = np.hypot(rows, cols)
t = np.clip((d - FULL) / (NONE - FULL), 0.0, 1.0)
weight = 1.0 - t * t * (3.0 - 2.0 * t)
stretch = 1.0 + (k - 1.0) * weight


def raised(z):
    return np.where(z > BASE, BASE + (z - BASE) * stretch, z).astype("<f4")


out = raised(z)
out.tofile(path)
orig_path, orig = kept("height_orig")
raised(orig).tofile(orig_path)

meta["max"] = float(out.max())
json.dump(meta, open(os.path.join(FOLDER, "height.json"), "w"), indent=1)
print(f"summit at row {row} col {col}: {peak:.0f} m -> {out[row, col]:.0f} m (stretch {k:.3f})")
for level in (1200, 1500, 1700, 1800, 2000):
    area = (out > level).sum() * meta["metres_east"] * meta["metres_south"] / 1e6
    print(f"  above {level} m: {area:.1f} km2")
