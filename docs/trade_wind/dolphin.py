"""Builds the spinner dolphin (Stenella longirostris, the one of Moorea's bays): one smooth skin over
ten joints, for `dolphins.rs` to bend along the way it swims.

The beak is at -Z, up is +Y, two metres from beak to flukes. The eight joints `spine_0` (the head)
to `spine_7` (the flukes) lie along its back bone at `SPINE` metres behind the beak's tip, the two
of the flippers (`flipper_l`, `flipper_r`) at their shoulders; all of them are children of the model's
root and unturned at rest, so that each may be put straight where it belongs.

Writes assets/trade_wind/journey/spinner.glb.
Usage, from the repository's root: python3 docs/trade_wind/dolphin.py [preview.png]   (numpy, scipy, Pillow)"""
import io, json, struct, sys
import numpy as np
from PIL import Image
from scipy import ndimage
from scipy.interpolate import PchipInterpolator

OUT = "assets/trade_wind/journey/spinner.glb"
SPINE = [0.30, 0.62, 0.90, 1.14, 1.35, 1.53, 1.69, 1.83]
SHOULDER = np.array([0.098, -0.072, 0.47])  # (the right one: across, up, behind the tip)

# The body: metres behind the beak's tip, half its width there, its back over the axis, its belly
# under it, the axis' height
BODY = np.array([
    (0.000, 0.0045, 0.0040, 0.0045, -0.026), (0.012, 0.0105, 0.0085, 0.0095, -0.026), (0.050, 0.0150, 0.0115, 0.0130, -0.0255),
    (0.100, 0.0185, 0.0140, 0.0165, -0.024), (0.140, 0.0235, 0.0175, 0.0215, -0.021), (0.160, 0.0310, 0.0265, 0.0270, -0.017),
    (0.185, 0.0450, 0.0440, 0.0380, -0.011), (0.220, 0.0610, 0.0640, 0.0520, -0.005), (0.270, 0.0780, 0.0840, 0.0690, -0.001),
    (0.340, 0.0950, 0.1030, 0.0900, 0.0), (0.440, 0.1120, 0.1230, 0.1120, 0.0), (0.560, 0.1250, 0.1400, 0.1320, 0.0),
    (0.700, 0.1310, 0.1500, 0.1450, 0.0), (0.850, 0.1290, 0.1500, 0.1480, 0.0), (1.000, 0.1180, 0.1420, 0.1400, 0.0),
    (1.150, 0.0980, 0.1280, 0.1240, 0.0), (1.300, 0.0730, 0.1100, 0.1040, 0.0), (1.450, 0.0500, 0.0900, 0.0830, 0.0),
    (1.580, 0.0330, 0.0710, 0.0640, 0.0), (1.700, 0.0220, 0.0520, 0.0460, 0.0), (1.790, 0.0160, 0.0360, 0.0320, 0.0),
    (1.850, 0.0130, 0.0220, 0.0200, 0.0), (1.890, 0.0090, 0.0120, 0.0110, 0.0), (1.905, 0.0030, 0.0040, 0.0040, 0.0)])
shape = PchipInterpolator(BODY[:, 0], BODY[:, 1:])
LENGTH = BODY[-1, 0]


class Skin:
    def __init__(self):
        self.p, self.uv, self.joint, self.tri = [], [], [], []

    def grid(self, p, uv, joints, closed, flip=False):
        """A sheet of points (rows, columns, 3); `closed`: its last column is its first again."""
        rows, cols = p.shape[:2]
        base = sum(len(a) for a in self.p)
        self.p.append(p.reshape(-1, 3)); self.uv.append(uv.reshape(-1, 2)); self.joint.append(joints.reshape(-1, 10))
        i, j = np.meshgrid(np.arange(rows - 1), np.arange(cols - 1), indexing="ij")
        a, b, c, d = (base + (i + y) * cols + j + x for y, x in ((0, 0), (0, 1), (1, 0), (1, 1)))
        t = np.stack([np.stack([a, c, b], -1), np.stack([b, c, d], -1)], 2).reshape(-1, 3)
        self.tri.append(t[:, ::-1] if flip else t)


def spine_weights(s):
    """How much each of the eight joints of the spine holds what lies `s` metres behind the beak."""
    s = np.asarray(s, float); w = np.zeros(s.shape + (10,))
    k = np.clip(np.searchsorted(SPINE, s) - 1, 0, 6)
    f = np.clip((s - np.take(SPINE, k)) / (np.take(SPINE, k + 1) - np.take(SPINE, k)), 0, 1)
    f = f * f * (3 - 2 * f)
    np.put_along_axis(w, k[..., None], (1 - f)[..., None], -1); np.put_along_axis(w, k[..., None] + 1, f[..., None], -1)
    return w


def body(skin, rings=84, sides=40):
    s = np.interp(np.linspace(0, 1, rings), [0, 0.06, 0.3, 0.42, 0.8, 1], [0, 0.015, 0.17, 0.34, 1.35, LENGTH])
    wide, back, belly, axis = shape(s).T
    a = np.linspace(0, 2 * np.pi, sides + 1)  # (from the belly, up its right side, over the back)
    # (a section a little fuller than an ellipse; the tail's stock a blade, keeled above and below)
    keel = np.clip((s - 1.25) / 0.35, 0, 1)[:, None]
    power = 2 / (2.15 - 0.45 * keel)
    x, y = np.sin(a)[None], -np.cos(a)[None]
    x, y = np.sign(x) * np.abs(x) ** power, np.sign(y) * np.abs(y) ** power
    high = np.where(y > 0, back[:, None], belly[:, None])
    p = np.stack([x * wide[:, None], y * high + axis[:, None], np.repeat(s[:, None], sides + 1, 1)], -1)
    uv = np.stack(np.broadcast_arrays(a[None] / (2 * np.pi), 0.9 * s[:, None] / LENGTH), -1)
    skin.grid(p, uv, np.repeat(spine_weights(s)[:, None], sides + 1, 1), True, True)


def foil(skin, root, out, stations, thick, joints, v, points=9, flip=False, curl=0.0):
    """A fin from `root` along `out`: at each station how far out it is, its leading and its trailing
    edge (metres back from the root), its thickness a share of its chord, thinning outward. `joints`
    gives each point's weights from how far behind the beak it is. `curl`: how far its tip bends down."""
    st = np.array(stations, float); t = np.linspace(0, 1, 2 * len(st) + 3)
    lead, trail, reach = (PchipInterpolator(np.linspace(0, 1, len(st)), st[:, k])(t) for k in (1, 2, 0))
    c = (1 - np.cos(np.linspace(0, np.pi, points))) / 2  # (along the chord, closer at its edges)
    half = 2.6 * (0.2969 * np.sqrt(c) - 0.126 * c - 0.3516 * c ** 2 + 0.2843 * c ** 3 - 0.1036 * c ** 4)  # (a wing's section)
    loop = np.r_[c, c[-2::-1]]; sign = np.r_[half, -half[-2::-1]]
    out = np.array(out, float) / np.linalg.norm(out); back = np.array([0, 0, 1.0])
    side = np.cross(out, back); side /= np.linalg.norm(side)
    # (thicker where it grows out of the body)
    stout = thick * (1 - 0.45 * t) * (1 + 0.9 * np.exp(-((t / 0.09) ** 2)))
    chord = trail - lead
    p = (np.array(root)[None, None] + out[None, None] * reach[:, None, None] + back[None, None] * (lead[:, None] + chord[:, None] * loop[None])[..., None]
         + side[None, None] * (sign[None] * (stout * chord)[:, None])[..., None] - np.array([0, 1.0, 0])[None, None] * (curl * reach ** 2)[:, None, None])
    uv = np.stack(np.broadcast_arrays(0.03 + 0.94 * loop[None], v + 0.028 * t[:, None]), -1)
    skin.grid(p, uv, joints(p), True, flip)
    # (its tip closed)
    tip = p[-1]; mid = tip.mean(0, keepdims=True)
    cap = np.stack([tip, np.repeat(mid, len(tip), 0)]); capuv = np.repeat(uv[-1:], 2, 0)
    skin.grid(cap, capuv, joints(cap), True, flip)


def normals(p, tri):
    """Smooth over points in one place, whatever their texture coordinates."""
    _, same = np.unique(np.round(p * 2e4).astype(np.int64), axis=0, return_inverse=True)
    same = same.ravel()
    face = np.cross(p[tri[:, 1]] - p[tri[:, 0]], p[tri[:, 2]] - p[tri[:, 0]])
    n = np.zeros((same.max() + 1, 3))
    for k in range(3):
        np.add.at(n, same[tri[:, k]], face)
    n = n[same]
    return n / np.maximum(np.linalg.norm(n, axis=1, keepdims=True), 1e-12)


def noise(shape, scale, seed):
    f = ndimage.gaussian_filter(np.random.default_rng(seed).standard_normal(shape), (scale * shape[0], scale * shape[1] * 0.6), mode="wrap")
    return f / f.std()


def picture(high=1024, wide=512):
    """Its skin: a dark cape, grey flanks, a pale belly, the stripe from eye to flipper. Round it across
    (the belly at both edges, the back in the middle), from beak to tail down; the fins at the foot."""
    v, u = np.mgrid[0:high, 0:wide]; v = (v + 0.5) / high / 0.9 * LENGTH; u = (u + 0.5) / wide
    up = np.abs(u - 0.5) * 2  # 0 on the back, 1 on the belly
    step = lambda a, b, x: np.clip((x - a) / (b - a), 0, 1) ** 2 * (3 - 2 * np.clip((x - a) / (b - a), 0, 1))
    hexc = lambda h: np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)]) / 255
    uneven = noise((high, wide), 0.02, 1) * 0.010 + noise((high, wide), 0.006, 2) * 0.004
    flank = np.broadcast_to(hexc("7d8790"), (high, wide, 3)).copy()
    mix = lambda img, c, t: img * (1 - t[..., None]) + c * t[..., None]
    # The cape: narrow over the head, deepest under the fin, gone into the tail's dark
    low = 0.30 + 0.13 * np.exp(-((v - 0.92) / 0.34) ** 2) - 0.10 * step(0.45, 0.2, v) + 0.35 * step(1.25, 1.7, v)
    belly = 0.655 - 0.05 * np.exp(-((v - 0.8) / 0.3) ** 2) + 0.16 * step(0.5, 0.25, v) * step(0.12, 0.2, v) + 0.30 * step(1.2, 1.55, v)
    img = mix(flank, hexc("e8e5e0"), step(-0.022, 0.022, up - belly + uneven))
    img = mix(img, hexc("3a434d"), 1 - step(-0.02, 0.02, up - low + uneven))
    # The beak: dark above and at its lips and tip, pale below
    beak = step(0.175, 0.15, v)
    img = mix(img, hexc("4a535c"), beak * (1 - step(0.50, 0.56, up)))
    img = mix(img, hexc("ded9d2"), beak * step(0.56, 0.60, up))
    img = mix(img, hexc("23282e"), beak * np.exp(-((up - 0.53) / 0.035) ** 2) * 0.9)
    img = mix(img, hexc("23282e"), step(0.022, 0.006, v))
    # (the line of the mouth goes on past the beak, a smile under the eye)
    mouth = 0.53 - 0.035 * np.clip((v - 0.15) / 0.09, 0, 1) ** 2
    img = mix(img, hexc("2b3138"), np.exp(-((up - mouth) / 0.012) ** 2) * step(0.14, 0.16, v) * step(0.25, 0.23, v) * 0.85)
    # The eye's patch, and the stripe from it to the flipper
    eye = np.exp(-(((up - 0.47) / 0.055) ** 2 + ((v - 0.262) / 0.020) ** 2))
    img = mix(img, hexc("2d343b"), np.clip(eye * 1.2, 0, 1))
    stripe = 0.50 + 0.16 * np.clip((v - 0.26) / 0.20, 0, 1)
    img = mix(img, hexc("434c55"), np.exp(-((up - stripe) / 0.030) ** 2) * step(0.25, 0.29, v) * step(0.49, 0.45, v) * 0.85)
    # The blowhole
    img = mix(img, hexc("14181c"), np.exp(-(((up) / 0.022) ** 2 + ((v - 0.292) / 0.0055) ** 2)))
    # (worn: faint scratches and a mottle)
    img = img * (1 + 0.035 * noise((high, wide), 0.012, 3))[..., None]
    scratch = ndimage.gaussian_filter(np.random.default_rng(5).random((high, wide)), (5.0, 0.6)); scratch = step(0.0, 1.0, (scratch - scratch.mean()) / scratch.std() / 3.2 - 0.75)
    img = mix(img, hexc("aab0b5"), scratch * 0.30)
    # The fins, at the foot: dark, a little paler towards their trailing edge
    fins = np.arange(high) >= 0.905 * high
    img[fins] = (hexc("363e47") * (1 + 0.16 * np.clip((u - 0.35) / 0.6, 0, 1))[..., None])[fins]
    return (np.clip(img, 0, 1) * 255 + 0.5).astype(np.uint8)


def build():
    skin = Skin()
    body(skin)
    on_back = lambda p: spine_weights(p[..., 2])
    # The fin on its back: tall, nearly upright, its trailing edge barely hollow
    foil(skin, (0, 0.128, 0.98), (0, 1, 0.0), [(0, -0.14, 0.150), (0.04, -0.098, 0.128), (0.09, -0.052, 0.110), (0.14, -0.008, 0.100), (0.185, 0.036, 0.098), (0.212, 0.070, 0.102)], 0.085, on_back, 0.915)
    # The flukes, held by the last joint
    last = np.eye(10)[7]
    flukes = lambda p: np.broadcast_to(last, p.shape[:-1] + (10,)).copy()
    for side in (1, -1):
        foil(skin, (0, 0, 1.825), (side, 0, 0.0), [(0, -0.075, 0.075), (0.05, -0.040, 0.078), (0.11, 0.004, 0.083), (0.17, 0.050, 0.104), (0.215, 0.094, 0.130), (0.238, 0.126, 0.146)], 0.075, flukes, 0.945)
        hand = np.eye(10)[8 if side < 0 else 9]
        foil(skin, (side * SHOULDER[0], SHOULDER[1], SHOULDER[2]), (side * 0.72, -0.60, 0.34), [(0, -0.052, 0.060), (0.05, -0.044, 0.056), (0.12, -0.012, 0.056), (0.19, 0.040, 0.076), (0.235, 0.088, 0.104), (0.25, 0.108, 0.114)], 0.10,
             lambda p: np.broadcast_to(hand, p.shape[:-1] + (10,)).copy(), 0.975, curl=0.5)
        # The eye
        a, b = np.meshgrid(np.linspace(0, np.pi, 7), np.linspace(0, 2 * np.pi, 13), indexing="ij")
        wide, _, _, axis = shape(0.262)
        ball = np.stack([np.sin(a) * np.cos(b) * 0.008, np.sin(a) * np.sin(b) * 0.008, np.cos(a) * 0.012], -1) + np.array([side * wide * 0.955, axis + 0.004, 0.262])
        skin.grid(ball, np.broadcast_to([0.5, 0.2925 / LENGTH * 0.9], ball.shape[:-1] + (2,)).copy(), np.broadcast_to(np.eye(10)[0], ball.shape[:-1] + (10,)).copy(), True)
    p, uv, w, tri = np.vstack(skin.p), np.vstack(skin.uv), np.vstack(skin.joint), np.vstack(skin.tri)
    size = np.linalg.norm(np.cross(p[tri[:, 1]] - p[tri[:, 0]], p[tri[:, 2]] - p[tri[:, 0]]), axis=1)
    tri = tri[size > 1e-10]
    return p, normals(p, tri), uv, w, tri


def save(path, p, n, uv, w, tri, image):
    blob, views, accessors = bytearray(), [], []

    def add(arr, kind, shape, target=None, bounds=False):
        while len(blob) % 4:
            blob.append(0)
        data = np.ascontiguousarray(arr).tobytes()
        view = {"buffer": 0, "byteOffset": len(blob), "byteLength": len(data)}
        if target:
            view["target"] = target
        views.append(view); blob.extend(data)
        acc = {"bufferView": len(views) - 1, "componentType": kind, "count": int(arr.shape[0]), "type": shape}
        if bounds:
            acc["min"], acc["max"] = arr.min(0).tolist(), arr.max(0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    # (the model's middle, where the body turns, at the origin: the game puts the joints itself)
    middle = np.array([0, 0, 0.90])
    joints = [np.array([0, shape(s)[3], s]) - middle for s in SPINE] + [np.array([side * SHOULDER[0], SHOULDER[1], SHOULDER[2]]) - middle for side in (-1, 1)]
    four = np.argsort(-w, axis=1)[:, :4]; weights = np.take_along_axis(w, four, 1); weights /= weights.sum(1, keepdims=True)
    bind = np.stack([np.array([[1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [-j[0], -j[1], -j[2], 1]]) for j in joints]).astype("<f4")
    attributes = {"POSITION": add((p - middle).astype("<f4"), 5126, "VEC3", 34962, True), "NORMAL": add(n.astype("<f4"), 5126, "VEC3", 34962), "TEXCOORD_0": add(uv.astype("<f4"), 5126, "VEC2", 34962),
                  "JOINTS_0": add(four.astype("<u2"), 5123, "VEC4", 34962), "WEIGHTS_0": add(weights.astype("<f4"), 5126, "VEC4", 34962)}
    indices = add(tri.reshape(-1).astype("<u4"), 5125, "SCALAR", 34963)
    binds = add(bind.reshape(-1, 16), 5126, "MAT4")
    png = io.BytesIO(); Image.fromarray(image).save(png, "PNG")
    while len(blob) % 4:
        blob.append(0)
    views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(png.getvalue())}); blob.extend(png.getvalue())
    while len(blob) % 4:
        blob.append(0)
    names = [f"spine_{k}" for k in range(8)] + ["flipper_l", "flipper_r"]
    nodes = [{"name": "spinner", "children": list(range(1, 12))}] + [{"name": name, "translation": [float(v) for v in at]} for name, at in zip(names, joints)] + [{"name": "spinner_skin", "mesh": 0, "skin": 0}]
    doc = {"asset": {"version": "2.0", "generator": "dolphin.py"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": nodes,
           "skins": [{"joints": list(range(1, 11)), "skeleton": 0, "inverseBindMatrices": binds}],
           "meshes": [{"name": "spinner", "primitives": [{"attributes": attributes, "indices": indices, "material": 0}]}],
           "materials": [{"name": "spinner", "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0.0, "roughnessFactor": 0.24}}],
           "textures": [{"source": 0, "sampler": 0}], "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 33071, "wrapT": 33071}], "images": [{"bufferView": len(views) - 1, "mimeType": "image/png"}],
           "buffers": [{"byteLength": len(blob)}], "bufferViews": views, "accessors": accessors}
    js = json.dumps(doc).encode(); js += b" " * (-len(js) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(js) + len(blob)) + struct.pack("<II", len(js), 0x4E4F534A) + js + struct.pack("<II", len(blob), 0x004E4942) + bytes(blob))


def preview(path, p, n, uv, tri, image):
    """From its left side, from above, and from before: plain light."""
    img = np.asarray(image).astype(float) / 255; light = np.array([-0.45, 0.8, -0.4]); light /= np.linalg.norm(light)
    sheet = Image.new("RGB", (1500, 1130), (70, 110, 135))
    # (across the picture, up it, towards the eye; its width in metres and in pixels, and where it goes)
    for right, up, toward, middle, metres, size, place in (((0, 0, 1), (0, 1, 0), (-1, 0, 0), 0.98, 2.1, (1500, 520), (0, 0)), ((0, 0, 1), (1, 0, 0), (0, 1, 0), 0.98, 2.1, (1500, 520), (0, 525)), ((1, 0, 0), (0, 1, 0), (0, 0, -1), 0.0, 0.8, (420, 420), (1080, 0))):
        (w, h), k = size, size[0] / metres
        x, y, z = (p @ np.array(right) - middle) * k + w / 2, h / 2 - (p @ np.array(up)) * k, p @ np.array(toward)
        depth = np.full((h, w), -9.0); col = np.zeros((h, w, 3)) + np.array([70, 110, 135]) / 255
        for t in tri:
            xs, ys = x[t], y[t]; d = (xs[1] - xs[0]) * (ys[2] - ys[0]) - (xs[2] - xs[0]) * (ys[1] - ys[0])
            i0, i1, j0, j1 = max(int(xs.min()), 0), min(int(xs.max()) + 1, w - 1), max(int(ys.min()), 0), min(int(ys.max()) + 1, h - 1)
            if abs(d) < 1e-9 or i1 < i0 or j1 < j0:
                continue
            jj, ii = np.mgrid[j0:j1 + 1, i0:i1 + 1]
            b = ((ii - xs[0]) * (ys[2] - ys[0]) - (xs[2] - xs[0]) * (jj - ys[0])) / d; c = ((xs[1] - xs[0]) * (jj - ys[0]) - (ii - xs[0]) * (ys[1] - ys[0])) / d; a = 1 - b - c
            zz = a * z[t[0]] + b * z[t[1]] + c * z[t[2]]
            inside = (a >= 0) & (b >= 0) & (c >= 0) & (zz > depth[jj, ii])
            if not inside.any():
                continue
            jq, iq, a, b, c = jj[inside], ii[inside], a[inside], b[inside], c[inside]
            depth[jq, iq] = zz[inside]
            mix = lambda v: a[:, None] * v[t[0]] + b[:, None] * v[t[1]] + c[:, None] * v[t[2]]
            q = mix(uv); tex = img[np.clip((q[:, 1] * img.shape[0]).astype(int), 0, img.shape[0] - 1), np.clip((q[:, 0] * img.shape[1]).astype(int), 0, img.shape[1] - 1)]
            facing = mix(n) @ np.array(toward)
            col[jq, iq] = np.where((facing > -0.2)[:, None], tex * (0.45 + 0.75 * np.clip(mix(n) @ light, 0, 1))[:, None], [1.0, 0, 1.0])
        sheet.paste(Image.fromarray((np.clip(col, 0, 1) * 255).astype(np.uint8)), place)
    sheet.save(path)


if __name__ == "__main__":
    p, n, uv, w, tri = build()
    image = picture()
    save(OUT, p, n, uv, w, tri, image)
    print(f"spinner.glb: {len(p)} points, {len(tri)} triangles, {p[:, 2].min():.2f} to {p[:, 2].max():.2f} m, {p[:, 1].min():.2f} to {p[:, 1].max():.2f} m high")
    if len(sys.argv) > 1:
        preview(sys.argv[1], p, n, uv, tri, image)
