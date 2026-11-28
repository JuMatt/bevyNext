"""The white-tailed tropicbird (Phaethon lepturus) for the `meshlet_forest` flight game, modelled
in Blender as one subdivision surface: a low-poly control cage (head, body and wedge tail in
one loft, each wing extruded out of the body's flank), mirrored, then Catmull-Clark subdivided,
so the wings grow out of the body with a smooth fairing instead of being stuck onto it.

Proportions from the species (adult): body bill-base to tail tip about 32 cm, bill about 5 cm,
wingspan about 92 cm, streamers about 38 cm (made in the game). The model is in the game's
units (one unit about 45 cm), Blender axes: +Y forward, +Z up, +X the bird's right.

Writes the subdivided surface as a little binary the game reads (`bird.rs`): u32 vertex count,
u32 triangle count, per vertex position xyz and smooth normal xyz (f32, game axes: x right,
y up, -z forward), then the triangles (u32 x 3). With a second path, also renders preview
views (side, top, front, three-quarter) to that PNG.

Usage: Blender -b --factory-startup -P tropicbird.py -- out.bin [preview.png]
"""
import bpy, bmesh, math, struct, sys

argv = sys.argv[sys.argv.index("--") + 1:]
out = argv[0]
preview = argv[1] if len(argv) > 1 else None

bpy.ops.wm.read_factory_settings(use_empty=True)

# Body stations, head to tail: y, half width, half height above and below the centre, centre z.
# A rounded head with a steep forehead, no neck pinch (it is drawn in, in flight), the chest
# deepest just ahead of the wings, a slim rear body flattening into the wedge of the tail.
STATIONS = [
    (0.392, 0.006, 0.006, 0.006, 0.036),   # closes inside the bill
    (0.378, 0.020, 0.022, 0.018, 0.036),   # bill base
    (0.352, 0.036, 0.040, 0.030, 0.040),   # face, forehead rising steeply
    (0.318, 0.046, 0.052, 0.040, 0.042),   # eye, crown
    (0.276, 0.050, 0.054, 0.046, 0.040),   # back of the head
    (0.226, 0.054, 0.052, 0.054, 0.032),   # nape and throat
    (0.168, 0.068, 0.058, 0.070, 0.018),   # neck into the chest
    (0.105, 0.084, 0.066, 0.084, 0.008),   # chest, deep and round
    (0.075, 0.088, 0.068, 0.084, 0.006),   # wing root, leading edge
    (-0.030, 0.090, 0.068, 0.076, 0.006),  # wing root, middle
    (-0.135, 0.076, 0.058, 0.058, 0.010),  # wing root, trailing edge
    (-0.200, 0.056, 0.042, 0.036, 0.014),
    (-0.250, 0.040, 0.026, 0.020, 0.017),  # vent, tail base
    (-0.295, 0.044, 0.012, 0.009, 0.019),  # the tail flattens into a graduated wedge
    (-0.340, 0.036, 0.007, 0.005, 0.020),
    (-0.385, 0.020, 0.004, 0.003, 0.020),
    (-0.420, 0.004, 0.002, 0.002, 0.020),  # the wedge's point
]
ROOT = (8, 9, 10)  # the stations the wing grows out of: leading edge, middle, trailing edge
# Half a ring, from the back (90 degrees) down the right side to the belly (-90)
ANGLES = [90, 60, 30, 0, -30, -60, -90]
WING_SLICE = 2  # between 30 and 0 degrees: a wing set a little above the body's middle

# The wing's sections out from the body: span x, leading edge y, chord, chord height z,
# thickness ratio. Broad at the root, the wrist (about 0.5) the most forward point, then the
# long, narrow, pointed hand of an ocean bird, swept back.
WING = [
    (0.135, 0.090, 0.235, 0.020, 0.15),
    (0.21, 0.088, 0.218, 0.024, 0.11),
    (0.31, 0.087, 0.200, 0.026, 0.095),
    (0.41, 0.091, 0.186, 0.026, 0.085),
    (0.50, 0.094, 0.174, 0.024, 0.08),
    (0.60, 0.084, 0.158, 0.018, 0.07),
    (0.72, 0.062, 0.137, 0.010, 0.065),
    (0.84, 0.029, 0.106, 0.002, 0.06),
    (0.93, -0.006, 0.070, -0.004, 0.06),
    (0.99, -0.032, 0.036, -0.008, 0.06),
    (1.03, -0.048, 0.010, -0.010, 0.06),
]

# More sections between those, along smooth curves (Catmull-Rom), so the cage follows the
# planform closely and the subdivided surface has no spanwise ripples
def catmull(keys, x):
    i = max(0, min(len(keys) - 2, max(k for k in range(len(keys)) if keys[k][0] <= x) if x >= keys[0][0] else 0))
    p0, p1, p2, p3 = keys[max(i - 1, 0)], keys[i], keys[i + 1], keys[min(i + 2, len(keys) - 1)]
    u = (x - p1[0]) / (p2[0] - p1[0])
    return tuple(
        0.5 * (2 * p1[c] + (-p0[c] + p2[c]) * u + (2 * p0[c] - 5 * p1[c] + 4 * p2[c] - p3[c]) * u * u + (-p0[c] + 3 * p1[c] - 3 * p2[c] + p3[c]) * u ** 3)
        for c in range(len(p1))
    )


SPAN = [WING[0][0] + (WING[-1][0] - WING[0][0]) * (k / 22) ** 0.9 for k in range(23)]
WING = [(x,) + catmull(WING, x)[1:] for x in SPAN]

bm = bmesh.new()
rings = []
for (y, hw, ht, hb, cz) in STATIONS:
    ring = []
    for a in ANGLES:
        r = math.radians(a)
        c, s = math.cos(r), math.sin(r)
        # A little fuller than an ellipse
        cc = math.copysign(abs(c) ** 0.8, c)
        ss = math.copysign(abs(s) ** 0.8, s)
        ring.append(bm.verts.new((hw * cc, y, cz + (ht if s > 0 else hb) * ss)))
    rings.append(ring)
faces = {}
for i in range(len(rings) - 1):
    for j in range(len(ANGLES) - 1):
        f = bm.faces.new((rings[i][j], rings[i][j + 1], rings[i + 1][j + 1], rings[i + 1][j]))
        faces[(i, j)] = f
# End caps (half n-gons, closed by the mirror)
bm.faces.new(list(rings[0]))
bm.faces.new(list(reversed(rings[-1])))
bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])

# The wing: the two flank faces between the root stations, extruded out section by section.
# Their six corners are the wing's section loop: leading edge, middle and trailing edge, each
# on the upper (30 degree) and lower (0 degree) side.
region = [faces[(ROOT[0], WING_SLICE)], faces[(ROOT[1], WING_SLICE)]]
roles = {}
for k, st in enumerate(ROOT):
    roles[rings[st][WING_SLICE]] = (k, True)
    roles[rings[st][WING_SLICE + 1]] = (k, False)


def section(x, y_le, chord, z0, ratio, k, upper):
    t = ratio * chord
    camber = 0.05 * chord
    if k == 0:  # leading edge: rounded, a little ahead
        return (x, y_le + 0.01 * chord, z0 + (0.45 * t if upper else -0.35 * t))
    if k == 1:  # the thickest point, 35 % back
        return (x, y_le - 0.35 * chord, z0 + camber + (0.75 * t if upper else -0.15 * t))
    # the trailing edge, thin
    return (x, y_le - chord, z0 + 0.25 * camber + (0.004 if upper else -0.001))


for (x, y_le, chord, z0, ratio) in WING:
    old = region
    res = bmesh.ops.extrude_face_region(bm, geom=region)
    # (the faces it grew from stay behind, inside the wing: remove them)
    bmesh.ops.delete(bm, geom=[f for f in old if f.is_valid], context="FACES_ONLY")
    new_verts = [g for g in res["geom"] if isinstance(g, bmesh.types.BMVert)]
    # (the output also holds the new side walls: the region is only the moved end faces)
    moved = set(new_verts)
    region = [g for g in res["geom"] if isinstance(g, bmesh.types.BMFace) and all(v in moved for v in g.verts)]
    # Each new vertex starts where its original was: carry its role over
    by_pos = {tuple(round(c, 6) for c in v.co): roles[v] for v in roles}
    roles = {}
    for v in new_verts:
        k, upper = by_pos[tuple(round(c, 6) for c in v.co)]
        roles[v] = (k, upper)
    for v, (k, upper) in roles.items():
        v.co = section(x, y_le, chord, z0, ratio, k, upper)
import collections
print("tropicbird: edge face counts", collections.Counter(len(e.link_faces) for e in bm.edges), "faces", len(bm.faces), "verts", len(bm.verts))
xs = sorted(set(round(v.co.x, 4) for v in bm.verts if v.co.x > 0.12))
print("tropicbird: wing x", xs[:8], len(xs))
bmesh.ops.delete(bm, geom=[e for e in bm.edges if not e.link_faces], context="EDGES")
# Faces left inside the wing between sections (every edge shared by more than two faces)
inner = [f for f in bm.faces if all(len(e.link_faces) > 2 for e in f.edges)]
print(f"tropicbird: {len(inner)} interior faces removed")
bmesh.ops.delete(bm, geom=inner, context="FACES_ONLY")
bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])


def finish(bm, name, levels):
    """A cage into a mirrored, subdivided, smooth-shaded object, its modifiers applied."""
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    for p in mesh.polygons:
        p.use_smooth = True
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    mirror = obj.modifiers.new("mirror", "MIRROR")
    mirror.use_clip = True
    mirror.use_mirror_merge = True
    mirror.merge_threshold = 1e-4
    sub = obj.modifiers.new("subdivision", "SUBSURF")
    sub.levels = levels
    sub.render_levels = levels
    depsgraph = bpy.context.evaluated_depsgraph_get()
    final = bpy.data.meshes.new_from_object(obj.evaluated_get(depsgraph))
    bpy.data.objects.remove(obj)
    out_obj = bpy.data.objects.new(name, final)
    bpy.context.scene.collection.objects.link(out_obj)
    return out_obj


body = finish(bm, "tropicbird", 3)

# The bill: stout at the base, pointed, its ridge gently decurved; about 5 cm on the bird
BILL = [
    (0.364, 0.023, 0.031, 0.026, 0.037),
    (0.390, 0.020, 0.026, 0.020, 0.034),
    (0.420, 0.0155, 0.019, 0.0135, 0.029),
    (0.450, 0.0105, 0.0122, 0.0085, 0.0225),
    (0.476, 0.0055, 0.0062, 0.0042, 0.0150),
    (0.493, 0.0014, 0.0015, 0.0011, 0.0095),
]
bb = bmesh.new()
brings = []
for (y, hw, ht, hb, cz) in BILL:
    ring = []
    for a in ANGLES:
        r = math.radians(a)
        c, sn = math.cos(r), math.sin(r)
        # A keeled ridge on top, flat sides
        ring.append(bb.verts.new((hw * math.copysign(abs(c) ** 0.9, c), y, cz + (ht if sn > 0 else hb) * math.copysign(abs(sn) ** 1.1, sn))))
    brings.append(ring)
for i in range(len(brings) - 1):
    for j in range(len(ANGLES) - 1):
        bb.faces.new((brings[i][j], brings[i][j + 1], brings[i + 1][j + 1], brings[i + 1][j]))
bb.faces.new(list(brings[0]))
bb.faces.new(list(reversed(brings[-1])))
bmesh.ops.recalc_face_normals(bb, faces=bb.faces[:])
bill = finish(bb, "bill", 3)

# The eyes, for the previews (the game draws its own glossy ones at the same place)
EYE = (0.039, 0.332, 0.056, 0.0088)


def lerp_station(table, y, cols):
    """The body's half width etc. at y, interpolated between the stations."""
    rows = sorted(table, key=lambda r: r[0])
    if y <= rows[0][0]:
        return rows[0][1:]
    for a, b in zip(rows, rows[1:]):
        if a[0] <= y <= b[0]:
            t = (y - a[0]) / (b[0] - a[0])
            return tuple(a[c] + (b[c] - a[c]) * t for c in range(1, cols))
    return rows[-1][1:]


PLANFORM = sorted(WING)


def planform(x):
    x = min(max(x, PLANFORM[0][0]), PLANFORM[-1][0])
    for a, b in zip(PLANFORM, PLANFORM[1:]):
        if a[0] <= x <= b[0]:
            t = (x - a[0]) / (b[0] - a[0])
            return a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t
    return PLANFORM[-1][1], PLANFORM[-1][2]


# Texture coordinates, laid out in the game's feather atlas (`bird.rs`): the wing in
# [0, 1] x [0, 0.5] (span across, the chord around the section: upper surface from the
# trailing edge to the leading edge, then the lower back), the body in [0, 0.5] x [0.5, 1]
# (around from the belly, along from the bill), the tail in [0.5, 0.75] x [0.5, 1], the bill
# on a plain texel. Each face is mapped whole to one part, so no texture stretches across.
TAIL_START = -0.265
uv = body.data.uv_layers.new(name="UVMap")
part = []
for poly in body.data.polygons:
    cx, cy, cz_ = poly.center
    hw, ht, hb, ccz = lerp_station(STATIONS, cy, 5)
    wing = abs(cx) > hw * 1.04 + 0.006 and abs(cx) > 0.09
    coords = []
    for li in poly.loop_indices:
        v = body.data.vertices[body.data.loops[li].vertex_index].co
        if wing:
            y_le, chord = planform(abs(v.x))
            xc = min(max((y_le - v.y) / chord, 0.0), 1.0)
            l = math.acos(2 * xc - 1) / (2 * math.pi)
            if poly.normal.z < 0:
                l = 1.0 - l
            coords.append((min(max(abs(v.x) - 0.02, 0.0), 1.0), l * 0.5))
        elif cy < TAIL_START:
            thw, _, _, _ = lerp_station(STATIONS, v.y, 5)
            u_ = 0.5 + 0.5 * max(-1.0, min(1.0, v.x / max(thw, 1e-3)))
            coords.append((0.5 + u_ * 0.25, 0.5 + 0.5 * min(max((TAIL_START - v.y) / 0.16, 0.0), 1.0)))
        else:
            _, _, _, vcz = lerp_station(STATIONS, v.y, 5)
            a = math.atan2(v.x, v.z - vcz)
            coords.append(((0.5 + a / (2 * math.pi)), (0.44 - v.y) / 0.88))
    if not wing and cy >= TAIL_START:
        # Faces straddling the seam under the belly: keep them on one side
        us = [c[0] for c in coords]
        if max(us) - min(us) > 0.5:
            side = 1.0 if sum(us) / len(us) > 0.5 else 0.0
            coords = [(side if abs(c[0] - side) > 0.5 else c[0], c[1]) for c in coords]
        coords = [(c[0] * 0.5, 0.5 + 0.5 * min(max(c[1], 0.0), 1.0)) for c in coords]
    for li, c in zip(poly.loop_indices, coords):
        uv.data[li].uv = c
buv = bill.data.uv_layers.new(name="UVMap")
for d in buv.data:
    d.uv = (0.99, 0.75)

# Ambient occlusion baked into the vertex colours (Cycles), bill and body together so each
# darkens the other where they meet
scene = bpy.context.scene
scene.render.engine = "CYCLES"
scene.cycles.device = "CPU"
scene.cycles.samples = 64
for o in (body, bill):
    o.data.color_attributes.new(name="ao", type="FLOAT_COLOR", domain="POINT")
    o.data.color_attributes.active_color_name = "ao"
bpy.ops.object.select_all(action="DESELECT")
for o in (body, bill):
    o.select_set(True)
    bpy.context.view_layer.objects.active = o
    # (a material is needed to bake into)
    mat = bpy.data.materials.new(o.name)
    o.data.materials.append(mat)
scene.render.bake.target = "VERTEX_COLORS"
scene.world = bpy.data.worlds.new("w")
try:
    for o in (body, bill):
        bpy.ops.object.select_all(action="DESELECT")
        o.select_set(True)
        bpy.context.view_layer.objects.active = o
        bpy.ops.object.bake(type="AO")
    baked = True
except Exception as e:
    print("tropicbird: AO bake failed:", e)
    baked = False

with open(out, "wb") as f:
    verts_out, tris_out = [], []
    for part_id, o in enumerate((body, bill)):
        m = o.data
        m.calc_loop_triangles()
        ao = m.color_attributes.get("ao") if baked else None
        uvd = m.uv_layers["UVMap"].data
        index = {}
        for t in m.loop_triangles:
            tri = []
            for li in t.loops:
                vi = m.loops[li].vertex_index
                u_, v_ = uvd[li].uv
                key = (vi, round(u_, 5), round(v_, 5))
                if key not in index:
                    co = m.vertices[vi].co
                    n = m.vertices[vi].normal
                    occ = ao.data[vi].color[0] if ao else 1.0
                    index[key] = len(verts_out)
                    # Blender (x, y forward, z up) to the game (x, y up, -z forward)
                    verts_out.append((co.x, co.z, -co.y, n.x, n.z, -n.y, u_, v_, occ, float(part_id)))
                tri.append(index[key])
            tris_out.append(tri)
    f.write(struct.pack("<II", len(verts_out), len(tris_out)))
    for v in verts_out:
        f.write(struct.pack("<10f", *v))
    for t in tris_out:
        f.write(struct.pack("<3I", *t))
print(f"tropicbird: {len(verts_out)} vertices, {len(tris_out)} triangles, AO baked {baked} -> {out}")

eye_objs = []
for side in (1, -1):
    bpy.ops.mesh.primitive_uv_sphere_add(radius=EYE[3], location=(side * EYE[0], EYE[1], EYE[2]), segments=24, ring_count=12)
    eye_objs.append(bpy.context.active_object)

if preview:
    scene = bpy.context.scene
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.show_cavity = False
    scene.display.shading.color_type = "VERTEX"
    scene.render.resolution_x = 900
    scene.render.resolution_y = 600
    scene.render.film_transparent = False
    cam_data = bpy.data.cameras.new("cam")
    cam_data.type = "ORTHO"
    cam_data.ortho_scale = 2.3
    cam = bpy.data.objects.new("cam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam
    import mathutils
    shots = {
        "side": ((3, 0, 0.0), 1.0),
        "top": ((0, 0, 3), 2.3),
        "front": ((0, 3, 0.05), 2.3),
        "three": ((1.6, 1.6, 1.2), 2.0),
        "head": ((0.9, 1.2, 0.35), 0.5),
        "headside": ((3, 0.3, 0.04), 0.35),
    }
    paths = []
    for name, (pos, scale) in shots.items():
        cam.location = pos
        target = mathutils.Vector((0, 0.3 if name.startswith("head") else 0.05, 0.03))
        d = target - mathutils.Vector(pos)
        cam.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
        cam_data.ortho_scale = scale
        p = preview.replace(".png", f"_{name}.png")
        scene.render.filepath = p
        bpy.ops.render.render(write_still=True)
        paths.append(p)
    print("previews:", paths)
