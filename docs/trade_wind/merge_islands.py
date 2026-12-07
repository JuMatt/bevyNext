"""Builds the map of the Windward Islands (Tahiti, Moorea, Tetiaroa, Maiao) around the Tahiti
map the game already has.

Reads a single-band float GeoTIFF elevation model in WGS 84 on the same one-arc-second grid as
`assets/trade_wind/tahiti` (Copernicus GLO-30) and writes `<out>/height.r32`,
`<out>/height_orig.r32` and `<out>/height.json`, the union of both extents. Inside Tahiti's
window the cells are Tahiti's own, edits included (`height.r32` there differs from
`height_orig.r32` where the terrain was fitted to photographs), so nothing on Tahiti moves.

The json keeps Tahiti's metres per cell and adds `x0`, `z0`: the world position of the grid's
north-west corner, which leaves the world's origin at the centre of Tahiti's grid, where it
has always been.

Usage: python3 merge_islands.py input.tif assets/trade_wind/tahiti assets/trade_wind/islands"""
import json, os, sys
import numpy as np
from PIL import Image

src, tahiti, out = sys.argv[1], sys.argv[2], sys.argv[3]
os.makedirs(out, exist_ok=True)
Image.MAX_IMAGE_PIXELS = None
image = Image.open(src)
new = np.asarray(image).astype(np.float32)
new = np.where(np.isfinite(new), new, 0.0)
scale, tie = image.tag_v2.get(33550), image.tag_v2.get(33922)
dlon, dlat = float(scale[0]), float(scale[1])
lon0, lat0 = float(tie[3]), float(tie[4])

old = json.load(open(os.path.join(tahiti, "height.json")))
assert abs(old["dlon"] - dlon) < 1e-12 and abs(old["dlat"] - dlat) < 1e-12, "different grids"
ow, oh = old["width"], old["height"]
col = (old["lon0"] - lon0) / dlon
row = (lat0 - old["lat0"]) / dlat
assert abs(col - round(col)) < 1e-3 and abs(row - round(row)) < 1e-3, "grids not aligned"
col, row = round(col), round(row)

# The union of both extents (Tahiti's map reaches a little further south than the raster)
left, top = min(0, col), min(0, row)
right, bottom = max(new.shape[1], col + ow), max(new.shape[0], row + oh)
width, height = right - left, bottom - top
merged = np.zeros((height, width), "<f4")
merged[-top:-top + new.shape[0], -left:-left + new.shape[1]] = new
original = merged.copy()
tc, tr = col - left, row - top
edited = np.fromfile(os.path.join(tahiti, "height.r32"), "<f4").reshape(oh, ow)
path = os.path.join(tahiti, "height_orig.r32")
unedited = np.fromfile(path, "<f4").reshape(oh, ow) if os.path.exists(path) else edited
window = original[tr:tr + oh, tc:tc + ow]
rows = min(oh, new.shape[0] - row)
print(f"Tahiti's window at column {tc}, row {tr}; largest difference between the raster and "
      f"Tahiti's unedited model there: {np.abs(window[:rows] - unedited[:rows]).max():.3f} m")
merged[tr:tr + oh, tc:tc + ow] = edited
original[tr:tr + oh, tc:tc + ow] = unedited
merged.tofile(os.path.join(out, "height.r32"))
original.tofile(os.path.join(out, "height_orig.r32"))
east, south = old["metres_east"], old["metres_south"]
meta = {
    "width": width,
    "height": height,
    "lon0": old["lon0"] - tc * dlon,
    "lat0": old["lat0"] + tr * dlat,
    "dlon": dlon,
    "dlat": dlat,
    "metres_east": east,
    "metres_south": south,
    "x0": -(tc + ow / 2) * east,
    "z0": -(tr + oh / 2) * south,
    # Tahiti's window (the game's courses and starting spots are found on it)
    "main_col": tc,
    "main_row": tr,
    "main_width": ow,
    "main_height": oh,
    "min": float(merged.min()),
    "max": float(merged.max()),
}
json.dump(meta, open(os.path.join(out, "height.json"), "w"), indent=1)
print(json.dumps(meta))
print(f"{width * east / 1000:.1f} km x {height * south / 1000:.1f} km, land {np.mean(merged > 0.5) * 100:.1f}%")
