"""Adds open sea along the north edge of the map (`assets/trade_wind/islands`): `metres` of
it, as whole rows of the one-arc-second grid, to every `*.r32` heightfield in the folder (the
model, the original it is compared with, and their copies from before the summits' edits),
and moves `height.json`'s grid north by as much. The world's coordinates do not change: `z0`
and `lat0` move with the new first row, so every island stays where it was.

Usage: python3 pad_map.py assets/trade_wind/islands 2000"""
import glob, json, math, os, sys
import numpy as np

folder, metres = sys.argv[1], float(sys.argv[2])
meta_path = os.path.join(folder, "height.json")
meta = json.load(open(meta_path))
w, h = meta["width"], meta["height"]
rows = math.ceil(metres / meta["metres_south"])
for path in sorted(glob.glob(os.path.join(folder, "*.r32"))):
    data = np.fromfile(path, "<f4")
    assert data.size == w * h, f"{path}: not {w} x {h}"
    sea = np.zeros((rows, w), "<f4")
    np.concatenate([sea, data.reshape(h, w)]).astype("<f4").tofile(path)
    print(path, "padded")
meta["height"] = h + rows
meta["lat0"] = meta["lat0"] + rows * meta["dlat"]
meta["z0"] = meta["z0"] - rows * meta["metres_south"]
if "main_row" in meta:
    meta["main_row"] = meta["main_row"] + rows
json.dump(meta, open(meta_path, "w"), indent=1)
print(f"{rows} rows ({rows * meta['metres_south']:.0f} m) of sea added to the north: {w} x {h + rows}")
