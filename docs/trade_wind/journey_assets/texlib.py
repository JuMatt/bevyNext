# texture generators (numpy, sRGB 0..1, row 0 = v 0). exec after common.py
def tex_wood(n=512, seed=1, c0='33241a', c1='5b4533', grey='7d7466'):
    f = fbm(n, 3, 48, 5, seed); g = fbm(n, 2, 160, 3, seed + 1); h = fbm(n, 6, 6, 4, seed + 2)
    img = cmix(hexc(c0), hexc(c1), f * 0.8 + h * 0.3)
    img = lerp3(img, hexc('1f1610'), sstep(0.62, 0.8, g) * 0.6)          # dark grain lines / checks
    img = lerp3(img, hexc(grey), sstep(0.55, 0.9, fbm(n, 4, 24, 4, seed + 3)) * 0.35)   # sun-bleached streaks
    return np.ascontiguousarray(np.transpose(img, (1, 0, 2)))      # grain runs along v

def tex_thatch(n=512, seed=2):
    f = fbm(n, 90, 5, 4, seed); g = fbm(n, 200, 3, 2, seed + 1); h = fbm(n, 5, 5, 3, seed + 2)
    img = cmix(hexc('5c574a'), hexc('aea58c'), f * 0.75 + h * 0.3)
    img = lerp3(img, hexc('3a3428'), sstep(0.60, 0.82, g) * 0.75)        # gaps between leaves
    vv = (np.mgrid[0:n, 0:n][0] / n * 4) % 1.0                           # 4 courses per tile; butt ends at the bottom of each
    img = lerp3(img, hexc('2e2a20'), (1 - sstep(0.0, 0.10, vv + (fbm(n, 60, 2, 2, seed + 4) - 0.5) * 0.12)) * 0.75)
    img = lerp3(img, hexc('c9c0a2'), sstep(0.8, 1.0, vv) * sstep(0.5, 0.8, f) * 0.3)
    return img

def tex_weave(n=512, strips=24, seed=3):
    p = n / strips
    ys, xs = np.mgrid[0:n, 0:n]
    i = np.floor(xs / p).astype(int); j = np.floor(ys / p).astype(int)
    fx = xs / p - i; fy = ys / p - j
    rng = np.random.default_rng(seed)
    hv = rng.random(strips); vvv = rng.random(strips)
    over = ((i + j) % 2 == 0)                    # horizontal strip on top
    across = np.where(over, fy, fx); along = np.where(over, fx, fy)
    tone = np.where(over, hv[j % strips], vvv[i % strips])
    img = cmix(hexc('b9a676'), hexc('e0d1a6'), tone * 0.7 + 0.3 * fbm(n, 8, 8, 3, seed + 1))
    shade = (1 - np.abs(across - 0.5) * 2) ** 0.5 * (0.75 + 0.25 * np.sin(along * pi))
    img = img * (0.62 + 0.38 * shade[..., None])
    fib = fbm(n, 4, 128, 2, seed + 2); fib2 = fbm(n, 128, 4, 2, seed + 3)
    img = img * (0.9 + 0.2 * np.where(over, fib, fib2)[..., None])
    img = lerp3(img, hexc('5c4d30'), (1 - sstep(0.0, 0.07, np.minimum(across, 1 - across))) * 0.7)
    return img

def tex_sennit(n=128, seed=4):
    ys, xs = np.mgrid[0:n, 0:n] / n
    a = np.abs(((xs * 4 + ys * 8) % 1.0) - 0.5) * 2
    b = np.abs(((-xs * 4 + ys * 8) % 1.0) - 0.5) * 2
    w = np.where((np.floor(ys * 8) % 2) == 0, a, b)
    img = cmix(hexc('4f3622'), hexc('94714a'), w * 0.8 + 0.3 * fbm(n, 32, 32, 2, seed))
    return img

def tex_basalt(n=512, seed=5, c0='302f2e', c1='5a5753'):
    f = fbm(n, 6, 6, 5, seed); g = fbm(n, 48, 48, 3, seed + 1)
    img = cmix(hexc(c0), hexc(c1), f * 0.7 + g * 0.4)
    f1, e, idv = cells(n, 48, seed + 2)
    img = lerp3(img, hexc('151517'), (1 - sstep(0.05, 0.16, f1)) * (idv > 0.55) * 0.8)     # vesicles
    img = lerp3(img, hexc('7b7d74'), sstep(0.62, 0.8, fbm(n, 5, 5, 4, seed + 3)) * 0.35)   # pale lichen
    img = lerp3(img, hexc('4a4034'), sstep(0.6, 0.85, fbm(n, 3, 3, 4, seed + 4)) * 0.3)    # rusty weathering
    return img

def tex_paving(n=1024, k=14, seed=6, gap='161412', gapw=0.11):
    f1, e, idv = cells(n, k, seed, 0.85)
    g = fbm(n, 64, 64, 3, seed + 1); h = fbm(n, 6, 6, 3, seed + 2)
    img = cmix(hexc('343230'), hexc('625f5a'), idv * 0.75 + g * 0.3)
    img = lerp3(img, hexc('4a4136'), (idv > 0.8) * 0.4)
    img = img * (0.70 + 0.45 * (1 - sstep(0.0, 0.75, f1)))[..., None]            # rounded tops catch light
    img = lerp3(img, hexc('6f716a'), sstep(0.6, 0.85, h) * 0.25)
    f2, e2, id2 = cells(n, 90, seed + 5)
    img = lerp3(img, hexc('131314'), (1 - sstep(0.05, 0.14, f2)) * (id2 > 0.6) * 0.5)
    img = lerp3(img, hexc(gap), 1 - sstep(0.03, gapw, e + (g - 0.5) * 0.05))
    return img

def tex_coral(n=256, seed=7):
    f = fbm(n, 5, 5, 4, seed)
    img = cmix(hexc('a59c88'), hexc('d6cfbb'), f)
    f1, e, idv = cells(n, 36, seed + 1)
    img = lerp3(img, hexc('6f685a'), (1 - sstep(0.08, 0.22, f1)) * (idv > 0.4) * 0.7)
    img = lerp3(img, hexc('7f7f6a'), sstep(0.6, 0.85, fbm(n, 4, 4, 3, seed + 2)) * 0.35)
    return img

def tex_soil(n=256, seed=8):
    f = fbm(n, 6, 6, 5, seed); g = fbm(n, 48, 48, 2, seed + 1)
    img = cmix(hexc('1e1711'), hexc('3b2d20'), f * 0.7 + g * 0.4)
    return img

def tex_bark(n=512, seed=9):
    f = fbm(n, 5, 8, 5, seed); g = fbm(n, 60, 6, 3, seed + 1)
    img = cmix(hexc('6f6a60'), hexc('a8a294'), f * 0.8 + g * 0.25)
    img = lerp3(img, hexc('4b473f'), sstep(0.66, 0.85, fbm(n, 40, 5, 3, seed + 2)) * 0.6)     # vertical fissures
    img = lerp3(img, hexc('c4c2b4'), sstep(0.62, 0.8, fbm(n, 4, 4, 4, seed + 3)) * 0.45)      # pale lichen blotches
    img = lerp3(img, hexc('6b7458'), sstep(0.68, 0.85, fbm(n, 3, 3, 4, seed + 4)) * 0.3)      # green algae
    return img

def tex_leaf(w=64, h=128, seed=10, c0='234d18', c1='4b7d2b', rib='8aa85a'):
    ys, xs = np.mgrid[0:h, 0:w]; xs = xs / w; ys = ys / h
    f = fbm(w, 4, 8, 3, seed, m=h)
    img = cmix(hexc(c0), hexc(c1), f * 0.6 + 0.4 * (1 - np.abs(xs - 0.5) * 2))
    side = np.abs(((ys * 9 - np.abs(xs - 0.5) * 5) % 1.0) - 0.5) * 2
    img = lerp3(img, hexc(rib), (1 - sstep(0.0, 0.25, side)) * 0.3)
    img = lerp3(img, hexc(rib), (1 - sstep(0.0, 0.06, np.abs(xs - 0.5))) * 0.8)
    return img

def tex_driftwood(n=512, seed=11):
    f = fbm(n, 3, 40, 5, seed); g = fbm(n, 2, 140, 3, seed + 1)
    img = cmix(hexc('8f887b'), hexc('cfc9bb'), f * 0.8 + 0.3 * fbm(n, 5, 5, 3, seed + 2))
    img = lerp3(img, hexc('4c463d'), sstep(0.64, 0.8, g) * 0.75)       # long drying cracks
    img = lerp3(img, hexc('6b6659'), sstep(0.65, 0.85, fbm(n, 6, 20, 4, seed + 3)) * 0.4)
    return np.ascontiguousarray(np.transpose(img, (1, 0, 2)))      # grain runs along v

def tex_pole(n=256, seed=12):
    """bamboo / peeled pole: u round, v along"""
    f = fbm(n, 24, 3, 4, seed); h = fbm(n, 4, 4, 3, seed + 1)
    img = cmix(hexc('8d7f5e'), hexc('c0b28a'), f * 0.7 + h * 0.4)
    vv = (np.mgrid[0:n, 0:n][0] / n * 3) % 1.0
    img = lerp3(img, hexc('4d412c'), (1 - sstep(0.0, 0.035, np.abs(vv - 0.5))) * 0.8)   # nodes
    img = lerp3(img, hexc('5f5a4a'), sstep(0.6, 0.85, fbm(n, 3, 6, 3, seed + 2)) * 0.35)
    return img

def stone(mb, c, size, seed=0, nu=7, nv=4, mat=0, rot=None, uvs=1.0, flat=0.0, amp=0.22):
    """rounded boulder: ellipsoid with lumpy noise; size = full extents"""
    rnd = random.Random(seed)
    off = V((rnd.uniform(0, 50), rnd.uniform(0, 50), rnd.uniform(0, 50)))
    def fn(u):
        k = 1 + amp * noise.noise(u * 1.3 + off)
        return k
    M = Matrix.Translation(V(c)) @ (Euler(rot if rot else (rnd.uniform(-0.25, 0.25), rnd.uniform(-0.25, 0.25), rnd.uniform(0, 6.3)), 'XYZ').to_matrix().to_4x4())
    u0 = rnd.random(); v0 = rnd.random()
    mb.ellipsoid((0, 0, 0), (size[0] / 2, size[1] / 2, size[2] / 2), nu=nu, nv=nv, mat=mat, M=M, fn=fn,
                 urange=(u0, u0 + uvs * max(size[0], size[1]) * 1.5), vrange=(v0, v0 + uvs * size[2] * 1.5))

def taro(mb, pos, scale=1.0, seed=0, leaf_mat=0, stalk_mat=1, nleaf=4, yaw=None):
    """young taro: heart-shaped leaves on stalks, about 0.5 m high at scale 1. pos = base on the soil"""
    rnd = random.Random(seed)
    pos = V(pos)
    a0 = rnd.uniform(0, 6.28) if yaw is None else yaw
    for k in range(nleaf):
        a = a0 + k * 2 * pi / nleaf + rnd.uniform(-0.4, 0.4)
        h = scale * rnd.uniform(0.32, 0.5) * (0.75 if k == nleaf - 1 else 1.0)
        out = scale * rnd.uniform(0.08, 0.2)
        d = V((math.cos(a), math.sin(a), 0))
        top = pos + d * out + V((0, 0, h))
        path = [pos + d * 0.015, pos + d * (out * 0.35) + V((0, 0, h * 0.55)), top]
        path = smooth_path(path, 4)
        mb.tube(path, [0.011 * scale, 0.009 * scale, 0.007 * scale, 0.005 * scale], n=3, mat=stalk_mat, cap0=False, cap1=False,
                uvconst=(0.5, 0.5))
        # leaf blade: hangs from the stalk tip, pointing outwards and down
        L = scale * rnd.uniform(0.24, 0.34); W = L * 0.72
        tilt = rnd.uniform(0.6, 1.0)                     # droop angle
        fwd = (d * math.cos(tilt) - V((0, 0, 1)) * math.sin(tilt)).normalized()
        side = V((-d.y, d.x, 0))
        nrm = side.cross(fwd)
        prof = [(0.0, -0.20, 0.0), (0.22, -0.34, 0.03), (0.44, -0.26, 0.0), (0.5, 0.0, -0.03), (0.36, 0.34, -0.02), (0.0, 0.72, -0.06),
                (-0.36, 0.34, -0.02), (-0.5, 0.0, -0.03), (-0.44, -0.26, 0.0), (-0.22, -0.34, 0.03)]
        c = mb.vert(top + nrm * 0.0)
        idx = [mb.vert(top + side * (px * W) + fwd * (py * L) + nrm * (pz * L + 0.05 * L * abs(px) * 2)) for px, py, pz in prof]
        uvs = [(0.5 + px * 0.9, 0.36 + py * 0.85) for px, py, pz in prof]
        for i in range(len(idx)):
            j = (i + 1) % len(idx)
            mb.face((c, idx[i], idx[j]), [(0.5, 0.36), uvs[i], uvs[j]], leaf_mat)
