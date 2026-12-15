"""The Goose's skin, painted as texture maps for `goose.py` (which reads them from the folder given):
for each part, its colour (sRGB), its occlusion-roughness-metal (glTF: R, G, B) and its normals,
along the part's own coordinates as `goose.py` lays them:

- hull: u the section's parameter (0 at the keel, 0.5 at the roof's middle on the right side, on to 1
  at the keel on the left), v the station (0 at the bow, 1 at the stern);
- wing, tailplane: u along the span (left tip 0, right tip 1), v round the chord (the upper trailing
  edge 0, the leading edge 0.5, the lower trailing edge 1);
- fin: u up its height, v round its chord (its right side 0..0.5, its left 0.5..1);
- nacelle: u round it (from its outboard side, over the top), v along it (the cowl's lip 0, its tail 1);
- float: u round it, v along it (nose 0).

The livery: glossy signal red over cream, the hull's belly bare polished aluminium, a red pinstripe
between; red cowls, floats, fin; silver wings with red tips, a black walkway at their roots; the
name "Trade Wind" in a sign-painter's script behind the nose, the mark F-OTWD (made up) on the rear
hull. Worn as a working aeroplane is, not neglected: paint chipped back to the metal along seams
and edges, soot from the exhausts over the nacelles and wing, a waterline's stain. Panel seams and
rivet rows in the normals, their dirt in the colour.

Usage (Python 3 with numpy and Pillow): python3 goose_textures.py out_folder"""
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

OUT = sys.argv[1]
os.makedirs(OUT, exist_ok=True)
rng = np.random.default_rng(1937)

# The hull's section parameters and stations, as in `goose.py`
LENGTH, STEP = 11.55, 5.25
T_CHINE, T_FLARE, T_WIDE = 0.22, 0.27, 0.52
T_WIN0, T_WIN1, T_GLAZE0 = 0.62, 0.74, 0.60
SPAN, HALF, ROOT_C = 14.95, 7.475, 2.75
ENGINE_X = 2.36

FONTS = "/System/Library/Fonts/Supplemental"


def srgb(c):
    return np.array(c, np.float32) / 255.0


RED = srgb((196, 26, 22))
DEEP_RED = srgb((120, 12, 12))
CREAM = srgb((236, 231, 216))
ALU = srgb((196, 200, 204))
DARK_ALU = srgb((150, 154, 158))
BLACK = srgb((28, 28, 30))
SOOT = srgb((40, 36, 32))


def noise(shape, scale, seed):
    """Smooth value noise in 0..1 of the given feature size (texels), by bilinear upsampling."""
    h, w = shape
    gh, gw = max(2, int(h / scale) + 2), max(2, int(w / scale) + 2)
    g = np.random.default_rng(seed).random((gh, gw)).astype(np.float32)
    y = np.linspace(0, gh - 1.001, h)[:, None]
    x = np.linspace(0, gw - 1.001, w)[None, :]
    y0, x0 = y.astype(int), x.astype(int)
    fy, fx = y - y0, x - x0
    fy, fx = fy * fy * (3 - 2 * fy), fx * fx * (3 - 2 * fx)
    a, b = g[y0, x0], g[y0, x0 + 1]
    c, d = g[y0 + 1, x0], g[y0 + 1, x0 + 1]
    return (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy


def fractal(shape, scale, seed, octaves=4):
    v, amp, total = np.zeros(shape, np.float32), 1.0, 0.0
    for k in range(octaves):
        v += amp * noise(shape, scale / 2 ** k, seed + 31 * k)
        total += amp
        amp *= 0.5
    return v / total


class Skin:
    """One part's maps, as arrays with v up (row 0 at v = 0), flipped when written."""

    def __init__(self, name, w, h, metres_u, metres_v):
        self.name, self.w, self.h = name, w, h
        self.mu, self.mv = metres_u / w, metres_v / h   # metres a texel
        self.u = np.broadcast_to((np.arange(w, dtype=np.float32) + 0.5)[None, :] / w, (h, w))
        self.v = np.broadcast_to((np.arange(h, dtype=np.float32) + 0.5)[:, None] / h, (h, w))
        self.colour = np.ones((h, w, 3), np.float32) * CREAM
        self.rough = np.full((h, w), 0.22, np.float32)
        self.metal = np.zeros((h, w), np.float32)
        self.height = np.zeros((h, w), np.float32)
        self.dirt = np.ones((h, w), np.float32)

    def paint(self, mask, colour, rough=None, metal=None):
        m = mask.astype(np.float32)[..., None] if mask.dtype == bool else np.clip(mask, 0, 1)[..., None]
        self.colour = self.colour * (1 - m) + np.asarray(colour, np.float32) * m
        if rough is not None:
            self.rough = self.rough * (1 - m[..., 0]) + rough * m[..., 0]
        if metal is not None:
            self.metal = self.metal * (1 - m[..., 0]) + metal * m[..., 0]

    def seam_u(self, at, width_m=0.0012, depth=0.0012):
        d = np.abs(self.u - at) * self.w * self.mu / width_m
        self.height = np.minimum(self.height, -depth * np.exp(-d * d))
        self.dirt *= 1.0 - 0.28 * np.exp(-(d / 1.6) ** 2)

    def seam_v(self, at, width_m=0.0012, depth=0.0012):
        d = np.abs(self.v - at) * self.h * self.mv / width_m
        self.height = np.minimum(self.height, -depth * np.exp(-d * d))
        self.dirt *= 1.0 - 0.28 * np.exp(-(d / 1.6) ** 2)

    def rivets_along_v(self, at_u, spacing=0.035, offset=0.012, radius=0.0022, height=0.0007, v0=0.0, v1=1.0):
        """Rows of rivet heads either side of a seam at u = at_u, along v."""
        for off in (-offset, offset):
            uc = at_u + off / (self.w * self.mu)
            band = (np.abs(self.u - uc) * self.w * self.mu < radius * 1.6) & (self.v >= v0) & (self.v <= v1)
            if not band.any():
                continue
            along = self.v[band] * self.h * self.mv
            a = ((along / spacing + 0.5) % 1.0 - 0.5) * spacing
            c = (self.u[band] - uc) * self.w * self.mu
            r2 = (a * a + c * c) / (radius * radius)
            dome = np.where(r2 < 1.0, height * np.sqrt(np.clip(1 - r2, 0, 1)), 0.0)
            self.height[band] = np.maximum(self.height[band], dome)
            self.dirt[band] *= np.where(r2 < 1.6, 0.9, 1.0)

    def rivets_along_u(self, at_v, spacing=0.035, offset=0.012, radius=0.0022, height=0.0007, u0=0.0, u1=1.0):
        for off in (-offset, offset):
            vc = at_v + off / (self.h * self.mv)
            band = (np.abs(self.v - vc) * self.h * self.mv < radius * 1.6) & (self.u >= u0) & (self.u <= u1)
            if not band.any():
                continue
            along = self.u[band] * self.w * self.mu
            a = ((along / spacing + 0.5) % 1.0 - 0.5) * spacing
            c = (self.v[band] - vc) * self.h * self.mv
            r2 = (a * a + c * c) / (radius * radius)
            dome = np.where(r2 < 1.0, height * np.sqrt(np.clip(1 - r2, 0, 1)), 0.0)
            self.height[band] = np.maximum(self.height[band], dome)
            self.dirt[band] *= np.where(r2 < 1.6, 0.9, 1.0)

    def wear(self, near, amount, seed):
        """Paint chipped back to the metal: specks and flakes, most where `near` is high (edges,
        seams, where feet and hands go)."""
        f = fractal((self.h, self.w), 18, seed, 4)
        speck = fractal((self.h, self.w), 3, seed + 7, 2)
        chips = ((f * 0.6 + speck * 0.4) + near * 0.55 * amount - (1.05 - 0.25 * amount)) > 0
        chips &= self.metal < 0.5
        self.paint(chips, ALU * 0.92, rough=0.38, metal=1.0)
        self.height = np.where(chips, self.height - 0.00015, self.height)

    def text(self, words, font, size_px, region, colour, side, reading_fore, outline=None, metres_u=None):
        """`words` painted over a region (u0, u1, v0, v1) of the map: its letters up along u (or down,
        `side` -1), reading along v (towards the bow if `reading_fore`). With `metres_u` (metres a
        unit of u there) the region's length is the words' own, from v0 (or back from v1 when
        reading towards the bow)."""
        u0, u1, v0, v1 = region
        f = ImageFont.truetype(font, size_px)
        box = f.getbbox(words)
        tw, th = box[2] - box[0] + 8, box[3] - box[1] + 8
        if metres_u is not None:
            length = (u1 - u0) * metres_u * tw / th / (self.h * self.mv)
            if reading_fore:
                v0 = v1 - length
            else:
                v1 = v0 + length
        img = Image.new("L", (tw, th), 0)
        ImageDraw.Draw(img).text((4 - box[0], 4 - box[1]), words, font=f, fill=255)
        t = np.asarray(img, np.float32) / 255.0
        sel = (self.u >= u0) & (self.u <= u1) & (self.v >= v0) & (self.v <= v1)
        uu, vv = self.u[sel], self.v[sel]
        # text x (0 left .. 1 right) along v, text y (0 top .. 1 bottom) across u
        x = (v1 - vv) / (v1 - v0) if reading_fore else (vv - v0) / (v1 - v0)
        y = (u1 - uu) / (u1 - u0) if side > 0 else (uu - u0) / (u1 - u0)
        ix = np.clip((x * (tw - 1)).astype(int), 0, tw - 1)
        iy = np.clip((y * (th - 1)).astype(int), 0, th - 1)
        a = t[iy, ix]
        mask = np.zeros(self.u.shape, np.float32)
        mask[sel] = a
        if outline is not None:
            from scipy import ndimage
            grown = ndimage.grey_dilation(mask, size=(5, 5))
            self.paint(np.clip(grown - mask, 0, 1), outline)
        self.paint(mask, colour, rough=0.2, metal=0.0)

    def write(self):
        colour = np.clip(self.colour * self.dirt[..., None], 0, 1)
        c8 = (np.power(colour, 1.0) * 255).astype(np.uint8)
        Image.fromarray(np.flipud(c8)).save(os.path.join(OUT, f"{self.name}_colour.png"))
        orm = np.stack([np.clip(0.55 + 0.45 * self.dirt, 0, 1), np.clip(self.rough, 0.05, 1), np.clip(self.metal, 0, 1)], -1)
        Image.fromarray(np.flipud((orm * 255).astype(np.uint8))).save(os.path.join(OUT, f"{self.name}_orm.png"))
        hgt = self.height
        gx = (np.roll(hgt, -1, 1) - np.roll(hgt, 1, 1)) / (2 * self.mu)
        gy = (np.roll(hgt, -1, 0) - np.roll(hgt, 1, 0)) / (2 * self.mv)
        n = np.stack([-gx, -gy, np.ones_like(hgt)], -1)
        n /= np.linalg.norm(n, axis=-1, keepdims=True)
        Image.fromarray(np.flipud(((n * 0.5 + 0.5) * 255).astype(np.uint8))).save(os.path.join(OUT, f"{self.name}_normal.png"))
        print(f"{self.name}: {self.w} x {self.h}")


# ------------------------------------------------------------------------------------------------
# The hull. u: (t on the right, 1 - t on the left) / 2... i.e. the right side's keel 0, its roof's middle
# 0.5, the left side's keel 1; v: the station. The girth's metres a unit of t, about: the sides
# 2.1 m, the upper hull 3.25 m.
hull = Skin("hull", 2048, 4096, 6.4, LENGTH)
tt = np.where(hull.u < 0.5, hull.u * 2.0, (1.0 - hull.u) * 2.0)          # the section's parameter
ss = hull.v * LENGTH                                                    # the station
right = hull.u < 0.5
# Belly: polished aluminium below the chines' lips
belly = tt < T_CHINE + 0.012
hull.paint(belly, ALU, rough=0.26, metal=1.0)
# Red over the windows' line, a pinstripe of deep red under it; the nose a red cap, its edge swept
nose_edge = 1.05 + 0.25 * np.clip((tt - 0.3) / 0.6, 0, 1)
red = (tt > 0.585) | ((ss < nose_edge) & (tt > T_CHINE + 0.012))
hull.paint(red, RED, rough=0.18, metal=0.0)
stripe = (np.abs(tt - 0.572) < 0.009) & ~red & ~belly
hull.paint(stripe, DEEP_RED, rough=0.2)
cap_line = (np.abs(ss - nose_edge) < 0.025) & (tt > T_CHINE + 0.012) & (tt < 0.585)
hull.paint(cap_line, DEEP_RED, rough=0.2)
# The anti-glare panel ahead of the windshield
glare = (ss > 0.95) & (ss < 1.31) & (tt > 0.70)
hull.paint(glare, BLACK, rough=0.7)
# The waterline's stain on the cream, and old salt
water = np.exp(-((tt - 0.262) / 0.012) ** 2) * 0.22 + np.exp(-((tt - 0.245) / 0.05) ** 2) * 0.08
hull.dirt *= 1.0 - water * (0.6 + 0.4 * fractal(hull.u.shape, 60, 3))
# Seams: frames every 52 cm, the strakes along the hull
for k in range(1, 22):
    st = 0.40 + k * 0.52
    if abs(st - STEP) < 0.15:
        continue
    hull.seam_v(st / LENGTH)
    hull.rivets_along_u(st / LENGTH)
for t in (0.30, 0.40, 0.46, 0.585, 0.77, 0.90):
    for at in (t / 2, 1 - t / 2):
        hull.seam_u(at)
        hull.rivets_along_v(at)
# the door (left, aft of the wing) and the bow's mooring hatch on top, with their dark gaps
for (s0, s1, t0, t1, both) in ((6.62, 7.44, 0.40, 0.74, False), (0.35, 0.85, 0.88, 1.0, True)):
    for side in ((0, 1) if both else (1,)):
        u_a, u_b = (t0 / 2, t1 / 2) if side == 0 else (1 - t1 / 2, 1 - t0 / 2)
        inside = (hull.u > u_a) & (hull.u < u_b) & (hull.v > s0 / LENGTH) & (hull.v < s1 / LENGTH)
        core = (hull.u > u_a + 0.002) & (hull.u < u_b - 0.002) & (hull.v > s0 / LENGTH + 0.001) & (hull.v < s1 / LENGTH - 0.001)
        edge = inside & ~core
        hull.height[edge] = -0.002
        hull.dirt[edge] *= 0.5
# Round the main wheels' wells (station 4.55, parameter 0.454; the wells are geometry): grime
# thrown off the tyres, darkest just outside the lips, a little more below and behind them
for at in (0.454 / 2, 1 - 0.454 / 2):
    ds = ss - 4.55
    dt = (hull.u - at) * 4.24
    r = np.sqrt(ds * ds + dt * dt)
    below = (hull.u < at) if at < 0.5 else (hull.u > at)
    ring = np.exp(-((r - 0.42) / 0.035) ** 2) * 0.35 + np.exp(-((r - 0.45) / 0.16) ** 2) * below * (0.6 + 0.4 * (ds > 0)) * 0.22
    hull.paint(np.clip(ring * (0.7 + 0.3 * fractal(hull.u.shape, 30, 77, 3)), 0, 1), srgb((70, 66, 60)), rough=0.7)
# Wear: along the seams, the chines, the nose (spray), round the door
near = np.clip(1.0 - hull.dirt, 0, 1) * 3.0 + np.exp(-((tt - T_CHINE) / 0.02) ** 2) + 0.8 * np.clip(1.0 - ss / 1.2, 0, 1)
hull.wear(near, 0.55, 11)
# The name behind the nose, the mark on the rear hull
script = os.path.join(FONTS, "Brush Script.ttf")
futura = os.path.join(FONTS, "Futura.ttc")
# (the sides' girth: some 4.2 m a unit of u)
for side, region in ((1, (0.30 / 2, 0.48 / 2, 1.45 / LENGTH, 3.25 / LENGTH)), (-1, (1 - 0.48 / 2, 1 - 0.30 / 2, 1.45 / LENGTH, 3.25 / LENGTH))):
    hull.text("Trade Wind", script, 220, region, RED, side, reading_fore=(side > 0), outline=DEEP_RED, metres_u=4.2)
for side, region in ((1, (0.37 / 2, 0.50 / 2, 7.65 / LENGTH, 9.35 / LENGTH)), (-1, (1 - 0.50 / 2, 1 - 0.37 / 2, 7.65 / LENGTH, 9.35 / LENGTH))):
    hull.text("F-OTWD", futura, 200, region, DEEP_RED, side, reading_fore=(side > 0), metres_u=4.2)
hull.write()

# ------------------------------------------------------------------------------------------------
# The wing: silver, red tips, a black walkway beside the hull; soot behind the exhausts
wing = Skin("wing", 4096, 1024, SPAN, 2 * ROOT_C)
x = (wing.u - 0.5) * SPAN
upper = wing.v < 0.5
xc = np.where(upper, 1 - 2 * wing.v, 2 * wing.v - 1)                       # chord fraction
wing.paint(np.ones_like(upper), ALU, rough=0.34, metal=0.55)
tips = np.abs(x) > HALF - 0.65
wing.paint(tips, RED, rough=0.18, metal=0.0)
walk = upper & (np.abs(x) > 0.95) & (np.abs(x) < 1.30) & (xc > 0.18) & (xc < 0.62)
wing.paint(walk, srgb((58, 58, 60)), rough=0.85, metal=0.0)
for sgn in (-1, 1):
    # soot: from the exhaust's stack on the nacelle's outboard side, streaming back over the top
    centre = sgn * (ENGINE_X + 0.5)
    streak = np.exp(-((x - centre) / (0.18 + 0.25 * xc)) ** 2) * np.clip((xc - 0.35) / 0.2, 0, 1) * (1 - xc * 0.3)
    streak *= 0.55 + 0.45 * fractal(wing.u.shape, 25, 5 + sgn, 3)
    wing.paint(np.clip(streak * 0.75, 0, 1) * upper, SOOT, rough=0.6, metal=0.2)
for k in range(-14, 15):
    at = (k * 0.5 + HALF) / SPAN
    wing.seam_u(at)
    wing.rivets_along_v(at)
for f in (0.12, 0.45, 0.70):
    for at in (0.5 * (1 - f), 0.5 + 0.5 * f):
        wing.seam_v(at)
        wing.rivets_along_u(at)
wing.wear(np.clip(1.0 - wing.dirt, 0, 1) * 2.0 + np.exp(-((xc - 0.0) / 0.04) ** 2) * 1.5, 0.35, 21)


def stencil(skin, words, font, x0, chord, height_m, colour, metres_u, metres_v):
    """A stencil on the wing's top: `words` from span x0 (m) outboard, at chord fraction `chord`,
    `height_m` tall, read standing at the trailing edge (its top towards the leading edge)."""
    f = ImageFont.truetype(font, 160)
    box = f.getbbox(words)
    tw, th = box[2] - box[0] + 8, box[3] - box[1] + 8
    img = Image.new("L", (tw, th), 0)
    ImageDraw.Draw(img).text((4 - box[0], 4 - box[1]), words, font=f, fill=255)
    t = np.asarray(img, np.float32) / 255.0
    width_m = height_m * tw / th
    # (the left wing's are written from the tip in: x0 is where the words begin, reading rightwards)
    u0 = (x0 + HALF) / metres_u
    u1 = u0 + width_m / metres_u
    v_mid = 0.5 * (1 - chord)
    v_top = v_mid + 0.5 * height_m / metres_v
    v_bot = v_mid - 0.5 * height_m / metres_v
    sel = (skin.u >= u0) & (skin.u <= u1) & (skin.v >= v_bot) & (skin.v <= v_top)
    xx = (skin.u[sel] - u0) / (u1 - u0)
    yy = (v_top - skin.v[sel]) / (v_top - v_bot)
    a = t[np.clip((yy * (th - 1)).astype(int), 0, th - 1), np.clip((xx * (tw - 1)).astype(int), 0, tw - 1)]
    mask = np.zeros(skin.u.shape, np.float32)
    mask[sel] = a
    skin.paint(mask * 0.9, colour, rough=0.4, metal=0.0)


# Stencils: NO STEP outboard of the walkways near the trailing edge; the fuel caps' grade beside them
for x0 in (-1.95, 1.40):
    stencil(wing, "NO STEP", futura, x0, 0.80, 0.055, srgb((24, 24, 26)), SPAN, 2 * ROOT_C)
for x in (-3.35, -1.45, 1.45, 3.35):
    stencil(wing, "FUEL  100 OCT.", futura, x + 0.11, 0.32, 0.03, DEEP_RED, SPAN, 2 * ROOT_C)
wing.write()

# ------------------------------------------------------------------------------------------------
# The nacelles: red cowls (to 0.32 of their length), cream behind with a red line, soot on their
# outboard sides behind the stack
nac = Skin("nacelle", 1024, 1024, 4.0, 2.4)
around, along = nac.u, nac.v
nac.paint(along < 0.32, RED, rough=0.17)
nac.paint(np.abs(along - 0.345) < 0.012, RED, rough=0.17)
soot = np.exp(-((around - 0.04) / 0.06) ** 2) * np.clip((along - 0.42) / 0.1, 0, 1) * (1.0 - along * 0.5)
soot += np.exp(-((around - 0.96) / 0.06) ** 2) * np.clip((along - 0.42) / 0.1, 0, 1) * (1.0 - along * 0.5)
nac.paint(np.clip(soot * 0.8, 0, 1), SOOT, rough=0.6)
for k in range(8):
    nac.seam_u(k / 8)
    nac.rivets_along_v(k / 8)
for a in (0.32, 0.6):
    nac.seam_v(a)
    nac.rivets_along_u(a)
nac.wear(np.clip(1.0 - nac.dirt, 0, 1) * 2.0 + np.exp(-(along / 0.04) ** 2) * 0.9, 0.4, 31)
nac.write()

# The floats: red, a cream line at their waterline, chipped below it
flo = Skin("float", 512, 1024, 1.4, 2.05)
flo.paint(np.ones_like(flo.u, dtype=bool), RED, rough=0.18)
flo.paint(np.abs(np.abs(flo.u - 0.5) - 0.27) < 0.012, CREAM, rough=0.2)
flo.paint((np.abs(flo.u - 0.5) > 0.29) & (np.abs(flo.u - 0.5) < 0.71), DEEP_RED, rough=0.3)
for k in range(1, 6):
    flo.seam_v(k / 6)
    flo.rivets_along_u(k / 6)
flo.wear(np.clip(1.0 - flo.dirt, 0, 1) * 2.0 + np.exp(-(flo.v / 0.08) ** 2) * 2.5, 0.6, 41)
flo.write()

# The fin: red, a cream band high on it; the tailplane silver, red tips
fin = Skin("fin", 1024, 1024, 2.6, 5.0)
fin.paint(np.ones_like(fin.u, dtype=bool), RED, rough=0.18)
fin.paint((fin.u > 0.72) & (fin.u < 0.80), CREAM, rough=0.2)
for k in range(1, 8):
    fin.seam_u(k / 8)
    fin.rivets_along_v(k / 8)
fin.wear(np.clip(1.0 - fin.dirt, 0, 1) * 2.0, 0.4, 51)
fin.write()
tail = Skin("tail", 2048, 512, 5.6, 2.8)
tx = (tail.u - 0.5) * 5.6
tail.paint(np.ones_like(tail.u, dtype=bool), ALU, rough=0.34, metal=0.55)
tail.paint(np.abs(tx) > 2.3, RED, rough=0.18, metal=0.0)
for k in range(-5, 6):
    tail.seam_u(0.5 + k * 0.5 / 5.6)
    tail.rivets_along_v(0.5 + k * 0.5 / 5.6)
tail.wear(np.clip(1.0 - tail.dirt, 0, 1) * 2.0, 0.35, 61)
tail.write()
print("done")
