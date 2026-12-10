"""Prepares the mountains' photographed textures for the terrain shader
(`assets/shaders/trade_wind_terrain_fragment.wesl`, `mountain_layers`): three layers, each
2048 x 2048 and tiling, written as `<out>/mountain_<layer>_diffh_2k.png` (sRGB colour, height
in alpha) and `<out>/mountain_<layer>_nor_2k.png` (OpenGL normal, ambient occlusion in alpha).

The layers, all CC0:
- `moss`: ambientCG's Moss002 (https://ambientcg.com/a/Moss002, 2K-JPG): cushions of moss
  whose clumps, read a few metres or tens of metres a tile, are the shrubs and their thickets
  on the crests.
- `rock`: ambientCG's Rock012 (https://ambientcg.com/a/Rock012, 2K-JPG): dark grey rock under
  a film of moss, the basalt of the walls.
- `lichen`: Poly Haven's mossy_rock (https://polyhaven.com/a/mossy_rock, 2k PNG): grey rock
  crusted with yellow-green lichen and moss, the summits' rock.

Each colour map loses what it has coarser than an eighth of its tile (its light and shade
over the whole photograph: tiled, the sand's 15 % from corner to corner drew a grid over the
lagoon), keeping its mean colour.

Usage: python3 mountain_textures.py <Moss002 folder> <Rock012 folder> <mossy_rock folder> <out>"""
import os, sys
import numpy as np
from PIL import Image
from scipy import ndimage

moss, rock, lichen, out = sys.argv[1:5]
os.makedirs(out, exist_ok=True)


def load(path, srgb):
    a = np.asarray(Image.open(path).convert("RGB")).astype(np.float32) / 255.0
    return a ** 2.2 if srgb else a


def grey(path):
    return np.asarray(Image.open(path).convert("L")).astype(np.float32) / 255.0


def flatten(colour, size):
    """The colour over its own mean around it (a Gaussian an eighth of the tile across,
    wrapped: the maps tile), times its mean: no light and shade coarser than that."""
    sigma = size / 8.0 / 2.0
    lum = colour @ np.array([0.2126, 0.7152, 0.0722], np.float32)
    local = ndimage.gaussian_filter(lum, sigma, mode="wrap")
    return np.clip(colour * (lum.mean() / np.maximum(local, 1e-4))[..., None], 0.0, 1.0)


def write(name, colour, height, normal, occlusion):
    size = colour.shape[0]
    colour = flatten(colour, size)
    rgba = np.dstack([colour ** (1 / 2.2), height])
    Image.fromarray((rgba * 255 + 0.5).astype(np.uint8), "RGBA").save(os.path.join(out, f"mountain_{name}_diffh_2k.png"))
    nrm = np.dstack([normal, occlusion])
    Image.fromarray((nrm * 255 + 0.5).astype(np.uint8), "RGBA").save(os.path.join(out, f"mountain_{name}_nor_2k.png"))
    print(name, size, "mean colour (linear)", colour.reshape(-1, 3).mean(0).round(4))


write("moss", load(f"{moss}/Moss002_2K-JPG_Color.jpg", True), grey(f"{moss}/Moss002_2K-JPG_Displacement.jpg"),
      load(f"{moss}/Moss002_2K-JPG_NormalGL.jpg", False), grey(f"{moss}/Moss002_2K-JPG_AmbientOcclusion.jpg"))
write("rock", load(f"{rock}/Rock012_2K-JPG_Color.jpg", True), grey(f"{rock}/Rock012_2K-JPG_Displacement.jpg"),
      load(f"{rock}/Rock012_2K-JPG_NormalGL.jpg", False), grey(f"{rock}/Rock012_2K-JPG_AmbientOcclusion.jpg"))
# (Poly Haven's AO/roughness/metal map: occlusion in red; no height map at 2k PNG, so the
# colour's brightness stands in: the lichen crusts stand proud of the rock)
lichen_colour = load(f"{lichen}/mossy_rock_diff_2k.png", True)
lichen_height = ndimage.gaussian_filter(lichen_colour.mean(2) ** 0.5, 2.0)
lichen_height = (lichen_height - lichen_height.min()) / max(lichen_height.max() - lichen_height.min(), 1e-4)
write("lichen", lichen_colour, lichen_height, load(f"{lichen}/mossy_rock_nor_gl_2k.png", False),
      np.asarray(Image.open(f"{lichen}/mossy_rock_arm_2k.png").convert("RGB"))[..., 0].astype(np.float32) / 255.0)
