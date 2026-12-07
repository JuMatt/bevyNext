import bpy, bmesh, math, random, os
import numpy as np
from mathutils import Vector, Matrix, Euler, Quaternion, noise

JOB = '/private/tmp/claude-501/s/868179190158/scratchpad/assets_job'
OUT = '/Users/julienmattei/Games/bevyNext/bevy-0.20/assets/trade_wind/journey'
PREV = JOB + '/previews'
TEX = JOB + '/tex'
for d in (PREV, TEX, OUT):
    os.makedirs(d, exist_ok=True)
V = Vector
pi = math.pi


def reset():
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    for coll in (bpy.data.meshes, bpy.data.materials, bpy.data.images, bpy.data.cameras,
                 bpy.data.lights, bpy.data.curves):
        for b in list(coll):
            try:
                coll.remove(b)
            except Exception:
                pass
    try:
        bpy.ops.outliner.orphans_purge(do_local_ids=True, do_linked_ids=True, do_recursive=True)
    except Exception:
        pass


# ---------------------------------------------------------------- colour / textures
def s2l(c):
    return tuple(((x / 12.92) if x <= 0.04045 else ((x + 0.055) / 1.055) ** 2.4) for x in c)


def hexc(h):
    h = h.lstrip('#')
    return tuple(int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))


def vnoise(n, cx, cy, rng, m=None):
    m = m or n
    g = rng.random((cy, cx))
    ys = np.arange(m) / m * cy
    xs = np.arange(n) / n * cx
    y0 = np.floor(ys).astype(int); x0 = np.floor(xs).astype(int)
    fy = ys - y0; fx = xs - x0
    fy = fy * fy * (3 - 2 * fy); fx = fx * fx * (3 - 2 * fx)
    y1 = (y0 + 1) % cy; x1 = (x0 + 1) % cx
    a = g[np.ix_(y0, x0)]; b = g[np.ix_(y0, x1)]; c = g[np.ix_(y1, x0)]; d = g[np.ix_(y1, x1)]
    fx = fx[None, :]; fy = fy[:, None]
    return (a * (1 - fx) + b * fx) * (1 - fy) + (c * (1 - fx) + d * fx) * fy


def fbm(n, cx, cy, octs=4, seed=0, m=None):
    """tileable noise, n wide, m high (rows), values 0..1"""
    rng = np.random.default_rng(seed)
    out = 0; amp = 1; tot = 0
    for i in range(octs):
        out = out + amp * vnoise(n, max(1, cx * 2 ** i), max(1, cy * 2 ** i), rng, m)
        tot += amp; amp *= 0.5
    return out / tot


def cmix(a, b, t):
    a = np.array(a, dtype=np.float32); b = np.array(b, dtype=np.float32)
    t = np.clip(t, 0, 1)[..., None]
    return a * (1 - t) + b * t


def lerp3(img, col, t):
    t = np.clip(t, 0, 1)[..., None]
    return img * (1 - t) + np.array(col, dtype=np.float32) * t


def sstep(a, b, x):
    t = np.clip((x - a) / (b - a + 1e-12), 0, 1)
    return t * t * (3 - 2 * t)


def cells(n, k, seed=0, jitter=0.9):
    """tileable voronoi: returns F1, F2-F1, cell random id (0..1), all n x n; k cells per side"""
    rng = np.random.default_rng(seed)
    px = rng.random((k, k)) * jitter + (1 - jitter) / 2
    py = rng.random((k, k)) * jitter + (1 - jitter) / 2
    rid = rng.random((k, k))
    ys, xs = np.mgrid[0:n, 0:n] / n * k
    cy = np.floor(ys).astype(int); cx = np.floor(xs).astype(int)
    f1 = np.full((n, n), 9.0); f2 = np.full((n, n), 9.0); idv = np.zeros((n, n))
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            yy = cy + dy; xx = cx + dx
            d = np.hypot(xx + px[yy % k, xx % k] - xs, yy + py[yy % k, xx % k] - ys)
            r = rid[yy % k, xx % k]
            nearer = d < f1
            f2 = np.where(nearer, f1, np.minimum(f2, d))
            idv = np.where(nearer, r, idv)
            f1 = np.where(nearer, d, f1)
    return f1, f2 - f1, idv


def save_img(name, arr):
    arr = np.clip(np.asarray(arr, dtype=np.float32), 0, 1)
    h, w = arr.shape[:2]
    if name in bpy.data.images:
        bpy.data.images.remove(bpy.data.images[name])
    img = bpy.data.images.new(name, w, h, alpha=False)
    px = np.ones((h, w, 4), dtype=np.float32)
    px[..., :3] = arr
    img.pixels.foreach_set(px.ravel())
    img.filepath_raw = TEX + '/' + name + '.png'
    img.file_format = 'PNG'
    img.save()
    img.pack()
    return img


def mat(name, color=(0.5, 0.5, 0.5), rough=0.85, image=None, metallic=0.0, twosided=True):
    """color given in sRGB 0..1; image = numpy array (sRGB) or bpy image"""
    if name in bpy.data.materials:
        return bpy.data.materials[name]
    m = bpy.data.materials.new(name)
    try:
        m.use_nodes = True
    except Exception:
        pass
    b = [n for n in m.node_tree.nodes if n.type == 'BSDF_PRINCIPLED'][0]
    b.inputs['Base Color'].default_value = (*s2l(color), 1)
    b.inputs['Roughness'].default_value = rough
    b.inputs['Metallic'].default_value = metallic
    if image is not None:
        if not isinstance(image, bpy.types.Image):
            image = save_img(name + '_tex', image)
        t = m.node_tree.nodes.new('ShaderNodeTexImage')
        t.image = image
        m.node_tree.links.new(t.outputs['Color'], b.inputs['Base Color'])
    m.use_backface_culling = not twosided
    return m


# ---------------------------------------------------------------- splines
def spline(keys, ts):
    """keys: list of (t, v...) sorted by t. ts: iterable of t. cubic hermite (catmull-rom, nonuniform).
    returns numpy array len(ts) x dim"""
    k = np.array(keys, dtype=float)
    t = k[:, 0]; v = k[:, 1:]
    n = len(t)
    m = np.zeros_like(v)
    for i in range(n):
        if i == 0:
            m[i] = (v[1] - v[0]) / (t[1] - t[0])
        elif i == n - 1:
            m[i] = (v[-1] - v[-2]) / (t[-1] - t[-2])
        else:
            m[i] = (v[i + 1] - v[i - 1]) / (t[i + 1] - t[i - 1])
    ts = np.atleast_1d(np.array(ts, dtype=float))
    out = np.zeros((len(ts), v.shape[1]))
    for j, x in enumerate(ts):
        x = min(max(x, t[0]), t[-1])
        i = int(np.searchsorted(t, x, side='right') - 1)
        i = min(max(i, 0), n - 2)
        h = t[i + 1] - t[i]
        s = (x - t[i]) / h
        h00 = 2 * s ** 3 - 3 * s ** 2 + 1; h10 = s ** 3 - 2 * s ** 2 + s
        h01 = -2 * s ** 3 + 3 * s ** 2; h11 = s ** 3 - s ** 2
        out[j] = h00 * v[i] + h10 * h * m[i] + h01 * v[i + 1] + h11 * h * m[i + 1]
    return out


def lin_interp(keys, x):
    k = np.array(keys, dtype=float)
    return np.array([np.interp(x, k[:, 0], k[:, i]) for i in range(1, k.shape[1])]).T


def smooth_path(points, n):
    """catmull-rom through points (Vectors), n samples; returns list of Vector"""
    pts = [V(p) for p in points]
    d = [0.0]
    for a, b in zip(pts, pts[1:]):
        d.append(d[-1] + max((b - a).length, 1e-6))
    keys = [(d[i], *pts[i]) for i in range(len(pts))]
    out = spline(keys, np.linspace(0, d[-1], n))
    return [V(o) for o in out]


def fillet_path(A, J, B, fil=0.04, n=4):
    """polyline A-J-B with rounded corner at J. returns points, and normalised joint-relative params
    (0..1 on first segment, 1..2 on second)"""
    A = V(A); J = V(J); B = V(B)
    u1 = (J - A); l1 = u1.length; u1 = u1 / l1
    u2 = (B - J); l2 = u2.length; u2 = u2 / l2
    f = min(fil, l1 * 0.4, l2 * 0.4)
    p0 = J - u1 * f; p2 = J + u2 * f
    pts = []; par = []
    for i in range(n + 1):
        t = i / n
        pts.append(p0 * (1 - t) ** 2 + J * 2 * t * (1 - t) + p2 * t * t)
    par = [1 - f / l1 * (1 - i / n) * 1.0 if i <= n / 2 else 1 + f / l2 * (i / n - 0.5) * 2 for i in range(n + 1)]
    return pts, par


def frames(path, hint=(0, 0, 1)):
    """parallel transport frames: returns list of (T, N, B). N starts as close as possible to hint."""
    n = len(path)
    T = []
    for i in range(n):
        a = path[max(i - 1, 0)]; b = path[min(i + 1, n - 1)]
        t = (b - a)
        if t.length < 1e-9:
            t = V((0, 0, 1))
        T.append(t.normalized())
    h = V(hint)
    N0 = h - T[0] * h.dot(T[0])
    if N0.length < 1e-5:
        h = V((1, 0, 0)); N0 = h - T[0] * h.dot(T[0])
        if N0.length < 1e-5:
            h = V((0, 1, 0)); N0 = h - T[0] * h.dot(T[0])
    N0.normalize()
    out = [(T[0], N0, T[0].cross(N0))]
    for i in range(1, n):
        q = T[i - 1].rotation_difference(T[i])
        N = (q @ out[-1][1])
        N = (N - T[i] * N.dot(T[i])).normalized()
        out.append((T[i], N, T[i].cross(N)))
    return out


# ---------------------------------------------------------------- mesh builder
class MB:
    def __init__(s):
        s.v = []; s.f = []; s.uv = []; s.m = []

    def vert(s, p):
        s.v.append((p[0], p[1], p[2])); return len(s.v) - 1

    def face(s, idx, uv=None, mat=0):
        s.f.append(tuple(idx)); s.uv.append(list(uv) if uv else [(0.02, 0.02)] * len(idx)); s.m.append(mat)

    def loft(s, rings, mat=0, closed=True, cap0=False, cap1=False, us=None, vs=None, M=None, uvconst=None,
             capuv=None):
        """rings: list of lists of points (equal length). us: N+1 (closed) or N values; vs: len(rings)"""
        R = len(rings); N = len(rings[0])
        if us is None:
            us = [j / N for j in range(N + 1)] if closed else [j / max(N - 1, 1) for j in range(N)]
        if vs is None:
            vs = [i / max(R - 1, 1) for i in range(R)]
        idx = []
        for r in rings:
            row = []
            for p in r:
                p = V(p)
                if M is not None:
                    p = M @ p
                row.append(s.vert(p))
            idx.append(row)
        nj = N if closed else N - 1
        for i in range(R - 1):
            for j in range(nj):
                j2 = (j + 1) % N
                if uvconst:
                    uv = [uvconst] * 4
                else:
                    uv = [(us[j], vs[i]), (us[j + 1], vs[i]), (us[j + 1], vs[i + 1]), (us[j], vs[i + 1])]
                s.face((idx[i][j], idx[i][j2], idx[i + 1][j2], idx[i + 1][j]), uv, mat(i, j) if callable(mat) else mat)
        for cap, i in ((cap0, 0), (cap1, R - 1)):
            if cap:
                c = V((0, 0, 0))
                for k in idx[i]:
                    c += V(s.v[k])
                c /= N
                ci = s.vert(c)
                for j in range(nj):
                    j2 = (j + 1) % N
                    if uvconst or capuv:
                        uv = [uvconst or capuv] * 3
                    else:
                        uv = [(us[j], vs[i]), (us[j + 1], vs[i]), ((us[j] + us[j + 1]) / 2, vs[i])]
                    s.face((idx[i][j], idx[i][j2], ci), uv, mat(min(i, R - 2), j) if callable(mat) else mat)
        return idx

    def tube(s, path, radii, n=8, mat=0, hint=(0, 0, 1), cap0=True, cap1=True, vtile=1.0, utile=1.0, M=None,
             uvconst=None, round0=False, round1=False, phase=0.0, v0=0.0):
        """path: list of Vector; radii: float, list of floats, or list of (a,b) (a along N, b along B)"""
        path = [V(p) for p in path]
        if not isinstance(radii, (list, tuple, np.ndarray)):
            radii = [radii] * len(path)
        radii = [(r, r) if not isinstance(r, (list, tuple)) else r for r in radii]
        path = list(path); radii = list(radii)
        if round0:
            d = (path[0] - path[1]).normalized(); r = radii[0]
            ext = []; rr = []
            for a in (80, 55, 28):
                a = math.radians(a)
                ext.append(path[0] + d * max(r) * math.sin(a)); rr.append((r[0] * math.cos(a), r[1] * math.cos(a)))
            path = ext + path; radii = rr + radii
        if round1:
            d = (path[-1] - path[-2]).normalized(); r = radii[-1]
            base1 = path[-1]
            for a in (28, 55, 80):
                a = math.radians(a)
                path.append(base1 + d * max(r) * math.sin(a)); radii.append((r[0] * math.cos(a), r[1] * math.cos(a)))
        fr = frames(path, hint)
        rings = []; vs = []; acc = v0
        for i, (p, (T, N, B)) in enumerate(zip(path, fr)):
            if i > 0:
                acc += (path[i] - path[i - 1]).length / vtile
            vs.append(acc)
            a, b = radii[i]
            rings.append([p + N * (a * math.cos(phase + 2 * pi * j / n)) + B * (b * math.sin(phase + 2 * pi * j / n))
                          for j in range(n)])
        us = [j / n * utile for j in range(n + 1)]
        return s.loft(rings, mat=mat, cap0=cap0, cap1=cap1, us=us, vs=vs, M=M, uvconst=uvconst)

    def ellipsoid(s, c, r, nu=8, nv=5, mat=0, M=None, uvconst=None, urange=(0, 1), vrange=(0, 1), fn=None):
        """ellipsoid centred c radii r (x,y,z); rings along z. fn(p_unit)->scale factor optional"""
        c = V(c)
        rings = []
        pole = 0.5 if nv <= 4 else 0.28
        for i in range(nv + 1):
            th = pole + (pi - 2 * pole) * i / nv
            z = -math.cos(th); rr = math.sin(th)
            ring = []
            for j in range(nu):
                a = 2 * pi * j / nu
                u = V((rr * math.cos(a), rr * math.sin(a), z))
                k = fn(u) if fn else 1.0
                ring.append(c + V((u.x * r[0] * k, u.y * r[1] * k, u.z * r[2] * k)))
            rings.append(ring)
        us = [urange[0] + (urange[1] - urange[0]) * j / nu for j in range(nu + 1)]
        vs = [vrange[0] + (vrange[1] - vrange[0]) * i / nv for i in range(nv + 1)]
        return s.loft(rings, mat=mat, cap0=True, cap1=True, us=us, vs=vs, M=M, uvconst=uvconst)

    def box(s, c, size, mat=0, M=None, tile=1.0, uvconst=None, uvoff=(0, 0), skip=()):
        """axis-aligned box (then transformed by M). UVs: longest axes in metres/tile.
        skip: face names among '+x','-x','+y','-y','+z','-z'"""
        c = V(c); hx, hy, hz = size[0] / 2, size[1] / 2, size[2] / 2
        P = [V((sx * hx, sy * hy, sz * hz)) + c for sz in (-1, 1) for sy in (-1, 1) for sx in (-1, 1)]
        if M is not None:
            P = [M @ p for p in P]
        i0 = [s.vert(p) for p in P]
        faces = {'-z': (0, 2, 3, 1), '+z': (4, 5, 7, 6), '-y': (0, 1, 5, 4), '+y': (2, 6, 7, 3),
                 '-x': (0, 4, 6, 2), '+x': (1, 3, 7, 5)}
        dims = {'-z': (0, 1), '+z': (0, 1), '-y': (0, 2), '+y': (0, 2), '-x': (1, 2), '+x': (1, 2)}
        for k, f in faces.items():
            if k in skip:
                continue
            if uvconst:
                uv = [uvconst] * 4
            else:
                a, b = dims[k]
                uv = []
                for vi in f:
                    q = [(-hx, hx)[vi & 1], (-hy, hy)[(vi >> 1) & 1], (-hz, hz)[(vi >> 2) & 1]]
                    uu, vv = q[a] / tile + uvoff[0], q[b] / tile + uvoff[1]
                    if size[a] > size[b]:
                        uu, vv = vv, uu
                    uv.append((uu, vv))
            s.face([i0[i] for i in f], uv, mat)

    def merge(s, o, M=None, matmap=None):
        base = len(s.v)
        for p in o.v:
            p = V(p)
            if M is not None:
                p = M @ p
            s.v.append(tuple(p))
        for f, uv, m in zip(o.f, o.uv, o.m):
            s.f.append(tuple(i + base for i in f)); s.uv.append(uv); s.m.append(matmap[m] if matmap else m)

    def displace(s, amp, scale, seed=0.0, start=0):
        off = V((seed * 13.1, seed * 7.7, seed * 3.3))
        for i in range(start, len(s.v)):
            p = V(s.v[i])
            d = noise.noise_vector(p * scale + off) * amp
            s.v[i] = tuple(p + d)

    def ntris(s):
        return sum(len(f) - 2 for f in s.f)

    def obj(s, name, mats, origin=None, parent=None, sharp=45, recalc=True, weld=0.0, smooth=True):
        me = bpy.data.meshes.new(name)
        me.from_pydata(s.v, [], s.f)
        uvl = me.uv_layers.new(name='UVMap')
        flat = []
        for uv in s.uv:
            for u in uv:
                flat.extend(u)
        uvl.data.foreach_set('uv', flat)
        if not isinstance(mats, (list, tuple)):
            mats = [mats]
        for m in mats:
            me.materials.append(m)
        me.polygons.foreach_set('material_index', s.m)
        bm = bmesh.new(); bm.from_mesh(me)
        if weld > 0:
            bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=weld)
        if recalc:
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        ang = math.radians(sharp)
        for f in bm.faces:
            f.smooth = smooth
        for e in bm.edges:
            if len(e.link_faces) == 2:
                try:
                    e.smooth = e.calc_face_angle() < ang
                except Exception:
                    e.smooth = True
        bm.to_mesh(me); bm.free()
        me.update()
        o = bpy.data.objects.new(name, me)
        bpy.context.scene.collection.objects.link(o)
        if origin is not None:
            origin = V(origin)
            me.transform(Matrix.Translation(-origin))
            o.location = origin
        if parent is not None:
            o.parent = parent
        return o


def empty(name, loc, parent=None, size=0.1):
    o = bpy.data.objects.new(name, None)
    o.empty_display_size = size
    o.location = V(loc)
    bpy.context.scene.collection.objects.link(o)
    if parent is not None:
        o.parent = parent
    return o


def TRS(loc=(0, 0, 0), rot=(0, 0, 0), scale=1.0):
    if not isinstance(scale, (tuple, list)):
        scale = (scale, scale, scale)
    return Matrix.LocRotScale(V(loc), Euler(rot, 'XYZ'), V(scale))


def body_rings(keys, n_st, n_ring, power=2.0, t0=None, t1=None, fn=None):
    """Body of revolution-ish along +Y (front). keys: (y, zc, halfw, up, down[, power]).
    Ring starts at belly (u=0), goes over right(+x) side? -> order: bottom, +x, top, -x.
    returns rings, ys.  fn(y, ang, p)->p optional modifier"""
    k = np.array([list(kk)[:5] for kk in keys], dtype=float)
    order = np.argsort(k[:, 0]); k = k[order]
    ys = np.linspace(k[0, 0] if t0 is None else t0, k[-1, 0] if t1 is None else t1, n_st)
    vals = spline([tuple(r) for r in k], ys)
    rings = []
    for y, (zc, w, up, dn) in zip(ys, vals):
        w = max(w, 1e-4); up = max(up, 1e-4); dn = max(dn, 1e-4)
        ring = []
        for j in range(n_ring):
            a = 2 * pi * j / n_ring - pi / 2
            ca, sa = math.cos(a), math.sin(a)
            e = 2.0 / power
            x = w * math.copysign(abs(ca) ** e, ca)
            z = (up if sa > 0 else dn) * math.copysign(abs(sa) ** e, sa)
            p = V((x, y, zc + z))
            if fn:
                p = fn(y, a, p)
            ring.append(p)
        rings.append(ring)
    return rings, ys


SECS = {4: [0.0, 0.4, 1.0, 0.4], 6: [0.0, 0.25, 0.7, 1.0, 0.7, 0.25], 8: [0.0, 0.12, 0.42, 0.8, 1.0, 0.8, 0.42, 0.12]}


def fin(mb, O, sd, cd, keys, span, th, nst=8, sec=6, mat=0, mat2=None, bend=None, mod=None, ease=1.0,
        uvconst=None, asym=1.0, M=None):
    """flat fin. O root origin; sd span direction; cd chord direction (forward); keys (s, le, te[, thk]) metres
    along cd; th max thickness (half). mat2 = material of the lower (-n) side. n = sd x cd"""
    O = V(O); sd = V(sd).normalized(); cd = V(cd); cd = (cd - sd * cd.dot(sd)).normalized()
    nrm = sd.cross(cd)
    keys = [tuple(k) + ((1.0,) if len(k) == 3 else ()) for k in keys]
    ss = [1 - (1 - i / (nst - 1)) ** ease for i in range(nst)]
    vals = spline(keys, ss)
    cs = SECS[sec]; h = sec // 2
    rings = []
    for s_, (le, te, tk) in zip(ss, vals):
        if mod:
            dl, dt = mod(s_); le += dl; te += dt
        ch = le - te
        b = bend(s_) if bend else 0.0
        ring = []
        for k, c in enumerate(cs):
            prof = math.sqrt(max(c, 0)) * (1 - c) * 2.6 if k not in (0, h) else 0.0
            sign = 1.0 if 0 < k < h else -asym
            ring.append(O + sd * (s_ * span) + cd * (le - c * ch) + nrm * (b + sign * th * tk * min(prof, 1.0)))
        rings.append(ring)
    m = mat
    if mat2 is not None:
        ma, mb_ = (mat, mat2) if nrm.z >= 0 else (mat2, mat)
        m = lambda i, j: ma if j < h else mb_
    us = [k / sec for k in range(sec + 1)]
    return mb.loft(rings, mat=m, cap0=True, cap1=True, us=us, vs=ss, uvconst=uvconst, M=M)


class Profile:
    """body along Y from keys (y, zc, hw, up, dn)"""
    def __init__(s, keys, power=2.0):
        k = sorted([tuple(kk[:5]) for kk in keys]); s.keys = k; s.power = power
        s.y0 = k[0][0]; s.y1 = k[-1][0]

    def pt(s, y, a, scale=1.0):
        zc, w, up, dn = spline(s.keys, [y])[0]
        w = max(w, 1e-4); up = max(up, 1e-4); dn = max(dn, 1e-4)
        ca, sa = math.cos(a), math.sin(a); e = 2.0 / s.power
        return V((scale * w * math.copysign(abs(ca) ** e, ca), y, zc + scale * (up if sa > 0 else dn) * math.copysign(abs(sa) ** e, sa)))

    def nrm(s, y, a):
        p = s.pt(y, a); d = 0.02
        t1 = s.pt(y, a + d) - s.pt(y, a - d); t2 = s.pt(y + (s.y1 - s.y0) * 0.005, a) - s.pt(y - (s.y1 - s.y0) * 0.005, a)
        n = t2.cross(t1)
        if n.length < 1e-9:
            return V((0, 0, 1))
        n.normalize()
        c = s.pt(y, a) - V((0, y, spline(s.keys, [y])[0][0]))
        return n if n.dot(c) > 0 else -n

    def rings(s, ys, n, scale=None):
        out = []
        for i, y in enumerate(ys):
            sc = scale[i] if scale is not None else 1.0
            out.append([s.pt(y, 2 * pi * j / n - pi / 2, sc) for j in range(n)])
        return out

    def v(s, y):
        return (y - s.y0) / (s.y1 - s.y0)


def dome(mb, c, n, r, h, mat=0, uvconst=None, seg=6):
    """low bump at c, axis n, radius r, height h"""
    n = V(n).normalized(); c = V(c)
    a = n.orthogonal().normalized(); b = n.cross(a)
    rings = []
    for rr, hh in ((1.0, -0.4), (0.75, 0.55), (0.3, 0.95)):
        rings.append([c + a * (r * rr * math.cos(2 * pi * j / seg)) + b * (r * rr * math.sin(2 * pi * j / seg)) + n * (h * hh)
                      for j in range(seg)])
    mb.loft(rings, mat=mat, cap1=True, uvconst=uvconst)


# ---------------------------------------------------------------- export / preview
def tri_count(objs=None):
    dg = bpy.context.evaluated_depsgraph_get()
    n = 0
    for o in (objs or bpy.data.objects):
        if o.type == 'MESH':
            me = o.evaluated_get(dg).to_mesh()
            n += sum(len(p.vertices) - 2 for p in me.polygons)
    return n


def bounds(objs=None):
    bpy.context.view_layer.update()
    lo = V((1e9, 1e9, 1e9)); hi = V((-1e9, -1e9, -1e9))
    for o in (objs or bpy.data.objects):
        if o.type == 'MESH':
            for v in o.data.vertices:
                p = o.matrix_world @ v.co
                for i in range(3):
                    lo[i] = min(lo[i], p[i]); hi[i] = max(hi[i], p[i])
    return lo, hi


def export(name):
    bpy.context.view_layer.update()
    lo, hi = bounds()
    print('ASSET', name)
    print('NODES', [o.name for o in bpy.data.objects])
    print('TRIS', tri_count())
    print('SIZE xyz(blender) %.3f %.3f %.3f  lo %s hi %s' % (hi.x - lo.x, hi.y - lo.y, hi.z - lo.z,
                                                           tuple(round(c, 3) for c in lo), tuple(round(c, 3) for c in hi)))
    for o in bpy.data.objects:
        o.select_set(True)
    bpy.ops.export_scene.gltf(filepath=OUT + '/' + name + '.glb', export_format='GLB', export_yup=True,
                              export_apply=True, export_cameras=False, export_lights=False,
                              export_animations=False, use_selection=False)
    print('WROTE', OUT + '/' + name + '.glb', os.path.getsize(OUT + '/' + name + '.glb'))


def preview(name, views=((35, 20), (90, 5)), objs=None, lens=60, pts=None, margin=1.06, sun=(50, 35), hide=()):
    """views: (azimuth deg, elevation deg): camera placed in that direction from the subject.
    az 0 = camera in front (+Y) looking back; az 90 = camera at +X."""
    sc = bpy.context.scene
    sc.render.engine = 'BLENDER_EEVEE'
    sc.render.resolution_x = 1280; sc.render.resolution_y = 720; sc.render.resolution_percentage = 100
    sc.render.image_settings.file_format = 'PNG'
    sc.render.film_transparent = False
    try:
        sc.view_settings.view_transform = 'Standard'
        sc.view_settings.look = 'None'
    except Exception:
        pass
    w = bpy.data.worlds.get('prev_world') or bpy.data.worlds.new('prev_world')
    try:
        w.use_nodes = True
    except Exception:
        pass
    bg = [n for n in w.node_tree.nodes if n.type == 'BACKGROUND'][0]
    bg.inputs[0].default_value = (0.42, 0.55, 0.75, 1); bg.inputs[1].default_value = 0.8
    sc.world = w
    ld = bpy.data.lights.new('prev_sun', 'SUN'); ld.energy = 2.6; ld.angle = math.radians(3)
    lo_ = bpy.data.objects.new('prev_sun', ld); sc.collection.objects.link(lo_)
    lo_.rotation_euler = Euler((math.radians(90 - sun[1]), 0, math.radians(sun[0] + 180)), 'XYZ')
    cd = bpy.data.cameras.new('prev_cam'); cd.lens = lens
    cam = bpy.data.objects.new('prev_cam', cd); sc.collection.objects.link(cam)
    sc.camera = cam
    for h in hide:
        h.hide_render = True
    bpy.context.view_layer.update()
    if pts is None:
        pts = []
        for o in (objs or [o for o in bpy.data.objects if o.type == 'MESH' and not o.hide_render]):
            step = max(1, len(o.data.vertices) // 3000)
            for vi in range(0, len(o.data.vertices), step):
                pts.append(o.matrix_world @ o.data.vertices[vi].co)
    flat = [c for p in pts for c in p]
    lo = V((min(p[0] for p in pts), min(p[1] for p in pts), min(p[2] for p in pts)))
    hi = V((max(p[0] for p in pts), max(p[1] for p in pts), max(p[2] for p in pts)))
    size = (hi - lo).length
    cd.clip_start = max(size * 0.01, 0.0005); cd.clip_end = size * 50
    dg = bpy.context.evaluated_depsgraph_get()
    for i, (az, el) in enumerate(views):
        az_, el_ = math.radians(az), math.radians(el)
        d = V((math.sin(az_) * math.cos(el_), math.cos(az_) * math.cos(el_), math.sin(el_)))
        cam.rotation_euler = d.to_track_quat('Z', 'Y').to_euler()
        bpy.context.view_layer.update()
        loc, _ = cam.camera_fit_coords(dg, flat)
        c = (lo + hi) / 2
        loc = V(loc)
        cam.location = c + (loc - c) * margin
        sc.render.filepath = PREV + '/%s_%d.png' % (name, i + 1)
        bpy.ops.render.render(write_still=True)
    for h in hide:
        h.hide_render = False
    bpy.data.objects.remove(cam); bpy.data.objects.remove(lo_)
    print('PREVIEWS', PREV + '/%s_1.png' % name)
