"""Converts a single-band float GeoTIFF elevation model in WGS 84 (such as Copernicus GLO-30)
to the raw heightfield the `tahiti` layout of `examples/3d/meshlet_forest.rs` reads.

Writes `<out>/height.r32`, little-endian f32 metres, rows from north to south, and
`<out>/height.json` with the grid size, the geographic origin and step, and the metres per
pixel east and south at the grid's mean latitude (the game world is a local flat plane: x east,
z south, y up, origin at the grid's centre).

Usage: python3 dem_to_raw.py input.tif out_dir"""
import json, math, os, sys
import numpy as np
from PIL import Image

src, out = sys.argv[1], sys.argv[2]
os.makedirs(out, exist_ok=True)
Image.MAX_IMAGE_PIXELS = None
image = Image.open(src)
height = np.asarray(image).astype(np.float32)
tags = image.tag_v2
scale = tags.get(33550)  # ModelPixelScale: degrees per pixel
tie = tags.get(33922)  # ModelTiepoint: (i, j, k, lon, lat, z)
if scale is None or tie is None:
    sys.exit("not a GeoTIFF with pixel scale and tie point")
dlon, dlat = float(scale[0]), float(scale[1])
lon0, lat0 = float(tie[3]), float(tie[4])
rows, cols = height.shape
mean_lat = lat0 - dlat * rows / 2
metres_per_degree = 111_320.0
east = dlon * metres_per_degree * math.cos(math.radians(mean_lat))
south = dlat * 110_574.0
# Sea level: the model's ocean is a few metres around 0; everything at or below 0 is sea
height = np.where(np.isfinite(height), height, 0.0).astype("<f4")
height.tofile(os.path.join(out, "height.r32"))
meta = {
    "width": cols,
    "height": rows,
    "lon0": lon0,
    "lat0": lat0,
    "dlon": dlon,
    "dlat": dlat,
    "metres_east": east,
    "metres_south": south,
    "min": float(height.min()),
    "max": float(height.max()),
}
json.dump(meta, open(os.path.join(out, "height.json"), "w"), indent=1)
print(json.dumps(meta))
print(f"{cols * east / 1000:.1f} km x {rows * south / 1000:.1f} km, "
      f"land {np.mean(height > 0.5) * 100:.0f}%")
