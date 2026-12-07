"""Bakes scanned moss into the river rocks' texture atlases (run once, offline).

The rock scans (Poly Haven `rock_moss_set_01`/`02`) carry little moss. Each texel of an atlas
is given its place and normal on its rock (the pieces' triangles drawn into UV space), then:
a scanned mossy rock surface (Poly Haven `mossy_rock`) projected from three sides replaces the
scan's colour, keeping the scan's own light and dark (its cracks and grain), and a scanned moss
carpet (`aerial_grass_rock`) covers what faces up, in patches, thickest in the hollows.
Photographs throughout: nothing is painted by formula but where each goes.

Usage: python3 moss_bake.py <props dir> <textures dir with mossy_rock_*, aerial_grass_rock_*>"""
import sys, struct, json
import numpy as np
from PIL import Image
from scipy import ndimage

props, tex = sys.argv[1].rstrip('/') + '/', sys.argv[2].rstrip('/') + '/'
RES = 2048
manifest = json.load(open(props + 'props.json'))


def load(name):
    d = open(props + name + '.mesh', 'rb').read()
    nv, ni = struct.unpack('<II', d[4:12])
    v = np.frombuffer(d, '<f4', nv * 8, 12).reshape(nv, 8)
    i = np.frombuffer(d, '<u4', ni, 12 + nv * 32).reshape(-1, 3)
    return v, i


def image(name, mode='RGB'):
    return np.asarray(Image.open(tex + name).convert(mode)).astype(np.float32) / 255.0


def sample(img, u, v):
    h, w = img.shape[:2]
    x = (u % 1.0) * w - 0.5
    y = (v % 1.0) * h - 0.5
    x0, y0 = np.floor(x).astype(int), np.floor(y).astype(int)
    fx, fy = (x - x0)[..., None], (y - y0)[..., None]
    a = img[y0 % h, x0 % w]; b = img[y0 % h, (x0 + 1) % w]
    c = img[(y0 + 1) % h, x0 % w]; d = img[(y0 + 1) % h, (x0 + 1) % w]
    return (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy


def triplanar(img, p, n, tile):
    w = np.abs(n) ** 4
    w /= w.sum(axis=-1, keepdims=True) + 1e-9
    q = p / tile
    return (sample(img, q[..., 2], q[..., 1]) * w[..., 0:1] + sample(img, q[..., 0], q[..., 2]) * w[..., 1:2]
            + sample(img, q[..., 0], q[..., 1]) * w[..., 2:3])


rng = np.random.default_rng(7)
LATTICE = rng.random((64, 64, 64)).astype(np.float32)


def noise(p, scale):
    q = p / scale
    i = np.floor(q).astype(int); f = q - i; f = f * f * (3 - 2 * f)
    def at(dx, dy, dz):
        return LATTICE[(i[..., 0] + dx) % 64, (i[..., 1] + dy) % 64, (i[..., 2] + dz) % 64]
    x0 = at(0, 0, 0) * (1 - f[..., 0]) + at(1, 0, 0) * f[..., 0]
    x1 = at(0, 1, 0) * (1 - f[..., 0]) + at(1, 1, 0) * f[..., 0]
    x2 = at(0, 0, 1) * (1 - f[..., 0]) + at(1, 0, 1) * f[..., 0]
    x3 = at(0, 1, 1) * (1 - f[..., 0]) + at(1, 1, 1) * f[..., 0]
    return (x0 * (1 - f[..., 1]) + x1 * f[..., 1]) * (1 - f[..., 2]) + (x2 * (1 - f[..., 1]) + x3 * f[..., 1]) * f[..., 2]


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


rock = image('mossy_rock_diff_2k.jpg')
rock_rough = image('mossy_rock_rough_2k.jpg', 'L')
carpet = image('aerial_grass_rock_diff_2k.jpg')

for set_name in ['moss_rocks_1', 'moss_rocks_2']:
    pos = np.zeros((RES, RES, 3), np.float32)
    nor = np.zeros((RES, RES, 3), np.float32)
    seen = np.zeros((RES, RES), bool)
    offset = 0.0
    for piece, info in manifest['pieces'].items():
        if info['set'] != set_name:
            continue
        v, tris = load(piece)
        uv = v[:, 6:8] * RES
        # (each rock in its own stretch of space, so no two share a pattern)
        p3 = v[:, :3] + np.array([offset, 0, 0], np.float32); offset += 7.0
        for t in tris:
            a, b, c = uv[t]
            lo = np.floor(np.minimum(np.minimum(a, b), c)).astype(int) - 1
            hi = np.ceil(np.maximum(np.maximum(a, b), c)).astype(int) + 1
            lo = np.clip(lo, 0, RES - 1); hi = np.clip(hi, 0, RES)
            if hi[0] <= lo[0] or hi[1] <= lo[1]:
                continue
            xs, ys = np.meshgrid(np.arange(lo[0], hi[0]) + 0.5, np.arange(lo[1], hi[1]) + 0.5)
            den = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
            if abs(den) < 1e-9:
                continue
            w0 = ((b[1] - c[1]) * (xs - c[0]) + (c[0] - b[0]) * (ys - c[1])) / den
            w1 = ((c[1] - a[1]) * (xs - c[0]) + (a[0] - c[0]) * (ys - c[1])) / den
            w2 = 1 - w0 - w1
            inside = (w0 >= -0.6 / max(hi[0] - lo[0], 1)) & (w1 >= -0.6 / max(hi[0] - lo[0], 1)) & (w2 >= -0.6 / max(hi[0] - lo[0], 1))
            if not inside.any():
                continue
            sl = (slice(lo[1], hi[1]), slice(lo[0], hi[0]))
            w = np.stack([w0, w1, w2], -1)[inside]
            pos[sl][inside] = w @ p3[t]
            nor[sl][inside] = w @ v[t, 3:6]
            seen[sl][inside] = True
    # Texels between the islands take their nearest island's values (no seams at the mips)
    idx = ndimage.distance_transform_edt(~seen, return_distances=False, return_indices=True)
    pos, nor = pos[idx[0], idx[1]], nor[idx[0], idx[1]]
    nor /= np.linalg.norm(nor, axis=-1, keepdims=True) + 1e-9

    scan = np.asarray(Image.open(props + set_name + '_scan_diff.png').convert('RGB')).astype(np.float32) / 255.0
    arm = np.asarray(Image.open(props + set_name + '_scan_arm.png').convert('RGB')).astype(np.float32) / 255.0
    tone = scan @ np.array([0.3, 0.59, 0.11], np.float32)
    # The scan's own relief: its tone against its surroundings' (cracks dark, edges light)
    relief = np.clip(tone / (ndimage.gaussian_filter(tone, 24) + 1e-3), 0.45, 1.6)
    base = triplanar(rock, pos, nor, 1.3) * relief[..., None] * 0.9
    # Moss carpet: what faces up, in patches a hand to an arm across, and down into the hollows
    hollow = 1.0 - smooth(0.75, 1.0, relief)
    patches = noise(pos, 0.45) * 0.6 + noise(pos, 0.13) * 0.4
    moss = smooth(0.38, 0.62, nor[..., 1] * 0.7 + (patches - 0.5) * 1.3 + hollow * 0.35)
    # (a thin film of it further down, where the rock stays damp)
    film = 0.22 * smooth(0.35, 0.8, noise(pos, 0.3) + nor[..., 1] * 0.3)
    green = triplanar(carpet, pos, nor, 0.55)
    # (a deeper, wetter green than the photographed sunlit moss)
    # (the photograph is of sunlit, yellowing moss: the same texture taken to the dark green
    # of moss in a rainforest's shade, its yellow kept only in the highlights)
    lum = (green @ np.array([0.3, 0.59, 0.11], np.float32))[..., None]
    green = (green * 0.35 + lum * np.array([0.42, 0.78, 0.26], np.float32) * 0.65) * 0.62 * (0.7 + 0.5 * relief[..., None])
    cover = np.maximum(moss, film)[..., None]
    out = base * (1 - cover) + green * cover
    Image.fromarray((np.clip(out, 0, 1) * 255).astype(np.uint8)).save(props + set_name + '_diff.png')
    rough = triplanar(rock_rough[..., None], pos, nor, 1.3)[..., 0] * (1 - cover[..., 0]) + 0.95 * cover[..., 0]
    arm_out = arm.copy(); arm_out[..., 1] = np.clip(rough, 0, 1)
    Image.fromarray((arm_out * 255).astype(np.uint8)).save(props + set_name + '_arm.png')
    print(set_name, 'covered %.0f %%' % (100 * moss[seen].mean()))
