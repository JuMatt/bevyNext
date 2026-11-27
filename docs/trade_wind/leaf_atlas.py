"""Paints a PBR leaf atlas (albedo, OpenGL normal, ARM) for Megaplants-style trees, whose
leaves are modelled geometry UV-mapped onto an atlas that the USD files do not ship.

The leaf islands of these trees overlap and, once decimated, break into fragments, so the
atlas does not follow them: it is one leaf surface over the whole texture. A net of veins
(cell edges at two scales, finer ones paler and shallower) gives the albedo pale lines and
the normal map grooves; slow noise across the atlas tints neighbouring leaves differently;
roughness is waxy, rougher along the veins. Coarse levels of detail, whatever their UVs,
sample the same foliage colour on average.

The texture holds BANDS copies of that surface side by side, each squeezed to 1/BANDS of the
width and darker than the last (albedo and the ARM occlusion channel): the bake moves each
leaf triangle's u into the band for its depth in the crown (`Soup::shade_as_crown` in
`examples/3d/meshlet_forest.rs`), which bakes crown occlusion into the texture.

Usage: python3 leaf_atlas.py out_prefix r,g,b
writes out_prefix_albedo.png, out_prefix_normal.png and out_prefix_arm.png (4096 x 512).
`r,g,b` is the leaf's mean sRGB colour, 0 to 1."""
import sys
import numpy as np
from PIL import Image

SIDE = 512
BANDS = 8


def cell_edges(rng, cell):
    """Distance in pixels to the nearest edge between jittered cells `cell` pixels across,
    tiling over SIDE."""
    n = SIDE // cell
    points = (np.arange(n)[:, None, None] * 0 + rng.uniform(0.1, 0.9, (n, n, 2))) * cell
    ys, xs = np.mgrid[0:SIDE, 0:SIDE].astype(np.float32)
    cy, cx = (ys // cell).astype(int), (xs // cell).astype(int)
    first = np.full((SIDE, SIDE), 1e9, np.float32)
    second = np.full((SIDE, SIDE), 1e9, np.float32)
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            ny, nx = (cy + dy) % n, (cx + dx) % n
            py = (cy + dy) * cell + points[ny, nx, 0]
            px = (cx + dx) * cell + points[ny, nx, 1]
            d = np.hypot(ys - py, xs - px)
            second = np.where(d < first, first, np.minimum(second, d))
            first = np.minimum(first, d)
    return (second - first) * 0.5


def smooth_noise(rng, scale):
    """Tiling low-frequency noise in about -1..1."""
    n = SIDE // scale
    coarse = rng.uniform(-1, 1, (n, n)).astype(np.float32)
    tiled = np.tile(coarse, (3, 3))
    image = Image.fromarray(tiled).resize((SIDE * 3, SIDE * 3), Image.BICUBIC)
    return np.asarray(image)[SIDE:2 * SIDE, SIDE:2 * SIDE]


def main():
    prefix, colour = sys.argv[1], sys.argv[2]
    base = np.array([float(c) for c in colour.split(",")], np.float32)
    rng = np.random.default_rng(7)

    major = np.exp(-(cell_edges(rng, 16) / 0.8) ** 2)
    minor = np.exp(-(cell_edges(rng, 4) / 0.5) ** 2)
    tint = smooth_noise(rng, 64) * 0.6 + smooth_noise(rng, 16) * 0.4
    grain = smooth_noise(rng, 2)

    # Leaves vary in lightness and a little in hue from one to the next
    shade = 1.0 + 0.14 * tint + 0.04 * grain
    albedo = base * shade[..., None]
    albedo[..., 0] *= 1.0 + 0.10 * smooth_noise(rng, 32)
    pale = np.array([0.60, 0.68, 0.30], np.float32)
    veins = np.clip(0.22 * major + 0.07 * minor, 0, 1)[..., None]
    albedo = albedo * (1 - veins) + pale * veins

    height = -0.45 * major - 0.12 * minor + 0.1 * grain
    k = 1.6
    dx = (np.roll(height, -1, 1) - np.roll(height, 1, 1)) * 0.5
    dy = (np.roll(height, -1, 0) - np.roll(height, 1, 0)) * 0.5
    normal = np.stack([-dx * k, dy * k, np.ones_like(dx)], -1)
    normal /= np.linalg.norm(normal, axis=-1, keepdims=True)

    rough = 0.62 + 0.12 * major + 0.04 * minor + 0.04 * tint
    arm = np.stack([np.ones_like(rough), rough, np.zeros_like(rough)], -1)

    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    # Band k: the same 512 x 512 surface, darker with k
    def banded(image, scale):
        side = image.shape[0]
        squeezed = np.asarray(Image.fromarray(to8(image)).resize((side, side), Image.LANCZOS)).astype(np.float32) / 255
        return np.concatenate([scale(squeezed, k) for k in range(BANDS)], axis=1)
    light = lambda k: 1.0 - 0.6 * k / (BANDS - 1)
    albedo_b = banded(albedo, lambda img, k: img * light(k))
    normal_b = banded(normal * 0.5 + 0.5, lambda img, k: img)
    def arm_band(img, k):
        out = img.copy()
        out[..., 0] = 0.25 + 0.75 * light(k)
        return out
    arm_b = banded(arm, arm_band)
    Image.fromarray(to8(albedo_b)).save(f"{prefix}_albedo.png")
    Image.fromarray(to8(normal_b)).save(f"{prefix}_normal.png")
    Image.fromarray(to8(arm_b)).save(f"{prefix}_arm.png")
    print(f"{prefix}: mean albedo {albedo.reshape(-1, 3).mean(0).round(3)}")


main()
