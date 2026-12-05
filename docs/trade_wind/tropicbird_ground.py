"""The tropicbird on the ground: folded wings, legs, and the clips that land it.

Takes the rigged flight model (`assets/trade_wind/bird/tropicbird_rigged.glb`: one skinned
sheet with spread wings, no legs, turned 12.8 degrees in its file) and writes
`tropicbird_ground.glb` next to it, which the game loads when it is there:

- the model straightened (beak along +Y), centred on its body and at the real size (0.95 m span);
- the shards under its breast flattened onto the belly;
- the wing fold as four shape keys (`Fold1`..`Fold4`, a quarter of the fold each) and the clip
  `Fold` running through them. A bird's wing folds at three joints into a Z: the upper arm
  swings back along the body, the forearm folds forward so the wrist sits by the shoulder, and
  the hand points back, its primaries reaching the tail. The flight feathers close like a
  fan (they turn back against the bones they grow from), tertials on top, primaries
  underneath. Two bones cannot do that to one sheet, so each vertex is placed by where its
  feather grows from (how far along the arm, how far behind it);
- legs: a tropicbird's are tiny and set far back, with all four toes webbed; it cannot walk.
  Rigid parts (shin, tarsus, foot) on each side, and the clip `Legs`: tucked under the tail in
  flight (0 s), down and forward with the webs spread to land (1 s), folded beside the body
  at rest (2 s).

Run (about 20 s):
  /Applications/Blender.app/Contents/MacOS/Blender -b --factory-startup \
    --python docs/trade_wind/tropicbird_ground.py -- <in.glb> <out.glb> [preview_dir]
"""
import bpy, bmesh, sys, math
from mathutils import Vector, Matrix

args = sys.argv[sys.argv.index("--") + 1:]
SRC, OUT = args[0], args[1]
PREVIEW = args[2] if len(args) > 2 else None

# The model's units: its span is 9.7 for the real bird's 0.95 m
UNIT = 0.95 / 9.7
YAW = math.radians(12.8)
CENTRE = Vector((-0.41, 1.94, 1.10))
FPS = 30

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath=SRC)
scene = bpy.context.scene
scene.render.fps = FPS
arm = next(o for o in bpy.data.objects if o.type == "ARMATURE")
mesh = next(o for o in bpy.data.objects if o.type == "MESH")

# Aligned frame: body centre at the origin, +X right wing, +Y beak, +Z up, model units
TO_ALIGNED = Matrix.Rotation(-YAW, 4, "Z") @ Matrix.Translation(-CENTRE)
FROM_ALIGNED = TO_ALIGNED.inverted()
to_a = TO_ALIGNED @ mesh.matrix_world
from_a = to_a.inverted()


def smooth(a, b, x):
    t = min(max((x - a) / (b - a), 0.0), 1.0)
    return t * t * (3.0 - 2.0 * t)


def table(points, x):
    """Piecewise linear through sorted (x, y) points."""
    if x <= points[0][0]:
        return points[0][1]
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        if x <= x1:
            return y0 + (y1 - y0) * (x - x0) / (x1 - x0)
    return points[-1][1]


# The body's top and belly lines along its length (measured on the model)
TOP = [(-2.6, -0.17), (-2.2, -0.14), (-1.8, -0.09), (-1.4, 0.02), (-1.2, 0.09), (-1.0, 0.17), (-0.8, 0.24),
       (-0.6, 0.42), (-0.4, 0.53), (-0.2, 0.60), (0.2, 0.67), (0.6, 0.66), (1.0, 0.64)]
BELLY = [(-1.4, -0.51), (-1.2, -0.54), (-1.0, -0.56), (-0.8, -0.60), (-0.6, -0.62), (0.3, -0.62), (0.6, -0.39),
         (0.8, -0.27), (1.0, -0.15)]

# ---------------------------------------------------------------- belly cleanup
base = [to_a @ v.co for v in mesh.data.vertices]
for p in base:
    if -0.75 < p.y < 0.65 and abs(p.x) < 0.9:
        edge = smooth(-0.75, -0.55, p.y) * (1.0 - smooth(0.5, 0.65, p.y))
        r = 1.0 - (p.x / 0.72) ** 2
        floor = table(BELLY, p.y) * math.sqrt(r) if r > 0.0 else 0.0
        if p.z < min(floor, -0.02):
            # (shards hanging outside the body's width come in under it first)
            if abs(p.x) > 0.6:
                p.x += (math.copysign(0.6, p.x) + (p.x - math.copysign(0.6, p.x)) * 0.1 - p.x) * edge
                r = 1.0 - (p.x / 0.72) ** 2
                floor = table(BELLY, p.y) * math.sqrt(max(r, 0.0))
            p.z += (floor + (p.z - floor) * 0.06 - p.z) * edge
for v, p in zip(mesh.data.vertices, base):
    v.co = from_a @ p

# ---------------------------------------------------------------- the wing fold
# Joints in the spread wing, seen from above (right wing; the left is mirrored): shoulder,
# elbow, wrist (the foremost point of the leading edge), and each wing's tip
SHOULDER = Vector((0.62, 0.20))
ELBOW = Vector((1.25, -0.05))
WRIST = Vector((2.0, 0.62))
tips = {}
for side in (1.0, -1.0):
    t = max(base, key=lambda p: p.x * side)
    tips[side] = Vector((abs(t.x), t.y))
# The wing sheet's height along the span, to keep each vertex's place in its thickness
sheet = {}
for side in (1.0, -1.0):
    bins = {}
    for p in base:
        if p.x * side > 0.5:
            bins.setdefault(int(abs(p.x) / 0.1), []).append(p.z)
    sheet[side] = {k: sum(v) / len(v) for k, v in bins.items()}


def sheet_z(side, x):
    s = sheet[side]
    k = x / 0.1 - 0.5
    k0 = int(math.floor(k))
    a, b = s.get(k0, s.get(k0 + 1, 0.5)), s.get(k0 + 1, s.get(k0, 0.5))
    return a + (b - a) * (k - k0)


def angle(v):
    return math.atan2(v.y, v.x)


def at(a):
    return Vector((math.cos(a), math.sin(a)))


def fold(p, side, q):
    """Where the wing vertex `p` (aligned, x mirrored to the right wing) is, the fold `q` done."""
    tip = tips[side]
    x = p.x
    mask = smooth(0.55, 0.95, x)
    if mask <= 0.0:
        return p.copy()
    # The arm and forearm fold first, the hand a little after: the wingtips come in last
    q_arm = min(q / 0.8, 1.0)
    q_hand = min(max((q - 0.15) / 0.85, 0.0), 1.0)
    lerp = lambda a, b, t: a + (b - a) * t
    h0, u0, m0 = angle(ELBOW - SHOULDER), angle(WRIST - ELBOW), angle(tip - WRIST)
    # Folded: the upper arm back along the flank, the forearm forward (the wrist ends just ahead
    # of and outside the shoulder), the hand back and a little in, its tip over the tail
    h1, u1, m1 = math.radians(-81.0), math.radians(87.0), math.radians(-100.0)
    lh, lu, lm = (ELBOW - SHOULDER).length, (WRIST - ELBOW).length, (tip - WRIST).length
    elbow = SHOULDER + lh * at(lerp(h0, h1, q_arm))
    wrist = elbow + lu * at(lerp(u0, u1, q_arm))
    end = wrist + lm * at(lerp(m0, m1, q_hand))
    # Where along the arm this vertex's feather grows, spread and folded
    if x < ELBOW.x:
        t = (x - SHOULDER.x) / (ELBOW.x - SHOULDER.x)
        root0, root1 = SHOULDER.lerp(ELBOW, t), SHOULDER.lerp(elbow, t)
    elif x < WRIST.x:
        t = (x - ELBOW.x) / (WRIST.x - ELBOW.x)
        root0, root1 = ELBOW.lerp(WRIST, t), elbow.lerp(wrist, t)
    else:
        t = min((x - WRIST.x) / (tip.x - WRIST.x), 1.0)
        root0, root1 = WRIST.lerp(tip, t), wrist.lerp(end, t)
    chord = root0.y - p.y
    # The feathers: spread, they trail straight back. Folded, the inner wing's (tertials,
    # secondaries) still point back, over the rump; the primaries turn with the hand and
    # close up into a narrow blade. Blended across the elbow and the wrist
    hand = smooth(WRIST.x - 0.35, WRIST.x + 0.35, x)
    inner = 1.0 - smooth(ELBOW.x - 0.3, ELBOW.x + 0.3, x)
    dir_in, scale_in = math.radians(-100.0 - 6.0 * inner), 1.0 - 0.15 * inner
    dir_hand, scale_hand = math.radians(-165.0), 0.35
    qf_in, qf_hand = q_arm, q_hand
    f_in = at(lerp(math.radians(-90.0), dir_in, qf_in)) * lerp(1.0, scale_in, qf_in)
    f_hand = at(lerp(math.radians(-90.0), dir_hand, qf_hand)) * lerp(1.0, scale_hand, qf_hand)
    f = f_in.lerp(f_hand, hand)
    flat = root1 + chord * f
    # Height: lying on the body's upper flank (lower the farther out), tertials on top, then
    # the secondaries, the primaries underneath; lifted a little on the way so nothing cuts
    # through the back
    layer = 0.09 * inner + 0.06 * (1.0 - inner) * (1.0 - hand) + 0.02 * hand
    thick = p.z - sheet_z(side, x)
    # (the back is broad and nearly flat, then the flank falls away)
    out_x = abs(flat.x)
    drape = 0.3 * out_x * out_x if out_x < 0.6 else 0.108 + (out_x - 0.6) * 1.0
    lie = table(TOP, flat.y) - drape + layer + thick * 0.6
    qz = smooth(0.0, 0.9, q)
    z = lerp(p.z, lie, qz) + 0.12 * math.sin(math.pi * q) * mask
    out = Vector((flat.x, flat.y, z))
    return p.lerp(out, mask)


STEPS = 4
mesh.shape_key_add(name="Basis")
keys = []
for k in range(1, STEPS + 1):
    q = k / STEPS
    key = mesh.shape_key_add(name=f"Fold{k}")
    key.value = 0.0
    for i, p in enumerate(base):
        if abs(p.x) > 0.55:
            side = 1.0 if p.x > 0.0 else -1.0
            f = fold(Vector((abs(p.x), p.y, p.z)), side, q)
            f.x *= side
            key.data[i].co = from_a @ f
    keys.append(key)
mesh.data.shape_keys.use_relative = True

# The clip: one second, the keys taking over from one another
bpy.context.preferences.edit.keyframe_new_interpolation_type = "LINEAR"
FOLD_FRAMES = FPS
for k, key in enumerate(keys):
    for j in range(STEPS + 1):
        key.value = 1.0 if j == k + 1 else 0.0
        key.keyframe_insert("value", frame=j * FOLD_FRAMES / STEPS)


def to_track(datablock, name):
    """Moves a datablock's action onto an NLA track called `name` (tracks of one name on
    several objects are exported as one clip)."""
    ad = datablock.animation_data
    action = ad.action
    slot = getattr(ad, "action_slot", None)
    ad.action = None
    track = ad.nla_tracks.new()
    track.name = name
    strip = track.strips.new(name, 0, action)
    if slot is not None and hasattr(strip, "action_slot"):
        strip.action_slot = slot
    return strip


to_track(mesh.data.shape_keys, "Fold")

# ---------------------------------------------------------------- legs
def material(name, colour, roughness):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    bsdf = m.node_tree.nodes["Principled BSDF"]
    bsdf.inputs["Base Color"].default_value = (*colour, 1.0)
    bsdf.inputs["Roughness"].default_value = roughness
    m.use_backface_culling = False
    return m


FEATHER = material("LegFeathers", (0.86, 0.86, 0.84), 0.75)
PALE = material("LegSkin", (0.50, 0.55, 0.60), 0.55)
BLACK = material("LegWeb", (0.02, 0.02, 0.024), 0.5)


def tube(bm, a, b, ra, rb, mat, n=10, cap=True):
    """A tapered tube from `a` to `b`."""
    axis = (b - a).normalized()
    side = axis.orthogonal().normalized()
    other = axis.cross(side)
    rings = []
    for c, r in ((a, ra), (b, rb)):
        rings.append([bm.verts.new(c + (side * math.cos(i / n * math.tau) + other * math.sin(i / n * math.tau)) * r) for i in range(n)])
    for i in range(n):
        f = bm.faces.new((rings[0][i], rings[0][(i + 1) % n], rings[1][(i + 1) % n], rings[1][i]))
        f.material_index = mat
        f.smooth = True
    if cap:
        for ring, c in ((rings[0], a), (rings[1], b)):
            centre = bm.verts.new(c + (c - (a + b) / 2).normalized() * min(ra, rb) * 0.6)
            for i in range(n):
                f = bm.faces.new((ring[i], ring[(i + 1) % n], centre))
                f.material_index = mat
                f.smooth = True


def blob(bm, a, b, r, mat, n=10, rings=6):
    """A spindle from `a` to `b`, thickest (radius `r`) a third of the way along."""
    axis = (b - a).normalized()
    side = axis.orthogonal().normalized()
    other = axis.cross(side)
    rows = []
    for j in range(rings + 1):
        t = j / rings
        rad = r * math.sin(math.pi * t ** 0.75) ** 0.8 + 0.012
        c = a.lerp(b, t)
        rows.append([bm.verts.new(c + (side * math.cos(i / n * math.tau) + other * math.sin(i / n * math.tau)) * rad) for i in range(n)])
    for j in range(rings):
        for i in range(n):
            f = bm.faces.new((rows[j][i], rows[j][(i + 1) % n], rows[j + 1][(i + 1) % n], rows[j + 1][i]))
            f.material_index = mat
            f.smooth = True


def part(name, parent, origin, build, mats):
    """A rigid part: a mesh object at `origin` (in its parent's frame), built by `build(bm)`
    in its own frame."""
    me = bpy.data.meshes.new(name)
    bm = bmesh.new()
    build(bm)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.to_mesh(me)
    bm.free()
    for m in mats:
        me.materials.append(m)
    ob = bpy.data.objects.new(name, me)
    scene.collection.objects.link(ob)
    ob.parent = parent
    ob.location = origin
    ob.rotation_mode = "XYZ"
    return ob


# In the aligned frame: the hips low in the body, far back; modelled hanging straight down,
# the foot flat and pointing forward
legs_root = bpy.data.objects.new("Legs", None)
scene.collection.objects.link(legs_root)
legs_root.parent = arm
legs_root.matrix_local = FROM_ALIGNED
SHIN, TARSUS = 0.34, 0.25
HIP = Vector((0.17, -1.2, -0.33))
leg_parts = {}
for side, tag in ((1.0, "R"), (-1.0, "L")):
    shin = part(f"Shin_{tag}", legs_root, Vector((HIP.x * side, HIP.y, HIP.z)),
                lambda bm: blob(bm, Vector((0, 0, 0.06)), Vector((0, 0, -SHIN - 0.02)), 0.085, 0), [FEATHER])
    tarsus = part(f"Tarsus_{tag}", shin, Vector((0, 0, -SHIN)),
                  lambda bm: tube(bm, Vector((0, 0, 0.02)), Vector((0, 0, -TARSUS)), 0.034, 0.03, 0), [PALE])

    def foot_mesh(bm, side=side):
        # Four toes, all joined by the web (totipalmate): three forward, the hind toe turned
        # in and forward. Pale at the base, black over the outer two thirds and the webs
        toes = [(-30.0 * side, 0.36), (0.0, 0.43), (27.0 * side, 0.39), (-68.0 * side, 0.22)]
        ends = []
        for deg, length in toes:
            d = Vector((math.sin(math.radians(deg)), math.cos(math.radians(deg)), 0.0))
            knuckle = d * length * 0.3
            tube(bm, Vector((0, 0, 0)), knuckle, 0.026, 0.02, 0, n=8, cap=False)
            tube(bm, knuckle, d * length, 0.02, 0.008, 1, n=8)
            ends.append((deg, d * length, knuckle))
        ends.sort(key=lambda e: e[0])
        # The web: a thin sheet between neighbouring toes, its free edge curving in
        hub_top = bm.verts.new(Vector((0, 0.04, 0.004)))
        for (d0, e0, k0), (d1, e1, k1) in zip(ends, ends[1:]):
            mid = (e0 + e1) / 2 * 0.86
            row = [bm.verts.new(v + Vector((0, 0, 0.004))) for v in (e0, (e0 + mid) / 2 * 1.02, mid, (mid + e1) / 2 * 1.02, e1)]
            for a, b in zip(row, row[1:]):
                f = bm.faces.new((hub_top, a, b))
                f.material_index = 1
        # (a ball at the joint)
        bmesh.ops.create_uvsphere(bm, u_segments=8, v_segments=6, radius=0.036)

    foot = part(f"Foot_{tag}", tarsus, Vector((0, 0, -TARSUS)), foot_mesh, [PALE, BLACK])
    leg_parts[side] = (shin, tarsus, foot)

# The clip: (seconds, shin pitch, shin splay, tarsus pitch, foot pitch, toe spread); pitches
# in degrees about the bird's lateral axis, forward positive, each relative to its parent
LEG_KEYS = [
    # Tucked: trailing back under the tail, toes closed
    (0.0, -82.0, 4.0, 6.0, -94.0, 0.3),
    # Coming down: the legs swing down first, the webs opening
    (0.5, -45.0, 10.0, 30.0, -60.0, 0.8),
    # Reaching: down and forward, webs spread to the air, toes up
    (1.0, -20.0, 14.0, 42.0, -40.0, 1.0),
    # Touching down: the feet flat, taking the weight
    (1.3, -38.0, 20.0, 78.0, -40.0, 1.0),
    # Resting: folded beside the body, the feet flat on the ground
    (2.0, -70.0, 22.0, 142.0, -72.0, 0.7),
]
for side, (shin, tarsus, foot) in leg_parts.items():
    for seconds, shin_pitch, splay, tarsus_pitch, foot_pitch, spread in LEG_KEYS:
        frame = seconds * FPS
        shin.rotation_euler = (math.radians(shin_pitch), math.radians(-splay * side), 0.0)
        tarsus.rotation_euler = (math.radians(tarsus_pitch), 0.0, 0.0)
        foot.rotation_euler = (math.radians(foot_pitch), 0.0, 0.0)
        foot.scale = (spread, 1.0, 1.0)
        shin.keyframe_insert("rotation_euler", frame=frame)
        tarsus.keyframe_insert("rotation_euler", frame=frame)
        foot.keyframe_insert("rotation_euler", frame=frame)
        foot.keyframe_insert("scale", frame=frame)
    for ob in (shin, tarsus, foot):
        to_track(ob, "Legs")

# ---------------------------------------------------------------- straighten, centre, size
arm.matrix_world = Matrix.Scale(UNIT, 4) @ TO_ALIGNED @ arm.matrix_world
scene.frame_start = 0
scene.frame_end = 2 * FPS

# ---------------------------------------------------------------- previews
if PREVIEW:
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.render.resolution_x, scene.render.resolution_y = 1200, 800
    cam_data = bpy.data.cameras.new("preview")
    cam = bpy.data.objects.new("preview", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam
    cam_data.type = "ORTHO"
    views = {"top": ((0, -0.1, 3), 0.75), "side": ((3, -0.1, 0), 0.75), "back": ((1.2, -2.4, 1.3), 0.6), "front": ((1.4, 2.2, 0.7), 0.6),
             "under": ((0.8, -1.2, -2.2), 0.5)}
    tracks = [t for o in [mesh.data.shape_keys] + [p for parts in leg_parts.values() for p in parts] for t in o.animation_data.nla_tracks]

    def shot(tag, fold_time, legs_time, names):
        # (each clip at its own time: the tracks are soloed in turn by moving their strips)
        for t in tracks:
            s = t.strips[0]
            when = fold_time if t.name == "Fold" else legs_time
            s.frame_start = -when * FPS
            s.frame_end = s.frame_start + (s.action_frame_end - s.action_frame_start)
        scene.frame_set(0)
        for name in names:
            eye, size = views[name]
            target = Vector((0, -0.08, 0))
            cam.location = target + Vector(eye)
            cam.rotation_euler = (target - cam.location).to_track_quat("-Z", "Y").to_euler()
            cam_data.ortho_scale = size * (1.5 if fold_time < 0.9 else 1.0)
            scene.render.filepath = f"{PREVIEW}/ground_{tag}_{name}.png"
            bpy.ops.render.render(write_still=True)

    shot("flight", 0.0, 0.0, ["top", "under", "side"])
    shot("half", 0.5, 1.0, ["top", "back"])
    shot("land", 0.0, 1.0, ["side", "front"])
    shot("rest", 1.0, 2.0, ["top", "side", "back", "front"])
    for t in tracks:
        s = t.strips[0]
        s.frame_start = 0
        s.frame_end = s.action_frame_end - s.action_frame_start
    scene.objects.unlink(cam) if hasattr(scene.objects, "unlink") else None
    bpy.data.objects.remove(cam)

# ---------------------------------------------------------------- export
bpy.ops.export_scene.gltf(
    filepath=OUT,
    export_format="GLB",
    export_animations=True,
    export_animation_mode="NLA_TRACKS",
    export_morph=True,
    export_morph_normal=True,
    export_skins=True,
    export_yup=True,
)
print("WROTE", OUT)
