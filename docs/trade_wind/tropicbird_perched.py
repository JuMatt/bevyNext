"""The tropicbird at rest on a perch: one clean skin, standing, its head able to turn.

The flight model is a sheet with its wings spread; folded by its shape keys it is a stack of paper, seen
edge on from behind, its neck stretched out and its feet trailing. She begins and ends every chapter on a
perch with the eye a metre away. So, from the folded shape (`tropicbird_ground.py`):

1. the skin: body, wings and tail as one solid, the gaps between the folded feathers and the flank closed,
   and one smooth mesh over it (marching cubes);
2. the pose: the body tipped up, the neck rising from it and the head level, the tail let down; short legs
   under her, their webbed feet flat on the perch;
3. the colours: the flight model's own texture, read at the nearest point of its skin, on a new unwrap;
4. shape keys: `Alight` (the neck and the body as the flight model has them when its wings have just
   folded: what she settles from), `Left` and `Right` (the head turned), `Down` (looking down), `Breath`.

Usage, from the repository's root (a minute):
  Blender -b --factory-startup --python docs/trade_wind/tropicbird_perched.py -- [preview_dir]
Blender dumps the folded mesh, calls this file again with the system's Python (numpy, scipy, skimage, numba, PIL) for
1 to 3, and packs the result as assets/trade_wind/bird/tropicbird_perched.glb."""
import sys, os, subprocess, math
import numpy as np

SRC = "assets/trade_wind/bird/tropicbird_ground.glb"
OUT = "assets/trade_wind/bird/tropicbird_perched.glb"
WORK = os.environ.get("BIRD_WORK", "/tmp/tropicbird_perched")
PYTHON = os.environ.get("BIRD_PYTHON", "python3")

# ---------------------------------------------------------------- the pose (metres, radians)
# The bird's own frame: x right, y towards the beak, z up, the origin at the body's centre
PITCH = math.radians(27.0)  # the whole bird, tipped up
NECK = (0.045, 0.100)  # where along her the neck bends up,
HEAD = (0.104, 0.146)  # and where it bends back down to the head
UP = math.radians(40.0)
LEVEL = math.radians(-63.0)
TAIL = (-0.085, -0.17)  # the tail let down a little
DROOP = math.radians(8.0)
# The feet: how far forward of the body's centre they stand, and how high the belly is over them
FEET = (-0.012, 0.018)


def smooth(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1)
    return t * t * (3 - 2 * t)


def bend(s, yaw=0.0, down=0.0, alight=0.0):
    """The way the bird's middle line turns up at `s` along it, radians."""
    k = 1.0 - alight
    return k * (UP * smooth(*NECK, s) + (LEVEL + (-down)) * smooth(*HEAD, s)) + k * DROOP * smooth(TAIL[0], TAIL[1], s)


def middle(yaw, down, alight):
    """The middle line, posed: places along it and how it is turned, from the body's centre both ways."""
    s = np.linspace(-0.62, 0.26, 4401)
    a = bend(s, yaw, down, alight)
    ds = s[1] - s[0]
    y = np.cumsum(np.cos(a)) * ds; z = np.cumsum(np.sin(a)) * ds
    o = np.searchsorted(s, 0.0)
    return s, y - y[o], z - z[o], a


def pose(v, yaw=0.0, down=0.0, alight=0.0, breath=0.0, pitch=None):
    """The vertices `v` of the stretched bird, posed."""
    s, cy, cz, a = middle(yaw, down, alight)
    t = v[:, 1]
    yy = np.interp(t, s, cy); zz = np.interp(t, s, cz); ang = np.interp(t, s, a)
    # (the middle line of the neck and the head lies a little over the body's)
    lift = 0.012 * smooth(0.02, 0.10, t)
    off = v[:, 2] - lift
    x = v[:, 0].copy()
    if breath:
        chest = np.exp(-((t - 0.01) / 0.055) ** 2)
        x = x * (1 + 0.05 * breath * chest); off = off * (1 + 0.06 * breath * chest)
    y = yy - np.sin(ang) * off; z = zz + lift * np.cos(ang) + np.cos(ang) * off
    # The whole of it tipped up, about the hips
    p = PITCH * (1 - alight) + math.radians(17.0) * alight if pitch is None else pitch
    out = np.stack([x, y * np.cos(p) - z * np.sin(p), y * np.sin(p) + z * np.cos(p)], 1)
    if yaw:
        # The head turned: about the upright through the neck, more and more along it
        root = neck_root(alight, p)
        w = smooth(0.055, 0.125, t) * yaw
        dx, dy = out[:, 0] - root[0], out[:, 1] - root[1]
        out[:, 0] = root[0] + dx * np.cos(w) - dy * np.sin(w)
        out[:, 1] = root[1] + dx * np.sin(w) + dy * np.cos(w)
    return out


def neck_root(alight, p):
    s, cy, cz, _ = middle(0, 0, alight)
    y, z = np.interp(0.098, s, cy), np.interp(0.098, s, cz)
    return np.array([0.0, y * math.cos(p) - z * math.sin(p), y * math.sin(p) + z * math.cos(p)])


# ---------------------------------------------------------------- 1. the skin
def tucked(P):
    """The folded wings drawn in against the flanks, their tips together over the tail (the fold's shape
    keys hold them off the body, which no bird at rest does)."""
    x, y, z = P[:, 0], P[:, 1], P[:, 2]
    side = np.sign(x); out = np.abs(x)
    # Half the body's width along it, and what stands beyond that taken in
    half = np.interp(y, [-0.30, -0.20, -0.14, -0.08, -0.02, 0.04, 0.08, 0.12], [0.006, 0.013, 0.024, 0.039, 0.050, 0.052, 0.046, 0.034])
    wing = smooth(0.10, 0.07, y)
    inner = np.minimum(out, half)
    new = inner + (out - inner) * (1 - 0.72 * wing)
    # (and down on the back's own curve: the wrists stood up like shoulders)
    high = smooth(0.030, 0.062, out) * smooth(-0.10, -0.02, y) * wing
    z = z - 0.012 * high
    new = side * new
    # The bill: the flight model's is half as long again as a tropicbird's, and stout
    from scipy.ndimage import gaussian_filter1d
    edges = np.arange(0.13, 0.2061, 0.002); at = (edges[1:] + edges[:-1]) / 2
    mid = np.array([np.median(z[(y > a) & (y < b)]) if ((y > a) & (y < b)).sum() > 3 else np.nan for a, b in zip(edges, edges[1:])])
    mid = np.interp(at, at[~np.isnan(mid)], mid[~np.isnan(mid)]); mid = gaussian_filter1d(mid, 2)
    axis = np.interp(y, at, mid); w = smooth(0.139, 0.152, y)
    z = axis + (z - axis) * (1 - 0.22 * w); new = new * (1 - 0.22 * w)
    y = np.where(y > 0.140, 0.140 + (y - 0.140) * 0.76, y)
    return np.stack([new, y, z], 1)


# Her eyes: where they are on the stretched bird (x either side), and how large
EYE, EYE_SIZE = (0.0132, 0.1205, 0.0420), 0.0037


def eyes():
    """Two small balls, half in the head."""
    n, m = 14, 8
    ball = [[0, 0, 1]] + [[math.sin(math.pi * i / m) * math.cos(math.tau * j / n), math.sin(math.pi * i / m) * math.sin(math.tau * j / n), math.cos(math.pi * i / m)] for i in range(1, m) for j in range(n)] + [[0, 0, -1]]
    f = [[0, 1 + j, 1 + (j + 1) % n] for j in range(n)]
    for i in range(m - 2):
        for j in range(n):
            a, b, c, d = 1 + i * n + j, 1 + i * n + (j + 1) % n, 1 + (i + 1) * n + j, 1 + (i + 1) * n + (j + 1) % n
            f += [[a, c, b], [b, c, d]]
    last = len(ball) - 1
    f += [[last, 1 + (m - 2) * n + (j + 1) % n, 1 + (m - 2) * n + j] for j in range(n)]
    ball, f = np.array(ball) * EYE_SIZE, np.array(f)
    return np.vstack([ball + np.array([s * EYE[0], EYE[1], EYE[2]]) for s in (-1, 1)]), np.vstack([f, f + len(ball)])


def skin():
    from scipy import ndimage
    from skimage import measure
    d = np.load(f"{WORK}/bird.npz")
    P, tri = tucked(d["fold"].astype(np.float64)), d["tri"]
    h = 0.0015
    lo = P.min(0) - 0.016; hi = P.max(0) + 0.016
    n = np.ceil((hi - lo) / h).astype(int)
    # The sheets' surface, as points closer than half a voxel
    a, b, c = P[tri[:, 0]], P[tri[:, 1]], P[tri[:, 2]]
    longest = np.max([np.linalg.norm(a - b, axis=1), np.linalg.norm(b - c, axis=1), np.linalg.norm(c - a, axis=1)], 0)
    k = np.clip(np.ceil(longest / (h * 0.45)).astype(int), 1, 60)
    pts = []
    for m in np.unique(k):
        i = k == m
        u, v = np.meshgrid(np.arange(m + 1) / m, np.arange(m + 1) / m); keep = u + v <= 1 + 1e-9; u, v = u[keep], v[keep]
        pts.append((a[i][:, None] * (1 - u - v)[None, :, None] + b[i][:, None] * u[None, :, None] + c[i][:, None] * v[None, :, None]).reshape(-1, 3))
    pts = np.vstack(pts)
    shell = np.zeros(n, bool)
    q = ((pts - lo) / h).astype(int); shell[q[:, 0], q[:, 1], q[:, 2]] = True
    # Solid: the shell made tight and filled; then what lies between the wings and the flanks closed
    tight = ndimage.binary_dilation(shell, iterations=2)
    full = ndimage.binary_fill_holes(tight)
    for ax in range(3):  # (a hole under the breast leaves a body open: filled slice by slice too)
        for i in range(n[ax]):
            sl = [slice(None)] * 3; sl[ax] = i
            full[tuple(sl)] |= ndimage.binary_fill_holes(tight[tuple(sl)])
    full = ndimage.binary_erosion(full, iterations=2) | shell
    yy = (np.arange(n[1]) + 0.5) * h + lo[1]
    out = ndimage.distance_transform_edt(~full) * h
    r = 0.0085 * smooth(-0.19, -0.12, yy)[None, :, None] + 1e-6  # closed within this much: the wings to the body; not the tail's feathers to each other
    grown = out < r
    back = ndimage.distance_transform_edt(grown) * h
    closed = (back > r) | full
    sdf = (ndimage.distance_transform_edt(~closed) - ndimage.distance_transform_edt(closed)) * h
    # The thinnest things (the streamers) at least three millimetres
    thin = ndimage.distance_transform_edt(~shell) * h - 0.0016
    sdf = np.minimum(sdf, thin)
    # The breast and the belly: an egg, whatever hangs there (the flight model has shards under it)
    xx, zz = (np.arange(n[0]) + 0.5) * h + lo[0], (np.arange(n[2]) + 0.5) * h + lo[2]
    ry, yc = np.where(yy > -0.005, 0.098, 0.135), -0.005
    e = np.sqrt((xx[:, None, None] / 0.049) ** 2 + ((yy - yc) / ry)[None, :, None] ** 2 + ((zz + 0.006) / 0.053)[None, None, :] ** 2)
    egg = (e - 1) * 0.049
    k = 0.012
    m = np.clip(0.5 + 0.5 * (egg - sdf) / k, 0, 1)
    sdf = egg * (1 - m) + sdf * m - k * m * (1 - m)
    # (and nothing lower than the egg there)
    under = smooth(0.0, -0.02, zz)[None, None, :] * (smooth(-0.14, -0.10, yy) * smooth(0.095, 0.06, yy))[None, :, None]
    sdf = sdf * (1 - under) + np.maximum(sdf, egg - 0.002) * under
    soft = ndimage.gaussian_filter(sdf, 2.4)
    fine = ndimage.gaussian_filter(sdf, 0.9)
    w = smooth(0.10, 0.125, yy)[None, :, None]  # the head and the bill keep their edges
    t = 1 - smooth(-0.21, -0.17, yy)[None, :, None]
    keep = np.maximum(w, t)
    field = soft * (1 - keep) + fine * keep
    verts, faces, _, _ = measure.marching_cubes(field.astype(np.float32), 0.0, spacing=(h, h, h), step_size=2)
    verts = verts + lo + h * 0.5
    # (one piece)
    from scipy.sparse import coo_matrix
    from scipy.sparse.csgraph import connected_components
    e = np.vstack([faces[:, [0, 1]], faces[:, [1, 2]]])
    _, lab = connected_components(coo_matrix((np.ones(len(e)), (e[:, 0], e[:, 1])), shape=(len(verts),) * 2), directed=False)
    big = np.bincount(lab).argmax(); ok = lab == big
    remap = np.cumsum(ok) - 1
    faces = remap[faces[ok[faces].all(1)]]; verts = verts[ok]
    np.savez(f"{WORK}/skin.npz", v=verts, f=faces[:, ::-1])
    print(f"the skin: {len(verts)} vertices, {len(faces)} triangles")


# ---------------------------------------------------------------- 3. the colours
def colours(size=2048):
    import numba as nb
    from scipy.spatial import cKDTree
    from PIL import Image
    d = np.load(f"{WORK}/bird.npz"); s = np.load(f"{WORK}/unwrapped.npz")
    P, tri, uv = tucked(d["fold"].astype(np.float64)), d["tri"], d["uv"]
    v, f, t = s["v0"], s["f"], s["uv"]  # (the stretched skin; the corners' places on the new sheet)
    tex = np.asarray(Image.open(f"{WORK}/bird_Image_0.png").convert("RGB")).astype(np.float32) / 255

    # The old skin as points with their places on the old sheet, and which way it faces
    rng = np.random.default_rng(1)
    a, b, c = P[tri[:, 0]], P[tri[:, 1]], P[tri[:, 2]]
    nrm = np.cross(b - a, c - a); area = np.linalg.norm(nrm, axis=1) / 2
    pick = rng.choice(len(tri), 2_500_000, p=area / area.sum())
    r1, r2 = np.sqrt(rng.random(len(pick))), rng.random(len(pick))
    w0, w1, w2 = (1 - r1)[:, None], (r1 * (1 - r2))[:, None], (r1 * r2)[:, None]
    q = a[pick] * w0 + b[pick] * w1 + c[pick] * w2
    quv = uv[pick, 0] * w0 + uv[pick, 1] * w1 + uv[pick, 2] * w2
    H, W = tex.shape[:2]
    x = np.clip((quv[:, 0] % 1) * W - 0.5, 0, W - 1.001); y = np.clip((1 - quv[:, 1] % 1) * H - 0.5, 0, H - 1.001)
    i, j = x.astype(int), y.astype(int); fx, fy = (x - i)[:, None], (y - j)[:, None]
    col = (tex[j, i] * (1 - fx) + tex[j, i + 1] * fx) * (1 - fy) + (tex[j + 1, i] * (1 - fx) + tex[j + 1, i + 1] * fx) * fy

    @nb.njit
    def raster(size, t, v, f, out, hit):
        for k in range(len(f)):
            ax, ay = t[k, 0, 0] * size, (1 - t[k, 0, 1]) * size; bx, by = t[k, 1, 0] * size, (1 - t[k, 1, 1]) * size; cx, cy = t[k, 2, 0] * size, (1 - t[k, 2, 1]) * size
            det = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy)
            if abs(det) < 1e-12:
                continue
            for yy in range(max(int(min(ay, by, cy)) - 2, 0), min(int(max(ay, by, cy)) + 3, size)):
                for xx in range(max(int(min(ax, bx, cx)) - 2, 0), min(int(max(ax, bx, cx)) + 3, size)):
                    l0 = ((by - cy) * (xx + 0.5 - cx) + (cx - bx) * (yy + 0.5 - cy)) / det
                    l1 = ((cy - ay) * (xx + 0.5 - cx) + (ax - cx) * (yy + 0.5 - cy)) / det
                    l2 = 1 - l0 - l1
                    m = min(l0, l1, l2)
                    if m > hit[yy, xx] and m > -0.6:
                        hit[yy, xx] = m
                        l0, l1, l2 = max(l0, 0.0), max(l1, 0.0), max(l2, 0.0); n = l0 + l1 + l2
                        for d in range(3):
                            out[yy, xx, d] = (v[f[k, 0], d] * l0 + v[f[k, 1], d] * l1 + v[f[k, 2], d] * l2) / n

    place = np.zeros((size, size, 3)); hit = np.full((size, size), -9.0)
    raster(size, t.astype(np.float64), v.astype(np.float64), f.astype(np.int64), place, hit)
    on = hit > -0.6
    tree = cKDTree(q)
    dist, near = tree.query(place[on], k=6, workers=-1)
    w = 1 / (dist + 2e-4) ** 2; w /= w.sum(1, keepdims=True)
    got = (col[near] * w[..., None]).sum(1)
    # (under the wings the old skin was never painted: pale grey patches and dark seams; the plumage there is
    # white like the rest: what is neither the black of its marks nor the yellow of its bill is made whiter)
    lum = got.mean(1, keepdims=True); sat = got.max(1, keepdims=True) - got.min(1, keepdims=True)
    plain = smooth(0.42, 0.62, lum) * (1 - smooth(0.12, 0.25, sat))
    white = np.array([0.93, 0.925, 0.915])
    got = got * (1 - 0.65 * plain) + white * (0.65 * plain)
    sheet = np.zeros((size, size, 3)); sheet[on] = got
    # Feathers: scales on the breast and back, long vanes along the folded wing and tail; only just there
    from scipy import ndimage
    p3 = place
    yb = p3[..., 1]
    wave = np.sin(p3[..., 0] * 520 + 9 * np.sin(yb * 60)) * 0.5 + 0.5
    vane = smooth(0.80, 1.0, wave) * smooth(-0.02, -0.08, yb) * 0.05
    cells = ndimage.gaussian_filter(np.random.default_rng(5).standard_normal((size, size)), 2.2); cells /= cells.std()
    sheet *= (1 - vane - 0.012 * np.clip(cells, -2, 2))[..., None]
    grow = ndimage.distance_transform_edt(~on, return_indices=True)[1]
    sheet = sheet[grow[0], grow[1]]
    Image.fromarray((np.clip(sheet, 0, 1) * 255 + 0.5).astype(np.uint8)).save(f"{WORK}/perched.png")
    print(f"the colours: {on.mean() * 100:.0f} % of the sheet used")


if __name__ == "__main__" and "bpy" not in sys.modules and len(sys.argv) > 1 and sys.argv[1] in ("skin", "colours"):
    {"skin": skin, "colours": colours}[sys.argv[1]]()
    sys.exit()

# ---------------------------------------------------------------- in Blender
import bpy, bmesh
from mathutils import Vector

os.makedirs(WORK, exist_ok=True)
preview = sys.argv[sys.argv.index("--") + 1] if "--" in sys.argv and len(sys.argv) > sys.argv.index("--") + 1 else None


def call(step):
    env = {k: v for k, v in os.environ.items() if not k.startswith("PYTHON")}
    subprocess.run([PYTHON, os.path.abspath(__file__), step], check=True, env={**env, "BIRD_WORK": WORK})


bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=SRC)
body = max((o for o in bpy.data.objects if o.type == "MESH"), key=lambda o: len(o.data.vertices))
M = np.array(body.matrix_world)
fold = np.array([c for k in body.data.shape_keys.key_blocks[-1].data for c in k.co]).reshape(-1, 3) @ M[:3, :3].T + M[:3, 3]
body.data.calc_loop_triangles()
tri = np.array([t.vertices[:] for t in body.data.loop_triangles]); loops = np.array([t.loops[:] for t in body.data.loop_triangles])
uv = np.array([c for l in body.data.uv_layers[0].data for c in l.uv]).reshape(-1, 2)
np.savez(f"{WORK}/bird.npz", fold=fold, tri=tri, uv=uv[loops])
for im in bpy.data.images:
    if im.size[0]:
        im.filepath_raw = f"{WORK}/bird_{im.name}.png"; im.file_format = "PNG"; im.save()
call("skin")
bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
s = np.load(f"{WORK}/skin.npz")
v0, faces = s["v"], s["f"]
plumage = len(faces)
ball, sides = eyes()
faces = np.vstack([faces, sides + len(v0)]); v0 = np.vstack([v0, ball])


def stood(**how):
    """The skin posed, the perch's top at the origin, in Blender's axes."""
    p = pose(v0, **how)
    base = pose(v0)
    belly = base[(np.abs(base[:, 0]) < 0.03) & (np.abs(base[:, 1] - FEET[0]) < 0.02), 2].min()
    return p - np.array([0.0, FEET[0], belly - FEET[1]])


me = bpy.data.meshes.new("Perched")
me.from_pydata(stood().tolist(), [], faces.tolist())
ob = bpy.data.objects.new("Perched", me); scene.collection.objects.link(ob)
bpy.context.view_layer.objects.active = ob; ob.select_set(True)
bpy.ops.object.mode_set(mode="EDIT"); bpy.ops.mesh.select_all(action="SELECT"); bpy.ops.mesh.normals_make_consistent(inside=False)
bpy.ops.uv.smart_project(angle_limit=math.radians(62), island_margin=0.004); bpy.ops.object.mode_set(mode="OBJECT")
for p in me.polygons:
    p.use_smooth = True
f2 = np.array([p.vertices[:] for p in me.polygons]); uv2 = np.array([c for l in me.uv_layers[0].data for c in l.uv]).reshape(-1, 2)[np.array([p.loop_indices[:] for p in me.polygons])]
np.savez(f"{WORK}/unwrapped.npz", v0=v0, f=f2, uv=uv2)
call("colours")
ob.shape_key_add(name="Basis")
A = math.radians(48)
for name, how in (("Alight", dict(alight=1.0)), ("Left", dict(yaw=A)), ("Right", dict(yaw=-A)), ("Down", dict(down=math.radians(38))), ("Breath", dict(breath=1.0))):
    key = ob.shape_key_add(name=name); key.value = 0.0
    key.data.foreach_set("co", stood(**how).astype(np.float32).ravel())
m = bpy.data.materials.new("Plumage"); m.use_nodes = True
bsdf = m.node_tree.nodes["Principled BSDF"]
tex = m.node_tree.nodes.new("ShaderNodeTexImage"); tex.image = bpy.data.images.load(f"{WORK}/perched.png")
m.node_tree.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
bsdf.inputs["Roughness"].default_value = 0.62
me.materials.append(m)
eye = bpy.data.materials.new("Eye"); eye.use_nodes = True
eye.node_tree.nodes["Principled BSDF"].inputs["Base Color"].default_value = (0.012, 0.008, 0.006, 1); eye.node_tree.nodes["Principled BSDF"].inputs["Roughness"].default_value = 0.08
me.materials.append(eye)
for p in me.polygons:
    p.material_index = 1 if p.index >= plumage else 0


def material(name, colour, rough):
    k = bpy.data.materials.new(name); k.use_nodes = True
    b = k.node_tree.nodes["Principled BSDF"]; b.inputs["Base Color"].default_value = (*colour, 1); b.inputs["Roughness"].default_value = rough
    return k


# The legs: a tropicbird's are short, pale, with black webs; they come out of the belly's feathers, and
# stand a little apart, the feet flat on the perch
skinm, web = material("LegSkin", (0.42, 0.47, 0.53), 0.5), material("LegWeb", (0.015, 0.015, 0.018), 0.45)
bm = bmesh.new()


def tube(points, radii, mat, n=8):
    rings = []
    for i, (p, r) in enumerate(zip(points, radii)):
        d = (points[min(i + 1, len(points) - 1)] - points[max(i - 1, 0)]).normalized()
        a = d.cross(Vector((1, 0, 0))); a = a.normalized() if a.length > 0.1 else d.cross(Vector((0, 1, 0))).normalized()
        b = d.cross(a)
        rings.append([bm.verts.new(p + (a * math.cos(k / n * math.tau) + b * math.sin(k / n * math.tau)) * r) for k in range(n)])
    for r0, r1 in zip(rings, rings[1:]):
        for k in range(n):
            f = bm.faces.new((r0[k], r0[(k + 1) % n], r1[(k + 1) % n], r1[k])); f.material_index = mat; f.smooth = True
    for ring in (rings[0], rings[-1]):
        f = bm.faces.new(ring); f.material_index = mat


for side in (-1, 1):
    hip = Vector((0.017 * side, -0.016, 0.040)); ankle = Vector((0.019 * side, -0.012, 0.0045))
    tube([hip, Vector((0.018 * side, -0.016, 0.02)), ankle], [0.0052, 0.0036, 0.0032], 0)
    ends = []
    for deg, length in ((-30 * side, 0.031), (0, 0.037), (27 * side, 0.033)):
        d = Vector((math.sin(math.radians(deg + 10 * side)), math.cos(math.radians(deg + 10 * side)), 0))
        mid, end = ankle + d * length * 0.5, ankle + d * length
        tube([ankle, mid + Vector((0, 0, 0.0015)), end - Vector((0, 0, 0.003))], [0.0026, 0.0021, 0.0011], 1)
        ends.append(end)
    hub = bm.verts.new(ankle + Vector((0, 0.004, -0.001)))
    ends.sort(key=lambda e: e.x)
    for a, b in zip(ends, ends[1:]):
        rim = [a - Vector((0, 0, 0.0025)), (a + b) / 2 * 0.5 + (ankle + (a + b - ankle * 2) / 2 * 0.86) * 0.5 - Vector((0, 0, 0.0022)), b - Vector((0, 0, 0.0025))]
        row = [bm.verts.new(p) for p in rim]
        for p, q in zip(row, row[1:]):
            f = bm.faces.new((hub, p, q)); f.material_index = 1; f.smooth = True
lm = bpy.data.meshes.new("PerchedLegs"); bm.to_mesh(lm); bm.free()
lm.materials.append(skinm); lm.materials.append(web)
for k in lm.materials:
    k.use_backface_culling = False
legs = bpy.data.objects.new("PerchedLegs", lm); scene.collection.objects.link(legs)

if preview:
    os.makedirs(preview, exist_ok=True)
    scene.render.engine = "BLENDER_EEVEE" if "BLENDER_EEVEE" in {i.identifier for i in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items} else "BLENDER_EEVEE_NEXT"
    scene.render.resolution_x, scene.render.resolution_y = 900, 700
    world = bpy.data.worlds.new("w"); scene.world = world; world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.35, 0.5, 0.75, 1); world.node_tree.nodes["Background"].inputs[1].default_value = 0.55
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN")); sun.data.energy = 2.6; sun.rotation_euler = (0.75, 0.15, 0.9); scene.collection.objects.link(sun)
    bpy.ops.mesh.primitive_cylinder_add(radius=0.07, depth=0.3, location=(0, -0.0, -0.15)); bpy.context.object.data.materials.append(material("pole", (0.25, 0.15, 0.08), 0.8))
    cam = bpy.data.objects.new("cam", bpy.data.cameras.new("cam")); scene.collection.objects.link(cam); scene.camera = cam; cam.data.lens = 55
    target = Vector((0, -0.04, 0.09))
    views = {"side": (1.1, -0.04, 0.15), "back": (0.12, -1.1, 0.35), "three": (0.75, 0.75, 0.28), "face": (0.42, 0.30, 0.22), "above": (0.45, -0.75, 0.75), "front": (0.1, 1.0, 0.15)}

    def shot(name, view, **keys):
        for k in ob.data.shape_keys.key_blocks[1:]:
            k.value = keys.get(k.name, 0.0)
        cam.location = Vector(views[view]); look = Vector((0, 0.07, 0.165)) if view == "face" else target
        cam.rotation_euler = (look - cam.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = f"{preview}/{name}.png"; bpy.ops.render.render(write_still=True)

    for view in views:
        shot(view, view)
    shot("alight", "side", Alight=1.0); shot("left", "three", Left=1.0); shot("down", "side", Down=1.0)
    for k in ob.data.shape_keys.key_blocks[1:]:
        k.value = 0.0
    for o in (cam, sun, bpy.data.objects["Cylinder"]):
        bpy.data.objects.remove(o)

bpy.ops.object.select_all(action="DESELECT"); ob.select_set(True); legs.select_set(True)
bpy.ops.export_scene.gltf(filepath=OUT, export_format="GLB", use_selection=True, export_morph=True, export_morph_normal=True, export_yup=True, export_animations=False)
print("WROTE", OUT, os.path.getsize(OUT) // 1024, "KB")
