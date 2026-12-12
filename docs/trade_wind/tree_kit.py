"""Makes the island's tree kit: five species, three variants each (A, B, C), from the trees
`island_tree.py` converted (Poly Haven, CC0), with a triangle budget and a closed crown.

The converted trees spend 24 to 64 triangles on every leaf and most of their bark on twigs a
few millimetres thick, while their crowns cover only a third to a half of the ground under
them. For each species this script:

- *leaves*: makes a leaf of the island trees (a 3 x 7 grid folded along its midrib) 8
  triangles instead of 24, its outline and fold kept; decimates other species' irregular
  leaves in Blender; drops `drop` of them and enlarges the rest about their stems by
  `leaf_scale`, to a tropical leaf's size and a crown that closes;
- *twigs*: rebuilds each tube with two or three rings, and leaves out some of the thinnest;
- *trunks and limbs*: kept as they are;
- *variants*: B and C are the same tree mirrored, twisted, leaning, drawn out or flattened,
  with part of the foliage pruned, so that each reads as a tree of its own and not as a
  rescaled copy;
- *leaf maps*: an atlas of 8 ever darker bands (what `Soup::shade_as_crown` in
  `examples/3d/meshlet_forest.rs` expects), the space between the leaves filled (the sources
  have it black: decimated leaves and coarse levels of detail sampled it), graded to `green`;
- *crown*: the leaf area in each cubic metre of the crown (`.crown`), which the far voxel
  canopies are made from, so that near and far are the same trees.

Writes `assets/trade_wind/kit/<species>_<variant>.glb` and `.crown`, and
`assets/trade_wind/kit/textures/<species>_leaf_{albedo,normal,arm}.png`.

Usage, from the repository's root: python3 docs/trade_wind/tree_kit.py [species ...]
(needs numpy, scipy, Pillow, and Blender in /Applications)"""
import json, os, struct, subprocess, sys, tempfile
import numpy as np
from PIL import Image
from scipy import ndimage
from scipy.sparse import coo_matrix
from scipy.sparse.csgraph import connected_components

ROOT = "assets/trade_wind"
OUT = f"{ROOT}/kit"
BLENDER = "/Applications/Blender.app/Contents/MacOS/Blender"
BANDS = 8

# `green`: the leaves' mean albedo (linear): what a leaf reflects, about twice as much green as
# blue and half again as much as red, so that sunlit crowns come out as bright beside the sky as on
# `targets/target_tahiti_coast.jpg`. `fill`: how light the space between leaves is
# beside them (1 where the geometry follows the leaves; low where it spans a frond's leaflets).
# `leaf_maps`: the species whose leaf photographs to use, if not its own (the three island trees
# share theirs; the third's still has them cut out).
SPECIES = {
    "Tree_Island_01": dict(leaf_maps="Tree_Island_03", leaf_scale=1.5, drop=0.0, leaf_ratio=None, green=(0.060, 0.090, 0.022), fill=1.0),
    "Tree_Island_02": dict(leaf_maps="Tree_Island_03", leaf_scale=1.55, drop=0.0, leaf_ratio=None, green=(0.076, 0.106, 0.024), fill=1.0),
    "Tree_Island_03": dict(leaf_scale=1.5, drop=0.0, leaf_ratio=None, green=(0.051, 0.081, 0.025), fill=1.0),
    "Tree_Jacaranda": dict(leaf_scale=1.3, drop=0.45, leaf_ratio=0.35, green=(0.080, 0.110, 0.030), fill=0.35),
    "Tree_Small_02": dict(leaf_scale=1.45, drop=0.35, leaf_ratio=0.15, green=(0.046, 0.077, 0.028), fill=1.0),
}

# What makes each variant. Lengths are shares of the tree's height (`lean`, `wave`) or factors.
VARIANTS = {
    "A": dict(mirror=False, twist=0.0, lean=0.0, lean_to=0.0, tall=1.0, wide=1.0, uneven=0.0, uneven_to=0.0, wave=0.0, bare=0.0, notch=None),
    "B": dict(mirror=True, twist=0.6, lean=0.07, lean_to=0.9, tall=0.9, wide=1.1, uneven=0.16, uneven_to=2.2, wave=0.03, bare=0.42, notch=None),
    "C": dict(mirror=False, twist=-0.8, lean=0.05, lean_to=3.9, tall=1.14, wide=0.92, uneven=0.2, uneven_to=5.0, wave=0.035, bare=0.0, notch=(1.3, 0.55)),
}


# ---- glTF in and out -------------------------------------------------------------------------

def load(path):
    with open(path, "rb") as f:
        f.read(12)
        length, _ = struct.unpack("<II", f.read(8))
        doc = json.loads(f.read(length))
        length, _ = struct.unpack("<II", f.read(8))
        blob = f.read(length)

    def accessor(i, comps, dtype):
        a = doc["accessors"][i]
        v = doc["bufferViews"][a["bufferView"]]
        off = v.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(blob, dtype, a["count"] * comps, off).reshape(-1, comps)

    parts = {}
    for p in doc["meshes"][0]["primitives"]:
        kind = "leaves" if "lea" in doc["materials"][p["material"]]["name"].lower() else "bark"
        at = p["attributes"]
        parts[kind] = (accessor(at["POSITION"], 3, "<f4").astype(np.float64), accessor(at["TEXCOORD_0"], 2, "<f4").astype(np.float64),
                       accessor(p["indices"], 1, "<u4")[:, 0].reshape(-1, 3).astype(np.int64))
    return parts


def save(path, name, bark, leaves):
    blob, views, accessors = bytearray(), [], []

    def add(arr, target, comp_type, typ):
        while len(blob) % 4:
            blob.append(0)
        data = arr.astype("<f4" if comp_type == 5126 else "<u4").tobytes()
        views.append({"buffer": 0, "byteOffset": len(blob), "byteLength": len(data), "target": target})
        blob.extend(data)
        acc = {"bufferView": len(views) - 1, "componentType": comp_type, "count": int(arr.shape[0]), "type": typ}
        if typ == "VEC3":
            acc["min"], acc["max"] = arr.min(0).tolist(), arr.max(0).tolist()
        accessors.append(acc)
        return len(accessors) - 1

    prims = []
    for i, (p, n, u, t) in enumerate([bark, leaves]):
        prims.append({"attributes": {"POSITION": add(p.astype(np.float32), 34962, 5126, "VEC3"), "NORMAL": add(n.astype(np.float32), 34962, 5126, "VEC3"),
                                     "TEXCOORD_0": add(u.astype(np.float32), 34962, 5126, "VEC2")},
                      "indices": add(t.reshape(-1), 34963, 5125, "SCALAR"), "material": i})
    while len(blob) % 4:
        blob.append(0)
    doc = {"asset": {"version": "2.0", "generator": "tree_kit.py"}, "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0, "name": name}],
           "meshes": [{"name": name, "primitives": prims}],
           "materials": [{"name": f"{name}_bark"}, {"name": f"{name}_leaves", "doubleSided": True}],
           "buffers": [{"byteLength": len(blob)}], "bufferViews": views, "accessors": accessors}
    js = json.dumps(doc).encode()
    js += b" " * (-len(js) % 4)
    with open(path, "wb") as f:
        f.write(struct.pack("<III", 0x46546C67, 2, 28 + len(js) + len(blob)))
        f.write(struct.pack("<II", len(js), 0x4E4F534A)); f.write(js)
        f.write(struct.pack("<II", len(blob), 0x004E4942)); f.write(bytes(blob))


# ---- geometry --------------------------------------------------------------------------------

def weld(p):
    _, inverse = np.unique(np.round(p * 1e5).astype(np.int64), axis=0, return_inverse=True)
    return inverse.ravel()


def pieces(p, t):
    """The separate pieces of a mesh: their number, and the piece of each triangle and vertex."""
    welded = weld(p)
    w = welded[t]
    n = welded.max() + 1
    g = coo_matrix((np.ones(len(t) * 2), (np.r_[w[:, 0], w[:, 1]], np.r_[w[:, 1], w[:, 2]])), shape=(n, n))
    count, label = connected_components(g, directed=False)
    return count, label[w[:, 0]], label[welded]


def areas(p, t):
    return np.linalg.norm(np.cross(p[t[:, 1]] - p[t[:, 0]], p[t[:, 2]] - p[t[:, 0]]), axis=1) / 2


def normals(p, t):
    """Vertex normals, weighted by area, shared by the vertices at one spot."""
    face = np.cross(p[t[:, 1]] - p[t[:, 0]], p[t[:, 2]] - p[t[:, 0]])
    welded = weld(p)
    n = np.zeros((welded.max() + 1, 3))
    for k in range(3):
        np.add.at(n, welded[t[:, k]], face)
    n = n[welded]
    length = np.linalg.norm(n, axis=1, keepdims=True)
    return np.where(length > 1e-12, n / np.maximum(length, 1e-12), [0.0, 1.0, 0.0])


def compact(p, u, t):
    used, inverse = np.unique(t, return_inverse=True)
    return p[used], u[used], inverse.reshape(-1, 3)


def join(parts):
    ps, us, ts, base = [], [], [], 0
    for p, u, t in parts:
        if len(t):
            ps.append(p); us.append(u); ts.append(t + base)
            base += len(p)
    return np.vstack(ps), np.vstack(us), np.vstack(ts)


def decimate(p, u, t, ratio):
    """Blender's collapse decimation, texture coordinates kept."""
    if not len(t):
        return p, u, t
    with tempfile.TemporaryDirectory() as tmp:
        np.savez(f"{tmp}/in.npz", p=p, u=u, t=t)
        script = f'''
import bpy, numpy as np
d = np.load(r"{tmp}/in.npz"); p, u, t = d["p"], d["u"], d["t"]
_, first, inv = np.unique(np.round(p * 1e5).astype(np.int64), axis=0, return_index=True, return_inverse=True)
inv = inv.ravel(); w = inv[t]
keep = (w[:, 0] != w[:, 1]) & (w[:, 1] != w[:, 2]) & (w[:, 2] != w[:, 0]); w = w[keep]; tu = u[t][keep]
_, once = np.unique(np.sort(w, axis=1), axis=0, return_index=True); once.sort(); w = w[once]; tu = tu[once]
me = bpy.data.meshes.new("m"); me.vertices.add(len(first)); me.vertices.foreach_set("co", p[first].astype(np.float32).ravel())
me.loops.add(len(w) * 3); me.loops.foreach_set("vertex_index", w.astype(np.int32).ravel())
me.polygons.add(len(w)); me.polygons.foreach_set("loop_start", np.arange(0, len(w) * 3, 3, dtype=np.int32))
uv = me.uv_layers.new(name="UV"); me.update(calc_edges=True); me.validate()
uv = me.uv_layers[0]
if len(me.loops) == len(w) * 3: uv.data.foreach_set("uv", tu.astype(np.float32).ravel())
else: raise SystemExit("validation changed the mesh")
ob = bpy.data.objects.new("o", me); bpy.context.scene.collection.objects.link(ob)
m = ob.modifiers.new("d", "DECIMATE"); m.ratio = {ratio}; m.use_collapse_triangulate = True
out = ob.evaluated_get(bpy.context.evaluated_depsgraph_get()).to_mesh(); out.calc_loop_triangles()
co = np.zeros(len(out.vertices) * 3, np.float32); out.vertices.foreach_get("co", co)
li = np.zeros(len(out.loops), np.int32); out.loops.foreach_get("vertex_index", li)
uu = np.zeros(len(out.loops) * 2, np.float32); out.uv_layers[0].data.foreach_get("uv", uu)
tl = np.zeros(len(out.loop_triangles) * 3, np.int32); out.loop_triangles.foreach_get("loops", tl)
np.savez(r"{tmp}/out.npz", p=co.reshape(-1, 3)[li[tl]], u=uu.reshape(-1, 2)[tl])
'''
        open(f"{tmp}/d.py", "w").write(script)
        r = subprocess.run([BLENDER, "-b", "--factory-startup", "--python-exit-code", "1", "--python", f"{tmp}/d.py"], capture_output=True, text=True)
        if not os.path.exists(f"{tmp}/out.npz"):
            raise SystemExit("Blender failed:\n" + r.stdout[-2000:] + r.stderr[-2000:])
        d = np.load(f"{tmp}/out.npz")
        p, u = d["p"].astype(np.float64), d["u"].astype(np.float64)
    # Corners at one spot with one texture coordinate are one vertex
    key = np.c_[np.round(p * 1e5), np.round(u * 1e5)].astype(np.int64)
    _, first, inverse = np.unique(key, axis=0, return_index=True, return_inverse=True)
    t = inverse.ravel().reshape(-1, 3)
    good = areas(p[first], t) > 1e-10
    return compact(p[first], u[first], t[good])


# The island trees' leaf: 7 rows along the midrib, left edge, midrib, right edge
LEFT, MID, RIGHT = [4, 6, 0, 2, 8, 10, 12], [16, 17, 14, 15, 18, 19, 20], [5, 7, 1, 3, 9, 11, 13]
LEAF_VERTICES = [MID[0], LEFT[2], MID[2], RIGHT[2], LEFT[4], MID[4], RIGHT[4], MID[6]]
LEAF_TRIANGLES = np.array([[0, 3, 2], [2, 1, 0], [2, 3, 6], [2, 6, 5], [5, 4, 1], [5, 1, 2], [5, 6, 7], [7, 4, 5]])


def make_leaves(p, u, t, spec, rng):
    count, tp, vp = pieces(p, t)
    sizes = np.bincount(vp, minlength=count)
    keep = rng.random(count) >= spec["drop"]
    if spec["leaf_ratio"] is None:
        starts = np.flatnonzero(np.r_[True, np.diff(vp) != 0])
        assert (sizes == 21).all() and len(starts) == count, "not the island trees' leaf grid"
        ids = starts[keep][:, None] + np.array(LEAF_VERTICES)[None]
        q, v = p[ids], u[ids]
        stem = q[:, :1]
        q = stem + (q - stem) * spec["leaf_scale"]
        tri = np.arange(len(ids))[:, None, None] * 8 + LEAF_TRIANGLES[None]
        return q.reshape(-1, 3), v.reshape(-1, 2), tri.reshape(-1, 3)
    # Irregular leaves: enlarged about the end nearest the crown's axis (where the stem is, near
    # enough), then decimated
    used = keep[tp]
    p = p.copy()
    r = np.linalg.norm(p[:, [0, 2]], axis=1)
    order = np.lexsort((r, vp))
    stem = p[order[np.r_[True, np.diff(vp[order]) != 0]]]
    p = stem[vp] + (p - stem[vp]) * spec["leaf_scale"]
    return decimate(*compact(p, u, t[used]), spec["leaf_ratio"])


def thin_tube(p, u, w, t, rings_wanted):
    """A three- to sixteen-sided tube with fewer rings (and three sides), or `None` if the piece
    is not a plain tube. `w`: its welded vertex ids, `t`: its triangles, both local."""
    n = w.max() + 1
    tw = w[t]
    # An end: the tip (no open edge at it), or else the open ring
    edges = np.sort(np.vstack([tw[:, [0, 1]], tw[:, [1, 2]], tw[:, [2, 0]]]), axis=1)
    code, uses = np.unique(edges[:, 0] * n + edges[:, 1], return_counts=True)
    a, b = code // n, code % n
    open_vertices = np.unique(np.r_[a[uses == 1], b[uses == 1]])
    valence = np.bincount(tw.ravel(), minlength=n)
    inner = np.setdiff1d(np.arange(n), open_vertices)
    tips = inner[valence[inner] <= 4] if len(inner) else inner
    neighbours = [[] for _ in range(n)]
    for x, y in zip(a, b):
        neighbours[x].append(y); neighbours[y].append(x)
    if len(tips):
        # the sharpest: the one with the fewest triangles
        levels = [[int(tips[np.argmin(valence[tips])])]]
    else:
        ob = [(x, y) for x, y, k in zip(a, b, uses) if k == 1]
        start = {ob[0][0]} if ob else set()
        grew = True
        while grew:
            grew = False
            for x, y in ob:
                if (x in start) != (y in start):
                    start |= {x, y}; grew = True
        levels = [sorted(start)]
    seen = set(levels[0])
    while True:
        ring = sorted({y for x in levels[-1] for y in neighbours[x]} - seen)
        if not ring:
            break
        seen.update(ring); levels.append(ring)
    tip = levels.pop(0) if len(levels[0]) == 1 else None
    if len(seen) != n or len(levels) < 2 or len({len(r) for r in levels}) != 1 or not 3 <= len(levels[0]) <= 16:
        return None
    first = np.full(n, -1); first[w[::-1]] = np.arange(len(w))[::-1]
    centre = np.array([p[first[r]].mean(0) for r in levels])
    radius = np.array([np.linalg.norm(p[first[r]] - c, axis=1).mean() for r, c in zip(levels, centre)])
    pick = np.unique(np.linspace(0, len(levels) - 1, rings_wanted).round().astype(int))
    q, v, tri, side = [], [], [], None
    for k, i in enumerate(pick):
        ahead = centre[min(i + 1, len(levels) - 1)] - centre[max(i - 1, 0)]
        ahead /= max(np.linalg.norm(ahead), 1e-9)
        # (a frame carried along the twig, so the sides do not twist)
        if side is None:
            side = np.cross(ahead, [0.31, 0.87, 0.38])
        side = side - ahead * side.dot(ahead)
        side /= max(np.linalg.norm(side), 1e-9)
        other = np.cross(ahead, side)
        uv = u[first[levels[i]]]
        for s in range(3):
            angle = s * 2 * np.pi / 3
            q.append(centre[i] + (side * np.cos(angle) + other * np.sin(angle)) * radius[i] * 1.2)
            v.append(uv[(s * len(uv)) // 3])
        if k:
            for s in range(3):
                x, y = (k - 1) * 3 + s, (k - 1) * 3 + (s + 1) % 3
                tri += [[x, y, y + 3], [x, y + 3, x + 3]]
    if tip is not None:
        q.append(p[first[tip[0]]]); v.append(u[first[tip[0]]])
        tri += [[len(q) - 1, (s + 1) % 3, s] for s in range(3)]
    q, v, tri = np.array(q), np.array(v), np.array(tri)
    # Facing out
    mid = q[tri].mean(1)
    near = centre[np.argmin(np.linalg.norm(mid[:, None] - centre[None], axis=2), axis=1)]
    face = np.cross(q[tri[:, 1]] - q[tri[:, 0]], q[tri[:, 2]] - q[tri[:, 0]])
    if ((mid - near) * face).sum() < 0:
        tri = tri[:, ::-1]
    return q, v, tri


def make_bark(p, u, t, spec, rng):
    count, tp, vp = pieces(p, t)
    welded = weld(p)
    area = np.bincount(tp, weights=areas(p, t), minlength=count)
    lo, hi = np.full((count, 3), 1e9), np.full((count, 3), -1e9)
    np.minimum.at(lo, vp, p); np.maximum.at(hi, vp, p)
    length = np.linalg.norm(hi - lo, axis=1)
    thick = area / (np.pi * np.maximum(length, 1e-4))
    vo, to = np.argsort(vp, kind="stable"), np.argsort(tp, kind="stable")
    vs, ts = np.r_[0, np.cumsum(np.bincount(vp, minlength=count))], np.r_[0, np.cumsum(np.bincount(tp, minlength=count))]
    chance = np.where(thick < 0.005, 0.3, np.where(thick < 0.01, 0.55, 1.0))
    draw = rng.random(count)
    out, limbs, odd = [], [], 0
    for i in range(count):
        if draw[i] >= chance[i]:
            continue
        tri = t[to[ts[i]:ts[i + 1]]]
        if thick[i] < 0.03:
            ids = vo[vs[i]:vs[i + 1]]
            local = np.searchsorted(ids, tri)
            _, w = np.unique(welded[ids], return_inverse=True)
            tube = thin_tube(p[ids], u[ids], w.ravel(), local, 2 if length[i] < 0.22 else 3 if length[i] < 0.8 else 5)
            if tube is not None:
                out.append(tube)
                continue
            odd += 1
        limbs.append(tri)
    limbs = compact(p, u, np.vstack(limbs))
    # (twigs that are no plain tubes go with the limbs. Trunks and limbs are kept as they are:
    # their detail costs only near the eye, where the clusters' levels of detail choose it, and
    # Blender's decimation collapsed them across their texture's seams, into blocks of
    # stretched bark)
    out.append(limbs)
    return join(out), odd


# ---- variants --------------------------------------------------------------------------------

def deform(p, v, height, radius):
    q = p.copy()
    up = np.clip(p[:, 1] / height, 0, 1.2)
    if v["mirror"]:
        q[:, 0] = -q[:, 0]
    # Asymmetric and broader or narrower, more so away from the trunk's foot
    grow = np.clip(up * 2.5, 0, 1)
    theta = np.arctan2(q[:, 2], q[:, 0])
    r = np.hypot(q[:, 0], q[:, 2])
    out = np.clip(r / radius, 0, 1)
    k = 1 + grow * (v["wide"] - 1) + grow * out * v["uneven"] * np.cos(theta - v["uneven_to"])
    theta = theta + v["twist"] * up
    q[:, 0], q[:, 2] = r * k * np.cos(theta), r * k * np.sin(theta)
    q[:, 1] = p[:, 1] * (1 + (v["tall"] - 1) * np.clip(up * 2, 0, 1))
    bend = v["lean"] * height * up ** 1.6
    q[:, 0] += bend * np.cos(v["lean_to"]); q[:, 2] += bend * np.sin(v["lean_to"])
    # Limbs wander: slow waves through the crown
    s = 2 * np.pi / (0.45 * height)
    a = v["wave"] * height * grow * out
    q[:, 0] += a * np.sin(s * p[:, 1] + 1.3 * s * p[:, 2] + 0.7)
    q[:, 1] += a * 0.7 * np.sin(s * p[:, 0] + 0.8 * s * p[:, 2] + 2.1)
    q[:, 2] += a * np.sin(s * p[:, 1] - 1.1 * s * p[:, 0] + 4.0)
    return q


def prune(p, t, v, height, radius):
    """The triangles of the pieces that stay: none below the variant's `bare` height (a clear
    bole), and a gap in one side of the crown (`notch`: its direction and half width)."""
    count, tp, _ = pieces(p, t)
    mid = np.zeros((count, 3))
    c = p[t].mean(1)
    for k in range(3):
        mid[:, k] = np.bincount(tp, weights=c[:, k], minlength=count)
    mid /= np.maximum(np.bincount(tp, minlength=count), 1)[:, None]
    r = np.hypot(mid[:, 0], mid[:, 2]) / radius
    keep = mid[:, 1] >= v["bare"] * height + 0.08 * height * np.sin(3 * np.arctan2(mid[:, 2], mid[:, 0]))
    if v["bare"] <= 0:
        keep[:] = True
    if v["notch"]:
        angle = np.angle(np.exp(1j * (np.arctan2(mid[:, 2], mid[:, 0]) - v["notch"][0])))
        keep &= ~((np.abs(angle) < v["notch"][1]) & (r > 0.5) & (mid[:, 1] < 0.75 * height))
    return t[keep[tp]]


def save_crown(path, p, t):
    """Leaf area (m2) in each cubic metre, 32 a unit of a byte: `TWCR`, the grid's size, its
    corner, then x fastest, then z, then y."""
    c, a = p[t].mean(1), areas(p, t)
    lo = np.floor(c.min(0)) - 1
    size = (np.ceil(c.max(0)) + 1 - lo).astype(int)
    i = (c - lo).astype(int)
    grid = np.zeros((size[1], size[2], size[0]))
    np.add.at(grid, (i[:, 1], i[:, 2], i[:, 0]), a)
    with open(path, "wb") as f:
        f.write(b"TWCR" + struct.pack("<3i3f", *size, *lo))
        f.write(np.clip(grid * 32, 0, 255).astype(np.uint8).tobytes())
    return grid


# ---- leaf maps -------------------------------------------------------------------------------

to_linear = lambda c: np.where(c <= 0.04045, c / 12.92, ((c + 0.055) / 1.055) ** 2.4)
to_srgb = lambda c: np.where(c <= 0.0031308, c * 12.92, 1.055 * np.maximum(c, 0) ** (1 / 2.4) - 0.055)


def leaf_maps(name, spec, u, t):
    side, src = 512, f"{ROOT}/pbr/textures/{spec.get('leaf_maps', name)}_leaf"
    maps = {}
    for kind in ("albedo", "normal", "arm"):
        im = Image.open(f"{src}_{kind}.png").convert("RGB")
        if im.width == 8 * im.height:  # (already in bands: the first is the photograph)
            im = im.crop((0, 0, im.width // 8, im.height))
        maps[kind] = np.asarray(im.resize((side, side), Image.LANCZOS)).astype(np.float64) / 255
    albedo = to_linear(maps["albedo"])
    # Which texels leaves use, from their triangles' texture coordinates, and which are leaf
    used = np.zeros((side, side), bool)
    for w in ((1, 0, 0), (0, 1, 0), (0, 0, 1), (1 / 3, 1 / 3, 1 / 3), (0.5, 0.5, 0), (0, 0.5, 0.5), (0.5, 0, 0.5), (0.6, 0.2, 0.2), (0.2, 0.6, 0.2), (0.2, 0.2, 0.6)):
        q = np.einsum("k,tkc->tc", np.array(w), u[t]) % 1.0
        used[np.minimum((q[:, 1] * side).astype(int), side - 1), np.minimum((q[:, 0] * side).astype(int), side - 1)] = True
    light = albedo.sum(2)
    # (no leaf is five times darker than the others: scraps of background)
    leaf = light > max(0.012, 0.2 * np.median(light[light > 0.012]))
    leaf = ndimage.binary_opening(leaf, iterations=1)
    if leaf.mean() > 0.95:
        leaf = ndimage.binary_dilation(used, iterations=2)
    # A little in from the photograph's edge, whose texels are half background
    core = ndimage.binary_erosion(leaf, iterations=1)
    near = ndimage.distance_transform_edt(~core, return_distances=False, return_indices=True)
    filled = albedo[near[0], near[1]]
    # Fresh leaves: no browner than a yellow green
    g = np.maximum(filled[..., 1], 1e-4)
    ratio = filled[..., 0] / g
    filled[..., 0] = g * np.where(ratio > 0.62, 0.62 + 0.18 * np.tanh((ratio - 0.62) / 0.5), ratio)
    mean = filled[core & ndimage.binary_dilation(used, iterations=3)].mean(0)
    filled *= np.array(spec["green"]) / mean
    # (dark leaves lifted and bright ones lowered a little: a crown's leaves are of one age)
    light = filled.mean(2, keepdims=True) / np.mean(spec["green"])
    filled *= np.clip(light, 0.2, 5) ** -0.25
    far = ndimage.distance_transform_edt(~leaf)
    filled *= np.where(far > 0.5, 1 - (1 - spec["fill"]) * np.clip(far / 2.0, 0, 1), 1.0)[..., None]
    normal, arm = maps["normal"][near[0], near[1]], maps["arm"][near[0], near[1]]
    # (a photographed leaf is glossier than a canopy's: some wax, no mirror)
    arm[..., 1] = np.clip(arm[..., 1], 0.5, 0.85)
    arm[..., 2] = 0.0
    srgb = np.clip(to_srgb(filled), 0, 1)
    light = [1.0 - 0.6 * k / (BANDS - 1) for k in range(BANDS)]
    arms = []
    for k in light:
        a = arm.copy(); a[..., 0] = np.clip(a[..., 0], 0.6, 1.0) * (0.25 + 0.75 * k); arms.append(a)
    to8 = lambda a: (np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8)
    out = f"{OUT}/textures/{name}_leaf"
    Image.fromarray(to8(np.concatenate([srgb * k for k in light], axis=1))).save(f"{out}_albedo.png")
    Image.fromarray(to8(np.concatenate([normal] * BANDS, axis=1))).save(f"{out}_normal.png")
    Image.fromarray(to8(np.concatenate(arms, axis=1))).save(f"{out}_arm.png")


# ---- the kit ---------------------------------------------------------------------------------

def main():
    os.makedirs(f"{OUT}/textures", exist_ok=True)
    for index, (name, spec) in enumerate(SPECIES.items()):
        if len(sys.argv) > 1 and name not in sys.argv[1:]:
            continue
        rng = np.random.default_rng(100 + index)
        parts = load(f"{ROOT}/pbr/{name}.glb")
        bp, bu, bt = parts["bark"]
        lp, lu, lt = parts["leaves"]
        before = (len(lt), len(bt))
        leaf_maps(name, spec, lu, lt)
        lp, lu, lt = make_leaves(lp, lu, lt, spec, rng)
        (bp, bu, bt), odd = make_bark(bp, bu, bt, spec, rng)
        height = max(lp[:, 1].max(), bp[:, 1].max())
        radius = np.percentile(np.hypot(lp[:, 0], lp[:, 2]), 98)
        count, tp, _ = pieces(bp, bt)
        lo, hi = np.full((count, 3), 1e9), np.full((count, 3), -1e9)
        np.minimum.at(lo, np.repeat(tp, 3), bp[bt].reshape(-1, 3)); np.maximum.at(hi, np.repeat(tp, 3), bp[bt].reshape(-1, 3))
        twig = np.bincount(tp, weights=areas(bp, bt), minlength=count) / (np.pi * np.maximum(np.linalg.norm(hi - lo, axis=1), 1e-4)) < 0.03
        print(f"{name}: leaves {before[0]} -> {len(lt)} triangles, bark {before[1]} -> {len(bt)} ({odd} odd twigs kept)")
        for letter, v in VARIANTS.items():
            lt2 = prune(lp, lt, v, height, radius)
            bt2 = np.vstack([bt[~twig[tp]], prune(bp, bt[twig[tp]], v, height, radius)])
            sides = []
            for p, u, t in ((bp, bu, bt2), (lp, lu, lt2)):
                p, u, t = compact(p, u, t)
                q = deform(p, v, height, radius)
                if v["mirror"]:
                    t = t[:, ::-1]
                sides.append((q, normals(q, t), u, t))
            save(f"{OUT}/{name}_{letter}.glb", name, *sides)
            lq, _, _, ltq = sides[1]
            grid = save_crown(f"{OUT}/{name}_{letter}.crown", lq, ltq)
            column = grid.sum(0)
            foot = column > 0.05
            print(f"  {letter}: {lq[:, 1].max():.1f} m tall, leaves {len(ltq)}, bark {len(sides[0][3])}, leaf area {areas(lq, ltq).sum():.0f} m2 over {foot.sum()} m2 = {areas(lq, ltq).sum() / foot.sum():.1f}, "
                  f"covers {100 * (1 - np.exp(-0.5 * column[foot])).mean():.0f} % from above")


main()
