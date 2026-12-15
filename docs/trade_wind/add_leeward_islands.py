"""Builds the map of the Society Islands: the Windward Islands' map (`assets/trade_wind/islands`:
Tahiti, Moorea, Tetiaroa, Maiao) and the Leeward Islands (Huahine, Raiatea, Taha'a, Bora Bora)
from an SRTM GL1 elevation model (OpenTopography's `output_SRTMGL1.tif`, 16-bit integers, one
arc-second, WGS 84).

- SRTM's grid has its cells' middles on whole arc-seconds, Copernicus' (the Windward Islands')
  half a cell away: the SRTM heights are taken at the islands' cells' middles, by cubic
  interpolation on land (linear where a cell touches the sea, so the coast does not ring).
- The radar's artefacts on the steepest heights are taken out first: single cells standing over
  (or sunk under) all their neighbours by more than 20 m, and cells whose cross-section is sharper
  than the Copernicus model's ever is (a crest more than 60 m over the mean of the cells either
  side, 120 m diagonally), drawn back to that.
- Otemanu, Bora Bora's peak, is drawn up towards its surveyed height (`OTEMANU=0` leaves it).
- The Windward map's cells are kept as they are, edits included; the two models do not overlap on
  land. The world's origin stays at the middle of Tahiti's own grid.

Writes `<out>/height.r32`, `<out>/height_orig.r32` and `<out>/height.json` as
`merge_islands.py` does.

Usage: python3 add_leeward_islands.py output_SRTMGL1.tif assets/trade_wind/islands assets/trade_wind/society"""
import json
import os
import sys

import numpy as np
from PIL import Image

src, windward, out = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(out, exist_ok=True)
Image.MAX_IMAGE_PIXELS = None
image = Image.open(src)
srtm = np.asarray(image).astype(np.float32)
scale, tie = image.tag_v2.get(33550), image.tag_v2.get(33922)
dlon, dlat = float(scale[0]), float(scale[1])
lon0, lat0 = float(tie[3]), float(tie[4])
srtm[(srtm == -32768) | ~np.isfinite(srtm)] = 0.0
srtm = np.maximum(srtm, 0.0)
land = srtm > 0.5
print(f"SRTM: {srtm.shape[1]} x {srtm.shape[0]} cells, land {land.sum()} cells, highest {srtm.max():.0f} m")


def neighbours(a):
    """The 8 neighbours of every cell (edges repeated), in a stack."""
    p = np.pad(a, 1, mode="edge")
    h, w = a.shape
    return np.stack([p[1 + dj:1 + dj + h, 1 + di:1 + di + w] for dj in (-1, 0, 1) for di in (-1, 0, 1) if (di, dj) != (0, 0)])


# Spikes and pits: a cell over its second-highest neighbour (under its second-lowest) by 20 m
n = np.sort(neighbours(srtm), axis=0)
spike = land & (srtm > n[-2] + 20.0)
pit = land & (srtm < n[1] - 20.0)
srtm = np.where(spike, n[-2], np.where(pit, n[1], srtm))
print(f"  {spike.sum()} spikes and {pit.sum()} pits taken out")

# Cross-sections sharper than the real ground's: in each of the four directions through a cell,
# its height over the mean of the two cells either side, at most 60 m (120 m diagonally, the
# cells being further apart); twice, as a cell drawn down leaves its neighbours sharper
changed = np.zeros_like(land)
for _ in range(2):
    p = np.pad(srtm, 1, mode="edge")
    h, w = srtm.shape
    at = lambda di, dj: p[1 + dj:1 + dj + h, 1 + di:1 + di + w]
    cap = np.minimum.reduce([
        (at(-1, 0) + at(1, 0)) * 0.5 + 60.0,
        (at(0, -1) + at(0, 1)) * 0.5 + 60.0,
        (at(-1, -1) + at(1, 1)) * 0.5 + 120.0,
        (at(1, -1) + at(-1, 1)) * 0.5 + 120.0,
    ])
    over = land & (srtm > cap)
    changed |= over
    srtm = np.where(over, cap, srtm)
    # and the same for troughs
    floor = np.maximum.reduce([
        (at(-1, 0) + at(1, 0)) * 0.5 - 60.0,
        (at(0, -1) + at(0, 1)) * 0.5 - 60.0,
        (at(-1, -1) + at(1, 1)) * 0.5 - 120.0,
        (at(1, -1) + at(-1, 1)) * 0.5 - 120.0,
    ])
    under = land & (srtm < floor)
    changed |= under
    srtm = np.where(under, floor, srtm)
print(f"  {changed.sum()} cells with too sharp a cross-section drawn back")

meta = json.load(open(os.path.join(windward, "height.json")))
assert abs(meta["dlon"] - dlon) < 1e-9 and abs(meta["dlat"] - dlat) < 1e-9, "different cell sizes"
ow, oh = meta["width"], meta["height"]
# Where the Windward map's cells lie in SRTM's: SRTM's cell k has its middle at k (its corner
# at k - 1/2); the Windward cell i's middle is at SRTM's `col + i`, `col` a whole number and a half
col = (meta["lon0"] - lon0) / dlon
row = (lat0 - meta["lat0"]) / dlat
assert abs(col - np.floor(col) - 0.5) < 1e-3 and abs(row - np.floor(row) - 0.5) < 1e-3, "not half a cell apart"
# The merged grid is the Windward one, with whole cells added to the west and north to cover SRTM
add_w, add_n = int(np.ceil(col)), int(np.ceil(row))
sh, sw = srtm.shape
right = max(ow, int(np.ceil(sw - 1 - col)) + 1)
bottom = max(oh, int(np.ceil(sh - 1 - row)) + 1)
width, height = add_w + right, add_n + bottom
print(f"Merged grid {width} x {height} ({width * height / 1e6:.1f} M cells): {add_w} columns added to the west, {add_n} rows to the north")

# SRTM at the merged cells' middles: merged cell (m, n) lies at SRTM (m - add_w + col, n - add_n + row),
# always half-way between two SRTM cells each way, so the interpolation's weights are fixed:
# cubic (Keys) -1/16, 9/16, 9/16, -1/16; linear 1/2, 1/2 where any of the 4 x 4 cells is sea
pad = 3
padded = np.pad(srtm, pad, mode="constant")  # (sea round it)
lee_w = min(width, int(np.ceil(sw - 1 - col)) + add_w + 2)
lee_h = min(height, int(np.ceil(sh - 1 - row)) + add_n + 2)
low_c = np.floor(np.arange(lee_w) - add_w + col + pad).astype(int)  # the tap left of the middle
low_r = np.floor(np.arange(lee_h) - add_n + row + pad).astype(int)
cubic = np.array([-1.0, 9.0, 9.0, -1.0], np.float32) / 16.0
cx = [np.clip(low_c + k, 0, padded.shape[1] - 1) for k in (-1, 0, 1, 2)]
ry = [np.clip(low_r + k, 0, padded.shape[0] - 1) for k in (-1, 0, 1, 2)]
sea = padded <= 0.5
along = sum(w * padded[:, c] for w, c in zip(cubic, cx))
along_lin = 0.5 * (padded[:, cx[1]] + padded[:, cx[2]])
sea_x = sea[:, cx[0]] | sea[:, cx[1]] | sea[:, cx[2]] | sea[:, cx[3]]
cub = sum(w * along[r] for w, r in zip(cubic, ry))
lin = 0.5 * (along_lin[ry[1]] + along_lin[ry[2]])
wet = sea_x[ry[0]] | sea_x[ry[1]] | sea_x[ry[2]] | sea_x[ry[3]]
leeward = np.zeros((height, width), np.float32)
leeward[:lee_h, :lee_w] = np.where(wet, lin, np.maximum(cub, 0.5 * lin))
leeward[leeward <= 0.5] = 0.0
print(f"  SRTM resampled: land {np.sum(leeward > 0.5)} cells, highest {leeward.max():.0f} m")

# Otemanu, Bora Bora's monolith of black basalt, stands 727 m; the radar saw 590, its sheer walls
# and narrow top lost between 30 m cells (Pahia, 661 m, likewise: 559). Its relief above 350 m is
# stretched about its top until that stands at 660 m (the game's sharpening of the high ground
# puts some 70 m more on such a peak), the whole stretch within 1 km of it, easing to none at
# 2 km; its ridges keep their lines and steepen. (As `raise_summit.py` does for Orohena.)
def stretch(field, lat, lon, target, base, full, none):
    lat0n, lon0n = meta["lat0"] + add_n * dlat, meta["lon0"] - add_w * dlon
    r, c = int((lat0n - lat) / dlat), int((lon - lon0n) / dlon)
    k = int(400.0 / 30.0)
    window = field[r - k:r + k + 1, c - k:c + k + 1]
    tr, tc = np.unravel_index(np.argmax(window), window.shape)
    tr, tc, top = r - k + tr, c - k + tc, float(window.max())
    factor = (target - base) / (top - base)
    n = int(none / 29.0) + 1
    jj, ii = np.mgrid[tr - n:tr + n + 1, tc - n:tc + n + 1]
    dist = np.hypot((jj - tr) * meta["metres_south"], (ii - tc) * meta["metres_east"])
    t = np.clip((none - dist) / (none - full), 0.0, 1.0)
    w = t * t * (3.0 - 2.0 * t)
    z = field[tr - n:tr + n + 1, tc - n:tc + n + 1]
    field[tr - n:tr + n + 1, tc - n:tc + n + 1] = np.where(z > base, base + (z - base) * (1.0 + (factor - 1.0) * w), z)
    print(f"  Otemanu: {top:.0f} m drawn up to {field[tr, tc]:.0f} m (relief above {base:.0f} m times {factor:.2f})")
if os.environ.get("OTEMANU", "1") != "0":
    stretch(leeward, -16.5000, -151.7408, 660.0, 350.0, 1000.0, 2000.0)

merged = leeward.copy()
original = leeward.copy()
edited = np.fromfile(os.path.join(windward, "height.r32"), "<f4").reshape(oh, ow)
unedited = np.fromfile(os.path.join(windward, "height_orig.r32"), "<f4").reshape(oh, ow)
window = leeward[add_n:add_n + oh, add_w:add_w + ow]
both = (window > 0.5) & (edited > 0.5)
print(f"  land in both models: {both.sum()} cells (none expected)")
merged[add_n:add_n + oh, add_w:add_w + ow] = edited
original[add_n:add_n + oh, add_w:add_w + ow] = unedited
merged.astype("<f4").tofile(os.path.join(out, "height.r32"))
original.astype("<f4").tofile(os.path.join(out, "height_orig.r32"))

# The Leeward Islands' barrier reefs. The elevation model has no sea floor, and the game's own
# reef (a fringing reef some 250 to 1,150 m off the nearest land, `Dem::reef_distance`) would ring
# every motu with a reef of its own and leave the ocean's depths in the middle of Bora Bora's
# lagoon. Here the reef is where these islands have it: the motus stand on it (their ocean shore
# some 150 m inside its crest), and it runs on from motu to motu, round the high islands and
# between Raiatea and Taha'a, which share one; where there are no motus it lies 600 m to 1.2 km
# off the high islands' shores. Written for the Leeward window: `reef_rim.r32`, metres from the
# crest (negative inside, in the lagoon), and `motus.u8`, 1 on a motu's land (low islands on the
# reef: the model saw the tops of their palms and made them wooded hills twenty metres high; the
# game flattens them as it does Tetiaroa's). `leeward_reefs.py` then draws the reefs as satellite
# pictures show them.
from scipy import ndimage
east, south = meta["metres_east"], meta["metres_south"]
win = merged[:lee_h, :lee_w]
dry = win > 0.5
lab, count = ndimage.label(dry, structure=np.ones((3, 3)))
ids = np.arange(1, count + 1)
tallest = ndimage.maximum(win, lab, ids)
area = ndimage.sum(dry, lab, ids) * east * south / 1e6
high_ids = ids[(tallest >= 40.0) & (area >= 0.3)]
high = np.isin(lab, high_ids)
motus = dry & ~high
print(f"Reefs: {len(high_ids)} high islands, {count - len(high_ids)} motus ({motus.sum() * east * south / 1e6:.1f} km2)")
def edt(mask):
    return ndimage.distance_transform_edt(mask, sampling=(south, east)).astype(np.float32)
# How far off the high islands the reef lies where no motu marks it: 600 m to 1.2 km, changing
# over kilometres along the coast
rng = np.random.default_rng(7)
wander = ndimage.gaussian_filter(rng.standard_normal(win.shape).astype(np.float32), sigma=2500.0 / east)
wander /= max(1e-6, float(np.abs(wander).max()))
offing = 900.0 + 300.0 * wander
off_high = edt(~high)
around = (off_high <= offing) | dry
# From motu to motu and on to the high islands' reefs: a closing (dilated by 1.8 km, eroded back)
reach = 1800.0
grown = edt(~around) <= reach
closed = edt(grown) > reach
# The crest: 150 m outside the motus' ocean shores, and round the lagoon so closed
inside = closed | around | (edt(~motus) <= 150.0)
rim = np.where(inside, -edt(inside), edt(~inside)).astype(np.float32)
rim = np.clip(rim, -6000.0, 20000.0)
rim.astype("<f4").tofile(os.path.join(out, "reef_rim.r32"))
# (and as worked out from the motus alone, which `leeward_reefs.py` starts from each time)
rim.astype("<f4").tofile(os.path.join(out, "reef_rim_motus.r32"))
motus.astype(np.uint8).tofile(os.path.join(out, "motus.u8"))
lagoon = inside & ~dry
print(f"  lagoons {lagoon.sum() * east * south / 1e6:.0f} km2; widest {-rim[~dry].min():.0f} m from the crest")

new = dict(meta)
new.update({
    "width": width,
    "height": height,
    "lon0": meta["lon0"] - add_w * dlon,
    "lat0": meta["lat0"] + add_n * dlat,
    "x0": meta["x0"] - add_w * meta["metres_east"],
    "z0": meta["z0"] - add_n * meta["metres_south"],
    "main_col": meta["main_col"] + add_w,
    "main_row": meta["main_row"] + add_n,
    "min": float(merged.min()),
    "max": float(merged.max()),
    # The Leeward Islands' window (SRTM's), for what is worked out for them alone
    "leeward_col": 0,
    "leeward_row": 0,
    "leeward_width": lee_w,
    "leeward_height": lee_h,
})
json.dump(new, open(os.path.join(out, "height.json"), "w"), indent=1)
print(json.dumps(new))
east, south = meta["metres_east"], meta["metres_south"]
print(f"{width * east / 1000:.1f} km x {height * south / 1000:.1f} km, land {np.mean(merged > 0.5) * 100:.2f}%")
