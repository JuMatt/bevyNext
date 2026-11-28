"""Banded leaf atlas from a photographed leaf texture (e.g. a Poly Haven tree's leaves maps):
the same 8-band layout as `leaf_atlas.py` (each band a full copy of the leaf texture,
darker than the last, for `Soup::shade_as_crown`), but from the photographed
leaves. The black background between leaves is filled with the leaves' own colours
(dilated outward) first, so mipmaps and coarse levels of detail average to leaf green
instead of black.

Usage: python3 photo_leaf_atlas.py albedo.png normal.png arm.png out_prefix"""
import sys
import numpy as np
from PIL import Image

BANDS = 8
SIDE = 512
albedo_p, normal_p, arm_p, out = sys.argv[1:5]
albedo = np.asarray(Image.open(albedo_p).convert("RGB").resize((SIDE, SIDE), Image.LANCZOS)).astype(np.float32) / 255
normal = np.asarray(Image.open(normal_p).convert("RGB").resize((SIDE, SIDE), Image.LANCZOS)).astype(np.float32) / 255
arm = np.asarray(Image.open(arm_p).convert("RGB").resize((SIDE, SIDE), Image.LANCZOS)).astype(np.float32) / 255

# Leaf mask (dark antialiased edges and stems left out), then the background filled with the
# leaves' mean colour, blurred in from their edges, so every mip averages to leaf
mask = (albedo.max(axis=2) > 0.12) & (albedo[..., 1] > albedo[..., 2])
from PIL import ImageFilter
def fill(img, flat):
    mean = img[mask].mean(0) if flat is None else flat
    base = np.where(mask[..., None], img, mean)
    soft = np.asarray(Image.fromarray((base * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(6))).astype(np.float32) / 255
    return np.where(mask[..., None], img, soft)
albedo = fill(albedo, None)
normal = fill(normal, np.array([0.5, 0.5, 1.0], np.float32))
arm = fill(arm, None)

def banded(image, scale):
    squeezed = np.asarray(Image.fromarray((image * 255).clip(0, 255).astype(np.uint8)).resize((SIDE, SIDE), Image.LANCZOS)).astype(np.float32) / 255
    return np.concatenate([scale(squeezed, k) for k in range(BANDS)], axis=1)

light = lambda k: 1.0 - 0.6 * k / (BANDS - 1)
albedo_b = banded(albedo, lambda img, k: img * light(k))
normal_b = banded(normal, lambda img, k: img)
def arm_band(img, k):
    img = img.copy(); img[..., 0] *= light(k); return img
arm_b = banded(arm, arm_band)
for img, suffix in [(albedo_b, "albedo"), (normal_b, "normal"), (arm_b, "arm")]:
    Image.fromarray((img * 255).clip(0, 255).astype(np.uint8)).save(f"{out}_{suffix}.png")
print(out, albedo_b.shape)
