"""A dead tree standing over the forest: where she roosts, and the flock about her.

The roosts of the story (Maiao at dusk, the bay of Opunohu, over the camp) were places in the air at the
height of the canopy. Birds that come in to a forest from the sea take the bare top of a dead tree, which
stands clear and has nothing to foul their wings. This is one: silver wood, its bark gone but for rags,
its top broken, long level limbs; the lowest of them some way up, over the crowns about it.

The seats (the perch first) are written beside the model, `snag.seats`: a line each, x y z of the top of
the branch and the two parts (x z) of the way a bird on it faces, in the model's glTF frame.

Usage, from the repository's root (half a minute):
  Blender -b --factory-startup --python docs/trade_wind/snag.py -- [preview_dir]
Writes assets/trade_wind/journey/snag.glb."""
import bpy, math, os, random, sys
import numpy as np
from mathutils import Vector as V, noise

OUT = "assets/trade_wind/journey"
TOP = 24.0  # metres to the perch
rnd = random.Random(11)
pi = math.pi


# ---------------------------------------------------------------- the wood: a tile, u round the limb, v along it
def vnoise(n, cx, cy, rng):
    g = rng.random((cy, cx))
    y = np.arange(n) / n * cy; x = np.arange(n) / n * cx
    y0 = y.astype(int); x0 = x.astype(int); fy = y - y0; fx = x - x0
    fy = (fy * fy * (3 - 2 * fy))[:, None]; fx = (fx * fx * (3 - 2 * fx))[None, :]
    y1 = (y0 + 1) % cy; x1 = (x0 + 1) % cx
    return (g[np.ix_(y0, x0)] * (1 - fx) + g[np.ix_(y0, x1)] * fx) * (1 - fy) + (g[np.ix_(y1, x0)] * (1 - fx) + g[np.ix_(y1, x1)] * fx) * fy


def fbm(n, cx, cy, octaves, seed):
    rng = np.random.default_rng(seed); out = 0; total = 0; a = 1
    for k in range(octaves):
        out = out + a * vnoise(n, min(cx << k, n), min(cy << k, n), rng); total += a; a *= 0.5
    return out / total


def step(a, b, x):
    t = np.clip((x - a) / (b - a), 0, 1); return t * t * (3 - 2 * t)


def wood(n=1024):
    """Colour, height and roughness. The grain runs with v, a little wavy, parted by drying cracks."""
    rng = np.random.default_rng(5)
    u, v = np.meshgrid(np.arange(n) / n, np.arange(n) / n)
    bend = (fbm(n, 2, 3, 4, 1) - 0.5) * 0.09
    col = ((u + bend) % 1.0 * n).astype(int) % n
    fine = fbm(n, 190, 3, 2, 2)[np.arange(n)[:, None], col]
    broad = fbm(n, 26, 2, 5, 3)[np.arange(n)[:, None], col]
    crack = fbm(n, 60, 5, 3, 4)[np.arange(n)[:, None], col]
    cracks = step(0.635, 0.70, crack)
    height = 0.45 * broad + 0.45 * fine + 0.2 * fbm(n, 5, 4, 4, 6)
    height = height - 0.6 * cracks
    tone = 0.5 * step(0.25, 0.75, broad) + 0.5 * step(0.2, 0.8, fine)
    pale, grey, dark = np.array([0.565, 0.55, 0.515]), np.array([0.27, 0.258, 0.24]), np.array([0.06, 0.054, 0.048])
    c = grey + (pale - grey) * tone[..., None]
    # (rain runs black down it here and there, and where bark still holds it is brown)
    stain = step(0.50, 0.72, fbm(n, 7, 2, 4, 7))
    c = c * (1 - 0.55 * stain[..., None])
    rag = step(0.60, 0.64, fbm(n, 3, 2, 5, 8) + 0.06 * fine)
    plates = fbm(n, 24, 10, 4, 9)
    c = c + (np.array([0.20, 0.15, 0.11]) * (0.35 + 1.3 * step(0.3, 0.7, plates))[..., None] - c) * rag[..., None]
    height = height + 0.7 * rag * (0.5 + 0.9 * step(0.35, 0.65, plates))
    c = c + (dark - c) * (cracks * 0.9)[..., None]
    # (lichen: pale grey-green crusts, small and ragged, thick in some places and none in others)
    crust = step(0.60, 0.625, fbm(n, 30, 30, 5, 10) + 0.10 * (fbm(n, 130, 130, 2, 11) - 0.5)) * step(0.45, 0.6, fbm(n, 4, 4, 3, 13))
    c = c + (np.array([0.46, 0.50, 0.42]) * (0.6 + 0.8 * fbm(n, 110, 110, 2, 12))[..., None] - c) * (crust * 0.85)[..., None]
    height = height + 0.16 * crust
    return np.clip(c, 0, 1), height, np.clip(0.82 + 0.12 * cracks - 0.1 * step(0.6, 0.8, tone), 0, 1)


def image(name, rgb, colour):
    n = rgb.shape[0]
    img = bpy.data.images.new(name, n, n, alpha=False)
    img.colorspace_settings.name = "sRGB" if colour else "Non-Color"
    px = np.ones((n, n, 4), np.float32); px[..., :3] = rgb
    img.pixels.foreach_set(px.ravel()); img.pack()
    return img


def material():
    c, h, r = wood()
    gx = (np.roll(h, -1, 1) - np.roll(h, 1, 1)) * 6.5; gy = (np.roll(h, -1, 0) - np.roll(h, 1, 0)) * 6.5
    nrm = np.stack([-gx, -gy, np.ones_like(h)], -1); nrm /= np.linalg.norm(nrm, axis=-1, keepdims=True)
    m = bpy.data.materials.new("snag_wood"); m.use_nodes = True
    t = m.node_tree; b = next(n for n in t.nodes if n.type == "BSDF_PRINCIPLED")
    tex = t.nodes.new("ShaderNodeTexImage"); tex.image = image("snag_diff", c, True); t.links.new(tex.outputs[0], b.inputs["Base Color"])
    tn = t.nodes.new("ShaderNodeTexImage"); tn.image = image("snag_nor", nrm * 0.5 + 0.5, False)
    nm = t.nodes.new("ShaderNodeNormalMap"); t.links.new(tn.outputs[0], nm.inputs["Color"]); t.links.new(nm.outputs[0], b.inputs["Normal"])
    b.inputs["Roughness"].default_value = 0.88
    b.inputs["Metallic"].default_value = 0.0
    return m


# ---------------------------------------------------------------- the tree
verts, faces, uvs = [], [], []
limbs = []  # (points, radii) as drawn: where birds can sit


def frame(path):
    out = []; side = None
    for i in range(len(path)):
        t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        if side is None:
            side = t.cross(V((0.31, 0.2, 0.93)));
            if side.length < 1e-3: side = t.cross(V((1, 0, 0)))
            side.normalize()
        side = (side - t * side.dot(t)).normalized()
        out.append((t, side, t.cross(side)))
    return out


def tube(path, radii, sides, broken=True, seed=0.0):
    """A limb: ridged along its length, knotted, flared where it leaves the one it grew from."""
    fr = frame(path); run = 0.0
    turns = max(1, round(2 * pi * radii[len(radii) // 3] / 0.5))
    first = len(verts)
    for i, (p, (t, a, b)) in enumerate(zip(path, fr)):
        if i: run += (path[i] - path[i - 1]).length
        for j in range(sides + 1):
            w = 2 * pi * (j % sides) / sides
            d = a * math.cos(w) + b * math.sin(w)
            r = radii[i]
            ridge = noise.noise(V((math.cos(w) * 1.6 + seed, math.sin(w) * 1.6, run * 0.35)))
            knot = noise.noise(V((math.cos(w) * 1.1 - seed, math.sin(w) * 1.1 + 4.0, run * 2.2)))
            r *= 1 + 0.17 * ridge + 0.20 * max(knot - 0.28, 0.0) * 2
            verts.append(p + d * r); uvs.append((j / sides * turns, run / 1.15))
    for i in range(len(path) - 1):
        for j in range(sides):
            k = first + i * (sides + 1) + j
            faces.append((k, k + 1, k + sides + 2, k + sides + 1))
    # the end: snapped off, a ragged cup of splinters, or drawn to a point
    end = first + (len(path) - 1) * (sides + 1); t = fr[-1][0]; r = radii[-1]
    tip = []
    for j in range(sides + 1):
        k = j % sides
        out = t * (r * (rnd.uniform(0.3, 2.6) if broken and k % 2 else rnd.uniform(-0.2, 0.7)) if broken else r * 1.5)
        v = verts[end + j]; base = path[-1]
        tip.append(len(verts)); verts.append((v - base) * (0.72 if broken else 0.12) + base + out); uvs.append((uvs[end + j][0], uvs[end + j][1] + 0.06))
    tip[-1] = tip[0]
    verts[tip[0]] = verts[tip[0]]
    for j in range(sides): faces.append((end + j, end + j + 1, tip[j + 1], tip[j]))
    c = len(verts); verts.append(path[-1] - t * r * 0.8); uvs.append((uvs[end][0], uvs[end][1] + 0.1))
    for j in range(sides): faces.append((tip[j], tip[j + 1], c))


def smooth(points, n):
    """Through the points, evenly."""
    pts = [V(p) for p in points]; pts = [pts[0] * 2 - pts[1]] + pts + [pts[-1] * 2 - pts[-2]]
    out = []
    spans = len(pts) - 3
    for k in range(n):
        s = k / (n - 1) * spans; i = min(int(s), spans - 1); f = s - i
        a, b, c, d = pts[i:i + 4]
        out.append(0.5 * ((2 * b) + (c - a) * f + (2 * a - 5 * b + 4 * c - d) * f * f + (3 * b - a - 3 * c + d) * f ** 3))
    return out


def limb(points, r0, r1, sides, n, broken=True, flare=0.5, seats=True, seed=0.0):
    path = smooth(points, n)
    radii = [(r0 + (r1 - r0) * (i / (n - 1)) ** 0.8) * (1 + flare * math.exp(-i / (n - 1) * 14)) for i in range(n)]
    tube(path, radii, sides, broken, seed)
    if seats: limbs.append((path, radii))
    return path, radii


# The trunk: buttressed at its foot, leaning a little, forked two thirds up into heavy limbs that rise and
# spread, as a forest tree's do that has grown over the others
lean = [V((0, 0, -1.2)), V((0.05, 0, 2.0)), V((0.35, -0.2, 6.0)), V((0.2, -0.55, 10.5)), V((-0.15, -0.35, 14.5)), V((0.0, 0.0, 17.2))]
trunk = smooth(lean, 60)
radii = [float(np.interp(q.z, [-1.2, 0.0, 1.2, 3.0, 9.0, 15.0, 17.2], [0.95, 0.80, 0.58, 0.48, 0.41, 0.37, 0.40])) for q in trunk]
tube(trunk, radii, 20, False, 3.0)


def bough(p, bearing, rise, length, r0, level, seed, climb=0.5, sides=12):
    """A limb and what grows off it: it leaves steeply, then bends level; some snapped short."""
    a = math.radians(bearing); d = V((math.sin(a), math.cos(a), 0)); s = V((d.y, -d.x, 0))
    w = [rnd.uniform(-0.5, 0.5) * length * 0.10 for _ in range(4)]
    up = [0.0, climb * 0.42, climb * 0.74, 0.93, 1.0]
    out = [0.0, 0.20, 0.46, 0.74, 1.0]
    pts = [p + d * (length * out[k]) + s * (w[k - 1] if k else 0) + V((0, 0, rise * up[k])) for k in range(5)]
    n = max(10, int(length * 6))
    snapped = rnd.random() < (0.35 if level < 2 else 0.2)
    if snapped:  # gone beyond here
        n = int(n * rnd.uniform(0.6, 0.85)); whole = smooth(pts, int(length * 6) + 4)[:n]
    else:
        whole = smooth(pts, n)
    r1 = r0 * (0.5 if snapped else 0.16)
    rr = [(r0 + (r1 - r0) * (i / (n - 1)) ** 0.85) * (1 + 0.7 * math.exp(-i / (n - 1) * 16)) for i in range(n)]
    tube(whole, rr, sides, snapped, seed)
    limbs.append((whole, rr))
    if level >= 3: return whole, rr
    count = (4, 3, 2)[level] - (1 if snapped else 0)
    for q in range(count):
        f = 0.34 + 0.56 * (q + rnd.uniform(0.0, 0.6)) / max(count, 1)
        i = min(int(n * f), n - 2)
        turn = (1 if (q + level) % 2 else -1) * rnd.uniform(32, 62)
        l = length * rnd.uniform(0.42, 0.66) * (1.15 - 0.5 * f)
        if l < 0.45: continue
        bough(whole[i], bearing + turn, l * rnd.uniform(0.10, 0.42), l, rr[i] * rnd.uniform(0.5, 0.68), level + 1, seed + 3.1 * (q + 1), 0.8, max(5, sides - 3))
    return whole, rr


top = trunk[-1] - V((0, 0, 0.25))
# the limb that bears the perch: up over the front, and the perch off it, long, level and bare
front, fr_ = limb([top, top + V((0.25, 0.9, 2.2)), top + V((0.1, 2.0, 4.6)), top + V((-0.3, 2.9, 6.3)), top + V((-0.9, 3.5, 8.2)), top + V((-1.2, 4.3, 9.6))], 0.29, 0.06, 14, 60, True, 0.35, True, 9.0)
at = next(i for i, q in enumerate(front) if q.z > TOP - 0.75)
p = front[at]
perch = limb([p, p + V((0.45, 0.75, 0.55)), V((0.28, 4.6, TOP - 0.08)), V((0.14, 5.7, TOP - 0.05)), V((0.32, 6.8, TOP - 0.02)), V((0.16, 7.9, TOP + 0.18))], 0.115, 0.035, 12, 50, True, 0.8, True, 1.0)
for f, bearing, l in ((0.35, -70, 2.6), (0.62, -35, 2.4), (0.80, 190, 2.2), (0.90, -95, 1.7)):
    i = int(len(front) * f); bough(front[i], bearing, l * 0.35, l, fr_[i] * 0.55, 1, 40 + f * 10, 0.8, 9)
bough(top + V((-0.1, 0.0, -0.4)), 238, 7.2, 5.6, 0.27, 0, 12.0, 0.9, 14)
bough(top + V((0.15, -0.05, -0.2)), 118, 5.8, 6.2, 0.24, 0, 17.0, 0.8, 14)
bough(top + V((0.0, -0.1, -1.6)), 312, 2.6, 4.4, 0.17, 1, 23.0, 0.8, 10)
bough(trunk[-9], 62, 1.6, 3.6, 0.15, 1, 27.0, 0.8, 10)
# twigs on the perch's outer end, off to the sides (never over the bird)
for at, sx, l in ((0.82, 1, 0.75), (0.91, -1, 0.55), (0.42, -1, 0.8)):
    o = perch[0][int(len(perch[0]) * at)]
    limb([o, o + V((sx * l * 0.5, l * 0.35, -0.02)), o + V((sx * l, l * 0.75, 0.12))], 0.022, 0.006, 6, 9, False, 0.4, False, 60 + at)
# stumps down the trunk
for k, (z, bearing) in enumerate(((13.4, 20), (12.1, 170), (10.2, 290), (8.4, 110), (14.2, 260))):
    i = min(range(len(trunk)), key=lambda k: abs(trunk[k].z - z)); p, r = trunk[i], radii[i]
    a = math.radians(bearing); d = V((math.sin(a), math.cos(a), 0.35))
    limb([p, p + d * (r + 0.25), p + d * (r + rnd.uniform(0.4, 0.9))], 0.10, 0.065, 8, 7, True, 0.5, False, 80 + k)

mesh = bpy.data.meshes.new("snag"); mesh.from_pydata([tuple(v) for v in verts], [], faces); mesh.update()
layer = mesh.uv_layers.new(name="UVMap")
loops = np.empty(len(mesh.loops), np.int32); mesh.loops.foreach_get("vertex_index", loops)
layer.data.foreach_set("uv", np.array(uvs, np.float32)[loops].ravel())
mesh.polygons.foreach_set("use_smooth", np.ones(len(mesh.polygons), bool))
for o in list(bpy.data.objects): bpy.data.objects.remove(o, do_unlink=True)
snag = bpy.data.objects.new("snag", mesh); bpy.context.scene.collection.objects.link(snag); mesh.materials.append(material())
# (the seam's two columns of vertices share their place: the shading is joined across it)
mesh.validate()

# ---------------------------------------------------------------- the seats
found = []
for n, (path, rr) in enumerate(limbs):
    fr = frame(path)
    for i in range(3, len(path) - 2):
        t = fr[i][0]
        if abs(t.z) > 0.42 or not 0.016 < rr[i] < 0.10: continue
        found.append((path[i] + V((0, 0, rr[i] * 1.02)), t, n))
at = next(i for i, q in enumerate(perch[0]) if q.y > 5.6)
seats = [(perch[0][at] + V((0, 0, perch[1][at])), frame(perch[0])[at][0])]
tree = None
from mathutils.bvhtree import BVHTree
tree = BVHTree.FromPolygons([tuple(v) for v in verts], faces)
# (the top of the branch there as drawn, its ridges and all)
hit = tree.ray_cast(seats[0][0] + V((0, 0, 0.4)), V((0, 0, -1)), 1.0)[0]
seats[0] = (hit, seats[0][1])
found.sort(key=lambda s: (s[0] - seats[0][0]).length)
for p, t, n in found:
    if len(seats) >= 16: break
    if min((p - q).length for q, _ in seats) < 0.62: continue
    hit = tree.ray_cast(p + V((0, 0, 0.5)), V((0, 0, -1)), 1.2)
    if hit[0] is None or abs(hit[0].z - p.z) > 0.12: continue
    # (room for a bird: nothing over it)
    if tree.ray_cast(p + V((0, 0, 0.12)), V((0, 0, 1)), 0.5)[0] is not None: continue
    seats.append((hit[0], t))
# (the eye is behind her, a little over the branch: the places between it and her are the last taken)
first = seats[0][0]
between = lambda s: s[0].y < first.y and abs(s[0].x - first.x) < 0.8 and abs(s[0].z - first.z) < 0.6 and s[0].y > first.y - 2.6
seats = seats[:1] + [s for s in seats[1:] if not between(s)] + [s for s in seats[1:] if between(s)]
lines = []
for p, t in seats:
    # (across the branch, whichever side is more towards the front)
    face = V((t.y, -t.x, 0)).normalized() if n else V((0, 1, 0))
    if face.y < 0: face = -face
    if (p - seats[0][0]).length < 1e-4: face = V((0, 1, 0))
    lines.append("%.4f %.4f %.4f %.3f %.3f" % (p.x, p.z, -p.y, face.x, -face.y))
os.makedirs(OUT, exist_ok=True)
open(os.path.join(OUT, "snag.seats"), "w").write("\n".join(lines) + "\n")
print("SNAG", len(verts), "vertices", len(faces), "faces", len(seats), "seats")
bpy.ops.object.select_all(action="DESELECT"); snag.select_set(True); bpy.context.view_layer.objects.active = snag
bpy.ops.export_scene.gltf(filepath=os.path.join(OUT, "snag.glb"), export_format="GLB", use_selection=True, export_yup=True, export_image_format="AUTO", export_tangents=True)

if "--" in sys.argv and len(sys.argv) > sys.argv.index("--") + 1:
    where = sys.argv[sys.argv.index("--") + 1]; os.makedirs(where, exist_ok=True)
    for p, t in seats:
        bpy.ops.mesh.primitive_uv_sphere_add(radius=0.09, location=p + V((0, 0, 0.09)))
    sun = bpy.data.lights.new("sun", "SUN"); sun.energy = 3.5; so = bpy.data.objects.new("sun", sun); so.rotation_euler = (0.9, 0.2, 0.8); bpy.context.scene.collection.objects.link(so)
    world = bpy.data.worlds.new("w"); bpy.context.scene.world = world; world.use_nodes = True
    world.node_tree.nodes["Background"].inputs[0].default_value = (0.45, 0.6, 0.85, 1); world.node_tree.nodes["Background"].inputs[1].default_value = 0.7
    cam = bpy.data.cameras.new("cam"); co = bpy.data.objects.new("cam", cam); bpy.context.scene.collection.objects.link(co); bpy.context.scene.camera = co
    s = bpy.context.scene
    s.render.engine = next(e for e in ("BLENDER_EEVEE", "BLENDER_EEVEE_NEXT") if e in [i.identifier for i in bpy.types.RenderSettings.bl_rna.properties["engine"].enum_items] or True)
    s.render.resolution_x, s.render.resolution_y = 900, 900
    for name, eye, look, lens in (("whole", V((26, 30, 16)), V((0, 0, 14)), 38), ("top", V((9, 19, 27)), V((0, 2, 22.5)), 40), ("seat", seats[0][0] + V((0.5, -1.4, 0.55)), seats[0][0] + V((0, 0.6, 0.1)), 30)):
        co.location = eye; co.rotation_euler = (look - eye).to_track_quat("-Z", "Y").to_euler(); cam.lens = lens
        s.render.filepath = os.path.join(where, name + ".png"); bpy.ops.render.render(write_still=True)
