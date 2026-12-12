"""Prepares the island's walls for the terrain shader (`trade_wind_terrain_fragment.wesl`, the
mountains' arrays): photoscanned cliffs brought to the colour of weathered basalt. Three layers,
2048 x 2048, tiling, written beside the others of `mountain_textures.py`:

- `ribs`: Poly Haven's marble_cliff_04 (12.7 m a side): the upright ribs and chutes of a sheer face;
- `broken`: Poly Haven's marble_cliff_02 (6.8 m): the same rock closer to, fractured;
- `mossy`: Poly Haven's aerial_rocks_02 (50 m): a whole buttress, its moss kept.
All CC0.

Colour (sRGB) with height in alpha; OpenGL normal in x and y, how green it is in z, occlusion in alpha.

Usage, from the repository's root: python3 docs/trade_wind/cliff_tile.py <folder of the scans' 2k maps:
<name>_{Diffuse,nor_gl,Displacement,AO}.jpg> (numpy, scipy, Pillow)"""
import sys
import numpy as np
from PIL import Image
from scipy import ndimage

SRC, OUT = sys.argv[1], "assets/trade_wind/pbr/textures"
to_linear = lambda c: np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
to_srgb = lambda c: np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055)
load = lambda n, m="RGB": np.asarray(Image.open(f"{SRC}/{n}.jpg").convert(m).resize((2048, 2048), Image.LANCZOS)).astype(np.float32) / 255
W = np.array([0.2126, 0.7152, 0.0722], np.float32)
# Weathered basalt: nearly black where it is freshly broken or wet, grey-brown where it is dry
DARK, PALE = np.array([0.016, 0.0155, 0.015]), np.array([0.118, 0.110, 0.097])


def wall(scan, name, dark=0.0):
    colour = to_linear(load(f"{scan}_Diffuse")); light = colour @ W
    height, occlusion = load(f"{scan}_Displacement", "L"), load(f"{scan}_AO", "L")
    normal = load(f"{scan}_nor_gl")
    height = (height - np.percentile(height, 0.5)) / (np.percentile(height, 99.5) - np.percentile(height, 0.5))
    # (what is coarser than a fifth of the tile would draw the tiles' grid on the walls)
    local = ndimage.gaussian_filter(light, 2048 / 10, mode="wrap")
    detail = light / np.maximum(local, 1e-4)
    # How green: moss, where the scan has it
    r, g, b = colour[..., 0], colour[..., 1], colour[..., 2]
    green = np.clip((g - 0.86 * r) / np.maximum(g, 1e-3) * 6, 0, 1) * np.clip((g - 1.45 * b) / np.maximum(g, 1e-3) * 3.5, 0, 1)
    green = ndimage.gaussian_filter(green, 1.5, mode="wrap")
    t = np.clip((np.log2(np.clip(detail, 0.05, 8)) + 2.1) / 3.4 - dark, 0, 1) ** 1.5
    rock = DARK + (PALE - DARK) * t[..., None]
    hue = colour / np.maximum(light, 1e-3)[..., None]
    rock = rock * (1 + (np.clip(hue, 0.5, 1.6) - 1) * 0.22)
    moss = np.array([0.058, 0.074, 0.020]) * np.clip(detail, 0.3, 1.9)[..., None]
    out = rock + (moss - rock) * (green * 0.85)[..., None]
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    Image.fromarray(np.dstack([to8(to_srgb(np.clip(out, 0, 1))), to8(height)])).save(f"{OUT}/mountain_{name}_diffh_2k.png")
    Image.fromarray(np.dstack([to8(normal[..., 0]), to8(normal[..., 1]), to8(green), to8(occlusion)])).save(f"{OUT}/mountain_{name}_nor_2k.png")
    print(name, "mean", out.mean((0, 1)).round(4), "green %.2f" % green.mean())
    return out


sheet = [wall("marble_cliff_04", "ribs"), wall("marble_cliff_02", "broken"), wall("aerial_rocks_02", "mossy")]
if len(sys.argv) > 2:
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    Image.fromarray(np.hstack([to8(to_srgb(np.clip(a * 3, 0, 1))) for a in sheet])).resize((1800, 600), Image.LANCZOS).save(sys.argv[2])
