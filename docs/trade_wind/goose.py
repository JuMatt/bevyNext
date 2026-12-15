"""The seaplane for free flight: a Grumman G-21A Goose, modelled in Blender from parametric
sections (no hand-made mesh), at its real size, in metres.

The G-21A: length 11.73 m, span 14.95 m, wing 34.8 m2; a deep single-step boat hull with hard
chines, the wing on top of it, two Pratt & Whitney R-985 Wasp Junior radials (nine cylinders,
450 hp) close to the hull on the wing's leading edge, Hamilton Standard two-blade propellers,
fixed floats under the outer wing, the tailplane braced high on the fin, main wheels folding into
the hull's sides, a two-pilot cockpit and a cabin for six. What these dimensions are not given
by (stations, heights, the cockpit) is from photographs and three-view drawings.

Axes: Blender +Y forward (the nose), +Z up, +X the right wing; origin near the centre of
gravity (the wing's quarter chord, mid hull). glTF export turns that into the game's axes (-Z
forward, +Y up).

Parts the game moves are separate objects, each with its origin on its hinge or axis:
`prop_left`, `prop_right` (about their local Y, the thrust axis), `aileron_left`,
`aileron_right`, `elevator`, `rudder`, and in the cockpit `yoke_left`, `yoke_right`, the
levers and the instruments' needles (see `cockpit` below).

Its skin is painted by `goose_textures.py` (colour, roughness and metal, normals, along each
part's own coordinates, which this script gives them); `GOOSE_TEXTURES=folder` says where they
are (without it, flat colours).

Usage: GOOSE_TEXTURES=tex Blender -b --factory-startup -P goose.py -- out.glb [preview.png]"""
import math
import sys

import bmesh
import bpy
import mathutils
from mathutils import Vector

argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
OUT = argv[0] if argv else "/tmp/goose.glb"
PREVIEW = argv[1] if len(argv) > 1 else None

bpy.ops.wm.read_factory_settings(use_empty=True)
scene = bpy.context.scene
import os
TEX = os.environ.get("GOOSE_TEXTURES")
if TEX and not os.path.exists(os.path.join(TEX, "hull_colour.png")):
    print("goose: no textures in", TEX)
    TEX = None

# ------------------------------------------------------------------------------------------------
# Units and frame: stations `s` are metres aft of the bow, heights `h` metres above the keel at its
# lowest. Blender Y = S0 - s, Z = h - H0.
S0, H0 = 4.10, 1.40


def P(x, s, h):
    return Vector((x, S0 - s, h - H0))


def smooth(a, b, v):
    t = min(max((v - a) / (b - a), 0.0), 1.0)
    return t * t * (3.0 - 2.0 * t)


def interp(table, s):
    """Monotone cubic (Fritsch-Carlson) through (s, value) rows."""
    xs = [r[0] for r in table]
    ys = [r[1] for r in table]
    if s <= xs[0]:
        return ys[0]
    if s >= xs[-1]:
        return ys[-1]
    n = len(xs)
    d = [(ys[i + 1] - ys[i]) / (xs[i + 1] - xs[i]) for i in range(n - 1)]
    m = [d[0]] + [0.0 if d[i - 1] * d[i] <= 0 else (d[i - 1] + d[i]) / 2 for i in range(1, n - 1)] + [d[-1]]
    for i in range(n - 1):
        if d[i] == 0:
            m[i] = m[i + 1] = 0.0
        else:
            a, b = m[i] / d[i], m[i + 1] / d[i]
            if a * a + b * b > 9:
                t = 3 / math.sqrt(a * a + b * b)
                m[i], m[i + 1] = t * a * d[i], t * b * d[i]
    i = max(k for k in range(n - 1) if xs[k] <= s)
    h = xs[i + 1] - xs[i]
    t = (s - xs[i]) / h
    t2, t3 = t * t, t * t * t
    return (2 * t3 - 3 * t2 + 1) * ys[i] + (t3 - 2 * t2 + t) * h * m[i] + (-2 * t3 + 3 * t2) * ys[i + 1] + (t3 - t2) * h * m[i + 1]


# ------------------------------------------------------------------------------------------------
# Materials (named: the game finds them by name)

def material(name, color, metallic=0.0, rough=0.5, alpha=1.0, emit=None, double=False):
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    # (one-sided outside; the cockpit's and the glass both ways)
    m.use_backface_culling = not double
    b = m.node_tree.nodes["Principled BSDF"]
    b.inputs["Base Color"].default_value = (*color, 1.0)
    b.inputs["Metallic"].default_value = metallic
    b.inputs["Roughness"].default_value = rough
    if alpha < 1.0:
        b.inputs["Alpha"].default_value = alpha
        for attr, value in (("surface_render_method", "BLENDED"), ("blend_method", "BLEND")):
            if hasattr(m, attr):
                try:
                    setattr(m, attr, value)
                except Exception:
                    pass
    if emit is not None:
        b.inputs["Emission Color"].default_value = (*emit, 1.0)
        b.inputs["Emission Strength"].default_value = 3.0
    m.diffuse_color = (*color, alpha)
    return m


def srgb(r, g, b):
    f = lambda c: (c / 255.0) ** 2.2
    return (f(r), f(g), f(b))


MAT = {
    "paint": material("goose_paint", srgb(236, 233, 224), 0.0, 0.32),            # gloss cream white
    "stripe": material("goose_stripe", srgb(22, 46, 104), 0.0, 0.3),             # deep blue cheatline
    "trim": material("goose_trim", srgb(170, 26, 30), 0.0, 0.32),                # red trim
    "belly": material("goose_belly", srgb(176, 182, 186), 0.15, 0.42),            # grey bottom
    "metal": material("goose_metal", srgb(200, 202, 205), 1.0, 0.28),            # bare aluminium
    "dark_metal": material("goose_dark_metal", srgb(58, 58, 60), 0.9, 0.45),      # engine, hubs
    "exhaust": material("goose_exhaust", srgb(88, 66, 52), 0.8, 0.6),
    "black": material("goose_black", srgb(20, 20, 22), 0.0, 0.55),               # anti-glare, blades
    "prop_tip": material("goose_prop_tip", srgb(240, 190, 20), 0.0, 0.4),
    "rubber": material("goose_rubber", srgb(25, 25, 25), 0.0, 0.85),
    "prop_disc": material("goose_prop_disc", srgb(40, 40, 42), 0.0, 0.5, alpha=0.09, double=True),
    "prop_disc_tip": material("goose_prop_disc_tip", srgb(240, 190, 20), 0.0, 0.5, alpha=0.14, double=True),
    "glass": material("goose_glass", srgb(150, 170, 180), 0.0, 0.05, alpha=0.18, double=True),
    "interior": material("goose_interior", srgb(96, 104, 92), 0.0, 0.7, double=True),  # cockpit grey-green
    "headliner": material("goose_headliner", srgb(128, 136, 122), 0.0, 0.85, double=True),  # cabin roof lining
    "frame": material("goose_frame", srgb(46, 47, 49), 0.3, 0.55, double=True),            # window frames
    "upholstery": material("goose_upholstery", srgb(92, 62, 44), 0.0, 0.8, double=True),  # leather brown
    "panel": material("goose_panel", srgb(44, 45, 47), 0.05, 0.8, double=True),        # instrument panel
    "red_light": material("goose_red_light", srgb(220, 20, 20), 0.0, 0.3, emit=(1.0, 0.05, 0.05)),
    "green_light": material("goose_green_light", srgb(20, 220, 40), 0.0, 0.3, emit=(0.05, 1.0, 0.1)),
    "white_light": material("goose_white_light", srgb(240, 240, 240), 0.0, 0.2, emit=(1.0, 1.0, 1.0)),
}


# ------------------------------------------------------------------------------------------------
# Mesh helpers

def new_object(name, bm, smooth_angle=None):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    o = bpy.data.objects.new(name, me)
    scene.collection.objects.link(o)
    for p in me.polygons:
        p.use_smooth = True
    if smooth_angle is not None:
        bpy.context.view_layer.objects.active = o
        o.select_set(True)
        try:
            bpy.ops.object.shade_smooth_by_angle(angle=math.radians(smooth_angle))
        except Exception:
            pass
        o.select_set(False)
    return o


def mat_index(o, m):
    mats = o.data.materials
    for i, existing in enumerate(mats):
        if existing == m:
            return i
    mats.append(m)
    return len(mats) - 1


def loft(bm, rings, closed=True, uv=None, cap_start=False, cap_end=False, mat_of=None):
    """Quads between consecutive rings of points (same count). `mat_of(i, j)` gives a face's
    material slot (ring i, point j). Returns the vertex rings."""
    vs = [[bm.verts.new(p) for p in ring] for ring in rings]
    n = len(rings[0])
    uv_layer = bm.loops.layers.uv.verify()
    faces = []
    for i in range(len(rings) - 1):
        for j in range(n if closed else n - 1):
            k = (j + 1) % n
            f = bm.faces.new((vs[i][j], vs[i][k], vs[i + 1][k], vs[i + 1][j]))
            if mat_of:
                f.material_index = mat_of(i, j)
            if uv:
                for loop, (a, b) in zip(f.loops, ((i, j), (i, j + 1), (i + 1, j + 1), (i + 1, j))):
                    loop[uv_layer].uv = uv(a, b)
            faces.append(f)
    if cap_start:
        f = bm.faces.new(list(reversed(vs[0])))
        if mat_of:
            f.material_index = mat_of(0, 0)
    if cap_end:
        f = bm.faces.new(vs[-1])
        if mat_of:
            f.material_index = mat_of(len(rings) - 2, 0)
    return vs


def lathe(profile, segments, axis_point, axis, start_dir):
    """Rings of a body of revolution: `profile` is (distance along the axis, radius)."""
    axis = axis.normalized()
    u = start_dir.normalized()
    v = axis.cross(u)
    rings = []
    for (a, r) in profile:
        c = axis_point + axis * a
        rings.append([c + (u * math.cos(2 * math.pi * k / segments) + v * math.sin(2 * math.pi * k / segments)) * r for k in range(segments)])
    return rings


# ------------------------------------------------------------------------------------------------
# The hull. Each station's half section, from the keel round to the top, at fixed parameters:
# keel 0, chine 0.22, the flare over it 0.27, the cheatline 0.40 to 0.46, the widest 0.52, then
# the upper hull to the roof (1.0); windows and the cockpit's glazing fall on fixed parameters too,
# so their edges run along the grid.

STEP = 5.25          # the step, metres aft of the bow
STEP_DEPTH = 0.13
LENGTH = 11.55

KEEL = [(0.0, 1.16), (0.18, 0.80), (0.45, 0.46), (0.9, 0.17), (1.6, 0.03), (2.4, 0.0), (STEP, 0.0)]
KEEL_AFT = [(STEP, STEP_DEPTH), (6.2, 0.32), (7.6, 0.72), (9.0, 1.12), (10.3, 1.46), (11.0, 1.62), (LENGTH, 1.74)]
CHINE_W = [(0.0, 0.10), (0.2, 0.42), (0.55, 0.62), (1.1, 0.73), (1.9, 0.78), (2.8, 0.80), (4.6, 0.80), (STEP, 0.79),
           (6.4, 0.72), (7.8, 0.58), (9.2, 0.42), (10.4, 0.26), (11.1, 0.15), (LENGTH, 0.05)]
CHINE_H = [(0.0, 1.19), (0.2, 0.93), (0.55, 0.66), (1.1, 0.48), (1.9, 0.40), (2.8, 0.37), (STEP, 0.37),
           (6.4, 0.60), (7.8, 0.92), (9.2, 1.24), (10.4, 1.52), (11.1, 1.66), (LENGTH, 1.76)]
WIDE_W = [(0.0, 0.13), (0.2, 0.55), (0.55, 0.73), (1.1, 0.81), (1.9, 0.84), (2.8, 0.845), (4.6, 0.845), (STEP, 0.84),
          (6.4, 0.78), (7.8, 0.64), (9.2, 0.47), (10.4, 0.30), (11.1, 0.18), (LENGTH, 0.06)]
WIDE_H = [(0.0, 1.26), (0.2, 1.14), (0.55, 1.05), (1.1, 1.00), (1.9, 0.99), (STEP, 1.00), (6.4, 1.08), (7.8, 1.22),
          (9.2, 1.40), (10.4, 1.58), (11.1, 1.68), (LENGTH, 1.78)]
TOP = [(0.0, 1.32), (0.12, 1.50), (0.45, 1.66), (0.95, 1.77), (1.30, 1.84), (1.75, 2.01), (2.25, 2.11), (2.8, 2.13),
       (5.0, 2.13), (6.2, 2.06), (7.6, 1.98), (9.2, 1.90), (10.4, 1.86), (11.1, 1.84), (LENGTH, 1.82)]
# The bottom's convexity (m, at the middle of the V) and the upper hull's squareness
BULGE = [(0.0, 0.0), (1.0, 0.03), (STEP, 0.02), (8.0, 0.015), (LENGTH, 0.0)]
SQUARE = [(0.0, 2.0), (1.2, 2.4), (2.4, 2.9), (6.0, 2.9), (9.0, 2.4), (LENGTH, 2.0)]

T_CHINE, T_FLARE, T_STRIPE0, T_STRIPE1, T_WIDE = 0.22, 0.27, 0.40, 0.46, 0.52
# Upper hull: the cockpit's glazing from 0.60 to 0.93 (its frame posts in between), the cabin's
# windows from 0.62 to 0.74; the roof above 0.93
T_GLAZE0, T_GLAZE1 = 0.60, 0.88
T_WIN0, T_WIN1 = 0.62, 0.74


def keel(s):
    return interp(KEEL, s) if s <= STEP else interp(KEEL_AFT, s)


def section(s, ts):
    """Half-section points (x >= 0) at station s for parameters ts, and the height of each."""
    zk = keel(s)
    wc, zc = interp(CHINE_W, s), interp(CHINE_H, s)
    if s > STEP:
        zc = max(zc, zk + 0.18)
    wm, zm = interp(WIDE_W, s), max(interp(WIDE_H, s), zc + 0.12)
    zt = interp(TOP, s)
    bulge = interp(BULGE, s)
    sq = interp(SQUARE, s)
    out = []
    for t in ts:
        if t <= T_CHINE:
            u = t / T_CHINE
            x, z = wc * u, zk + (zc - zk) * u - bulge * math.sin(math.pi * u)
        elif t <= T_FLARE:
            u = (t - T_CHINE) / (T_FLARE - T_CHINE)
            # (the chine flare: a lip out and up)
            x, z = wc + (wm * 0.985 - wc) * math.sin(u * math.pi / 2), zc + 0.10 * u
        elif t <= T_WIDE:
            u = (t - T_FLARE) / (T_WIDE - T_FLARE)
            x, z = wm * (0.985 + 0.015 * math.sin(u * math.pi / 2)), zc + 0.10 + (zm - zc - 0.10) * u
        else:
            u = (t - T_WIDE) / (1.0 - T_WIDE)
            a = u * math.pi / 2
            c, sn = math.cos(a), math.sin(a)
            x = wm * (abs(c) ** (2 / sq))
            z = zm + (zt - zm) * (abs(sn) ** (2 / sq))
        out.append((x, z))
    return out


def hull_stations():
    st = [i * 0.04 for i in range(int(LENGTH / 0.04) + 1)]
    # (edges the grid must have: the step, the glazing's and the cabin windows' ends, the door)
    for e in (STEP - 0.002, STEP + 0.002, 1.32, 1.52, 1.56, 1.76, 1.80, 2.02, 2.06, 2.34,
              3.40, 3.86, 4.12, 4.58, 4.84, 5.30, 5.56, 6.02, 6.62, 7.44):
        st.append(e)
    st = sorted(set(round(v, 4) for v in st if 0.0 <= v <= LENGTH))
    return st


def hull_params():
    ts = [i / 120 for i in range(121)]
    ts += [T_CHINE, T_FLARE, T_STRIPE0, T_STRIPE1, T_WIDE, T_GLAZE0, T_GLAZE1, T_WIN0, T_WIN1, 0.84, 0.975]
    return sorted(set(round(t, 5) for t in ts))


# Openings: (station from, to, t from, to) on each side; the windshield's two panes meet at the
# frame post on the middle (t 0.93 to 1 is roof)
WINDSHIELD = [(1.32, 1.76, T_GLAZE0, 0.975)]
COCKPIT_SIDE = [(1.80, 2.34, T_GLAZE0, 0.84)]
CABIN = [(3.40, 3.86, T_WIN0, T_WIN1), (4.12, 4.58, T_WIN0, T_WIN1), (4.84, 5.30, T_WIN0, T_WIN1), (5.56, 6.02, T_WIN0, T_WIN1)]
OPENINGS = WINDSHIELD + COCKPIT_SIDE + CABIN


def in_opening(s, t):
    return any(a <= s <= b and c <= t <= d for (a, b, c, d) in OPENINGS)


# The main wheels' wells: round holes in the hull's sides forward of the step, low under the wing
# (as on the Goose: the wheel folds up into its well, its outer side at the skin), each a dark cup
WHEEL_S, WHEEL_T = 4.55, 0.454      # the wells' middles: station, section parameter
WELL_R = 0.37                       # the hole's radius over the skin (m)


def _arc_table(s, t0=0.15, t1=0.80, n=650):
    ts = [t0 + (t1 - t0) * k / n for k in range(n + 1)]
    pts = section(s, ts)
    acc = [0.0]
    for (x0, z0), (x1, z1) in zip(pts, pts[1:]):
        acc.append(acc[-1] + math.hypot(x1 - x0, z1 - z0))
    return ts, acc


_WT, _WA = _arc_table(WHEEL_S)


def _arc_at(t):
    """Metres along the wells' section, from its first sample to parameter t."""
    ts, acc = _WT, _WA
    if t <= ts[0]:
        return acc[0] - (ts[0] - t) * 2.0
    if t >= ts[-1]:
        return acc[-1] + (t - ts[-1]) * 2.0
    k = min(max(int((t - ts[0]) / (ts[-1] - ts[0]) * (len(ts) - 1)), 0), len(ts) - 2)
    f = (t - ts[k]) / (ts[k + 1] - ts[k])
    return acc[k] + (acc[k + 1] - acc[k]) * f


def _t_at_arc(a):
    ts, acc = _WT, _WA
    if a <= acc[0]:
        return ts[0]
    if a >= acc[-1]:
        return ts[-1]
    lo, hi = 0, len(acc) - 1
    while hi - lo > 1:
        mid = (lo + hi) // 2
        if acc[mid] < a:
            lo = mid
        else:
            hi = mid
    return ts[lo] + (ts[hi] - ts[lo]) * (a - acc[lo]) / max(acc[hi] - acc[lo], 1e-9)


WELL_ARC = _arc_at(WHEEL_T)


def in_well(s, t, r=WELL_R):
    """Whether a point of the skin (station, parameter) lies within r of a well's middle."""
    ds = s - WHEEL_S
    if abs(ds) > r + 0.05:
        return False
    du = _arc_at(t) - WELL_ARC
    return ds * ds + du * du < r * r


def on_skin(ds, du, side, out=0.0):
    """The skin `ds` metres aft and `du` metres up it from a well's middle (`out` off it)."""
    return hull_point(WHEEL_S + ds, _t_at_arc(WELL_ARC + du), side, out)


def build_hull():
    stations = hull_stations()
    ts = hull_params()
    rings, heights = [], []
    for s in stations:
        half = section(s, ts)
        # full ring: right half from keel to top, then the left half back down (no duplicate at the
        # top and the keel)
        right = [(x, z) for (x, z) in half]
        left = [(-x, z) for (x, z) in reversed(half[1:-1])]
        ring = right + left
        rings.append([P(x, s, z) for (x, z) in ring])
    n = len(rings[0])
    nt = len(ts)
    # parameter of point j on the ring (0 keel .. 1 top .. 0 keel)
    tj = ts + list(reversed(ts[1:-1]))
    side = [1] * nt + [-1] * (nt - 2)
    bm = bmesh.new()
    o_mats = {}
    vs = [[bm.verts.new(p) for p in ring] for ring in rings]
    uv_layer = bm.loops.layers.uv.verify()
    faces_glass = []
    faces_well = []
    for i in range(len(rings) - 1):
        s_mid = 0.5 * (stations[i] + stations[i + 1])
        for j in range(n):
            k = (j + 1) % n
            t_mid = 0.5 * (tj[j] + tj[k])
            f = bm.faces.new((vs[i][j], vs[i][k], vs[i + 1][k], vs[i + 1][j]))
            # (outward: the ring runs keel, right, top, left; faces wound so their normals point out)
            if in_opening(s_mid, t_mid):
                key = "glass"
            elif TEX:
                key = "hull"
            elif t_mid < T_CHINE + 0.012 and s_mid > 0.15:
                key = "belly"
            elif T_STRIPE0 <= t_mid <= T_STRIPE1:
                key = "stripe"
            elif t_mid > T_GLAZE0 - 0.05 and s_mid < 1.30 and t_mid > 0.70 and s_mid > 0.95:
                key = "black"   # the anti-glare panel ahead of the windshield
            else:
                key = "paint"
            f.material_index = o_mats.setdefault(key, len(o_mats))
            for loop, (a, b) in zip(f.loops, ((i, j), (i, k), (i + 1, k), (i + 1, j))):
                loop[uv_layer].uv = ((tj[b] if side[b] > 0 else 2.0 - tj[b]) * 0.5, stations[a] / LENGTH)
            if key == "glass":
                faces_glass.append(f)
            elif in_well(s_mid, t_mid):
                faces_well.append(f)
    # Close the bow and the stern with fans
    for ring_vs, rev in ((vs[0], True), (vs[-1], False)):
        c = bm.verts.new(sum((v.co for v in ring_vs), Vector()) / len(ring_vs))
        for j in range(n):
            a, b = ring_vs[j], ring_vs[(j + 1) % n]
            f = bm.faces.new((c, b, a) if rev else (c, a, b))
            f.material_index = o_mats.setdefault("hull" if TEX else "paint", len(o_mats))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    # The glazing is its own object (glass), so the hull has real openings there
    glass_bm = bmesh.new()
    for f in faces_glass:
        coords = [v.co.copy() for v in f.verts]
        nv = [glass_bm.verts.new(c) for c in coords]
        glass_bm.faces.new(nv)
    bmesh.ops.remove_doubles(glass_bm, verts=glass_bm.verts[:], dist=1e-5)
    bmesh.ops.delete(bm, geom=faces_glass + faces_well, context="FACES_ONLY")
    hull = new_object("hull", bm, smooth_angle=35)
    for key, idx in sorted(o_mats.items(), key=lambda kv: kv[1]):
        # ("hull": the painted skin, put on by `paint_skin`)
        hull.data.materials.append(MAT.get(key, MAT["paint"]))
    glass = new_object("hull_glass", glass_bm)
    glass.data.materials.append(MAT["glass"])
    return hull, glass, stations, ts


hull, hull_glass, STATIONS, TS = build_hull()


def hull_point(s, t, side=1, out=0.0):
    """A point on the hull's surface at station s, parameter t (and `out` metres outside it)."""
    (x, z), = section(s, [t])
    (x2, z2), = section(s, [min(t + 0.004, 1.0)])
    (x1, z1), = section(s, [max(t - 0.004, 0.0)])
    tang = Vector((x2 - x1, z2 - z1)).normalized()
    nrm = Vector((tang.y, -tang.x))
    return P(side * (x + nrm.x * out), s, z + nrm.y * out)


# The cabin's inside: the hull's skin seen from within, from the cockpit's front bulkhead to the
# cabin's rear one (a second skin 2.5 cm in, facing in)
def build_inner_skin():
    stations = [s for s in STATIONS if 0.95 <= s <= 7.6]
    ts = [t for t in TS if t >= T_CHINE * 0.6]
    bm = bmesh.new()
    rings = []
    for s in stations:
        half = section(s, ts)
        pts = []
        for idx, (x, z) in enumerate(half):
            a = half[max(idx - 1, 0)]
            b = half[min(idx + 1, len(half) - 1)]
            tang = Vector((b[0] - a[0], b[1] - a[1]))
            tang = tang.normalized() if tang.length > 1e-9 else Vector((0, 1))
            nrm = Vector((tang.y, -tang.x))
            pts.append((x - nrm.x * 0.025, z - nrm.y * 0.025))
        right = pts
        left = [(-x, z) for (x, z) in reversed(pts[:-1])]
        rings.append([P(x, s, z) for (x, z) in right + left])
    n = len(rings[0])
    tj = ts + list(reversed(ts[:-1]))
    vs = [[bm.verts.new(p) for p in ring] for ring in rings]
    for i in range(len(rings) - 1):
        s_mid = 0.5 * (stations[i] + stations[i + 1])
        for j in range(n - 1):
            t_mid = 0.5 * (tj[j] + tj[j + 1])
            if in_opening(s_mid, t_mid):
                continue
            f = bm.faces.new((vs[i][j], vs[i + 1][j], vs[i + 1][j + 1], vs[i][j + 1]))
            f.material_index = 1 if t_mid > T_GLAZE0 - 0.02 else 0
    # The floor: flat, at 0.42 m over the keel
    floor_h = 0.42
    fs = [s for s in stations if s >= 1.15]
    for i in range(len(fs) - 1):
        w0 = section(fs[i], [T_FLARE])[0][0] - 0.06
        w1 = section(fs[i + 1], [T_FLARE])[0][0] - 0.06
        a, b = P(-w0, fs[i], floor_h), P(w0, fs[i], floor_h)
        c, d = P(w1, fs[i + 1], floor_h), P(-w1, fs[i + 1], floor_h)
        bm.faces.new([bm.verts.new(p) for p in (a, b, c, d)])
    o = new_object("cabin_skin", bm, smooth_angle=40)
    o.data.materials.append(MAT["interior"])
    o.data.materials.append(MAT["headliner"])
    return o


cabin_skin = build_inner_skin()


# Frames round each opening (rubber and aluminium, standing 1 cm proud): rounded corners for the
# cabin windows, posts between the windshield's panes
def frame_ring(s0, s1, t0, t1, side, width=0.026, proud=0.010, corner=0.05, steps=40):
    bm = bmesh.new()
    outer, inner = [], []
    # a rounded rectangle in (s, t) space; t scaled to metres roughly by the section's arc
    for k in range(steps * 4):
        a = 2 * math.pi * k / (steps * 4)
        # superellipse rectangle
        cx, cy = math.cos(a), math.sin(a)
        p = 8.0
        rx = (abs(cx) ** (2 / p)) * (1 if cx >= 0 else -1)
        ry = (abs(cy) ** (2 / p)) * (1 if cy >= 0 else -1)
        s = (s0 + s1) / 2 + rx * (s1 - s0) / 2
        t = (t0 + t1) / 2 + ry * (t1 - t0) / 2
        outer.append(hull_point(s, t, side, proud))
        sw = width / max(s1 - s0, 0.05)
        tw = width / max((t1 - t0) * 3.0, 0.05)
        si = (s0 + s1) / 2 + rx * (s1 - s0) / 2 * (1 - sw)
        ti = (t0 + t1) / 2 + ry * (t1 - t0) / 2 * (1 - tw)
        inner.append(hull_point(si, ti, side, proud))
    vo = [bm.verts.new(p) for p in outer]
    vi = [bm.verts.new(p) for p in inner]
    n = len(vo)
    for k in range(n):
        f = bm.faces.new((vo[k], vo[(k + 1) % n], vi[(k + 1) % n], vi[k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    return bm


def build_frames():
    objs = []
    big = bmesh.new()
    parts = []
    for side in (1, -1):
        for (a, b, c, d) in CABIN:
            parts.append(frame_ring(a, b, c, d, side))
        for (a, b, c, d) in COCKPIT_SIDE + WINDSHIELD:
            parts.append(frame_ring(a, b, c, d, side, width=0.034, corner=0.02))
    for side in (1, -1):
        for (a, b, c, d) in CABIN:
            parts.append(frame_ring(a, b, c, d, side, width=0.03, proud=-0.034))
        for (a, b, c, d) in COCKPIT_SIDE + WINDSHIELD:
            parts.append(frame_ring(a, b, c, d, side, width=0.05, proud=-0.034))
    for part in parts:
        me = bpy.data.meshes.new("tmp")
        part.to_mesh(me)
        part.free()
        big.from_mesh(me)
        bpy.data.meshes.remove(me)
    # the windshield's middle post and the bar between its pane and the side window
    for side in (1, -1):
        for (s, t0, t1) in ((1.78, T_GLAZE0, T_GLAZE1),):
            q = [hull_point(s - 0.02, t0, side, 0.015), hull_point(s + 0.02, t0, side, 0.015),
                 hull_point(s + 0.02, t1, side, 0.015), hull_point(s - 0.02, t1, side, 0.015)]
            big.faces.new([big.verts.new(p) for p in q])
    o = new_object("window_frames", big, smooth_angle=50)
    o.data.materials.append(MAT["frame"])
    return o


frames = build_frames()


# ------------------------------------------------------------------------------------------------
# Airfoils

def naca(t_c, camber=0.0, cpos=0.4, n=36):
    """(x/c, y/c) round a NACA 4-digit-like section, from the trailing edge over the top and back
    under: 2n points, cosine spaced, a closed trailing edge."""
    xs = [0.5 * (1 - math.cos(math.pi * i / n)) for i in range(n + 1)]
    def yt(x):
        return 5 * t_c * (0.2969 * math.sqrt(x) - 0.1260 * x - 0.3516 * x ** 2 + 0.2843 * x ** 3 - 0.1036 * x ** 4)
    def yc(x):
        if camber == 0:
            return 0.0, 0.0
        if x < cpos:
            return camber / cpos ** 2 * (2 * cpos * x - x * x), 2 * camber / cpos ** 2 * (cpos - x)
        return camber / (1 - cpos) ** 2 * ((1 - 2 * cpos) + 2 * cpos * x - x * x), 2 * camber / (1 - cpos) ** 2 * (cpos - x)
    upper, lower = [], []
    for x in xs:
        c, dc = yc(x)
        th = math.atan(dc)
        t = yt(x)
        upper.append((x - t * math.sin(th), c + t * math.cos(th)))
        lower.append((x + t * math.sin(th), c - t * math.cos(th)))
    pts = list(reversed(upper)) + lower[1:-1]
    return pts


def airfoil_part(pts, lo, hi):
    """The part of a closed airfoil between x/c lo and hi, closed with a straight edge at the cut
    (and a rounded nose when `lo` > 0: the control surface's leading edge)."""
    sel = [p for p in pts if lo <= p[0] <= hi]
    return sel


# ------------------------------------------------------------------------------------------------
# The wing: a centre section of constant chord over the hull and the engines, outer panels
# tapering to rounded tips, 2.5 degrees of dihedral outboard, 2 degrees of washout; NACA 23015
# thinning to 23009 at the tip. Ailerons on the outer panels, their own objects.

SPAN = 14.95
HALF = SPAN / 2
ROOT_C = 2.75
TIP_C = 1.55
CENTRE = 2.95           # half-width of the centre section
LE_S = 3.35             # leading edge station at the root
WING_H = 2.30           # the chord line's height over the keel at the root
DIHEDRAL = math.radians(2.5)
AIL0, AIL1 = 4.35, 7.0  # aileron's inner and outer ends (x)
HINGE = 0.74            # its hinge, as a share of the chord


def wing_station(x):
    """Chord, leading edge station, chord-line height, twist (radians), thickness at span x >= 0."""
    if x <= CENTRE:
        c, le, h, tw, th = ROOT_C, LE_S, WING_H, 0.0, 0.15
    else:
        u = (x - CENTRE) / (HALF - CENTRE)
        c = ROOT_C + (TIP_C - ROOT_C) * u
        le = LE_S + (ROOT_C - c) * 0.30      # (the taper mostly on the trailing edge)
        h = WING_H + (x - CENTRE) * math.tan(DIHEDRAL)
        tw = -math.radians(2.0) * u
        th = 0.15 - 0.06 * u
    # the tip rounds off over its last 0.35 m
    r = 0.35
    if x > HALF - r:
        k = (x - (HALF - r)) / r
        f = math.sqrt(max(1 - k * k, 0.0))
        le = le + c * (1 - f) * 0.45
        c = c * max(f, 0.04)
        th = th * max(f, 0.3)
    return c, le, h, tw, th


def wing_ring(x, lo=0.0, hi=1.0, n=40):
    c, le, h, tw, th = wing_station(abs(x))
    pts = naca(th, camber=0.018, cpos=0.25, n=n)
    pts = [p for p in pts if lo - 1e-9 <= p[0] <= hi + 1e-9]
    ring = []
    for (px, py) in pts:
        # chord along -Y (aft), twisted about the quarter chord
        dx, dy = (px - 0.25) * c, py * c
        ca, sa = math.cos(tw), math.sin(tw)
        sx = dx * ca + dy * sa
        sy = -dx * sa + dy * ca
        ring.append(P(x, le + 0.25 * c + sx, h + sy))
    return ring


def build_wing():
    xs = sorted(set([round(v, 4) for v in
        [-HALF + 0.35 * (1 - math.cos(math.pi / 2 * k / 10)) for k in range(11)] +
        [-HALF + 0.35 + (HALF - 0.35) * 2 * k / 120 for k in range(121)] +
        [AIL0, AIL1, -AIL0, -AIL1, CENTRE, -CENTRE] +
        [HALF - 0.35 * (1 - math.cos(math.pi / 2 * k / 10)) for k in range(11)]]))
    xs = [x for x in xs if -HALF + 0.003 <= x <= HALF - 0.003]
    bm = bmesh.new()
    # The wing in three spans per side (in front of the ailerons it is cut at the hinge)
    def span_loft(x_list, lo, hi):
        rings = [wing_ring(x, lo, hi) for x in x_list]
        loft(bm, rings, closed=True)
    inner = [x for x in xs if -AIL0 <= x <= AIL0]
    span_loft(inner, 0.0, 1.0)
    for sgn in (1, -1):
        ail = sorted([x for x in xs if AIL0 <= sgn * x <= AIL1], key=abs)
        span_loft(ail, 0.0, HINGE - 0.01)
        outer = sorted([x for x in xs if sgn * x >= AIL1], key=abs)
        span_loft(outer, 0.0, 1.0)
        # closing ribs at the aileron's ends (the wing's cut faces)
        for x in (sgn * AIL0, sgn * AIL1):
            ring = wing_ring(x, HINGE - 0.01, 1.0)
            bm.faces.new([bm.verts.new(p) for p in ring])
    bmesh.ops.remove_doubles(bm, verts=bm.verts[:], dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("wing", bm, smooth_angle=30)
    o.data.materials.append(MAT["paint"])
    return o


wing = build_wing()


def build_aileron(sgn):
    xs = [AIL0 + (AIL1 - AIL0) * k / 24 for k in range(25)]
    bm = bmesh.new()
    rings = []
    for x in xs:
        rings.append(wing_ring(sgn * x, HINGE, 1.0))
    loft(bm, rings, closed=True, cap_start=True, cap_end=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("aileron_left" if sgn < 0 else "aileron_right", bm, smooth_angle=30)
    o.data.materials.append(MAT["paint"])
    # origin on the hinge line (at its middle)
    c, le, h, tw, th = wing_station((AIL0 + AIL1) / 2)
    hinge = P(sgn * (AIL0 + AIL1) / 2, le + HINGE * c, h)
    me = o.data
    for v in me.vertices:
        v.co -= hinge
    o.location = hinge
    return o


aileron_l, aileron_r = build_aileron(-1), build_aileron(1)


# ------------------------------------------------------------------------------------------------
# The engines: Pratt & Whitney R-985 in a NACA cowl, the nacelle faired back over the wing; nine
# finned cylinders and the nose case seen through the cowl; exhaust stacks; two-blade propellers.

ENGINE_X = 2.36
ENGINE_H = 2.62
PROP_S = 2.05     # propeller plane station
COWL_R = 0.66


MAT["well"] = material("goose_well", srgb(36, 37, 38), 0.2, 0.8, double=True)
MAT["wheel"] = material("goose_wheel", srgb(58, 60, 62), 0.6, 0.42, double=True)
MAT["tyre"] = material("goose_tyre", srgb(31, 31, 32), 0.0, 0.8, double=True)
MAT["lip"] = material("goose_lip", srgb(236, 233, 224), 0.0, 0.32, double=True)
MAT["engine_grey"] = material("goose_engine_grey", srgb(128, 130, 133), 0.85, 0.38)


def tube(bm, p0, p1, r, segments=8, mat=None):
    """A round bar from p0 to p1."""
    axis = p1 - p0
    side = axis.cross(Vector((0, 0, 1)))
    if side.length < 1e-6:
        side = axis.cross(Vector((1, 0, 0)))
    rings = lathe([(0.0, r), (axis.length, r)], segments, p0, axis, side)
    loft(bm, rings, closed=True, cap_start=True, cap_end=True, mat_of=(lambda i, j: mat) if mat is not None else None)


def bar(bm, p0, p1, across, w0, w1, d, mat=None):
    """A flat bar from p0 to p1, `w0` to `w1` wide along `across`, `d` deep."""
    axis = (p1 - p0).normalized()
    deep = axis.cross(across).normalized()
    rings = []
    for (p, w) in ((p0, w0), (p1, w1)):
        rings.append([p + across * (sx * w / 2) + deep * (sy * d / 2) for (sx, sy) in ((1, 1), (-1, 1), (-1, -1), (1, -1))])
    loft(bm, rings, closed=True, cap_start=True, cap_end=True, mat_of=(lambda i, j: mat) if mat is not None else None)


MAT["cowl_lining"] = material("goose_cowl_lining", srgb(40, 40, 42), 0.5, 0.6, double=True)


def build_nacelle(sgn):
    bm = bmesh.new()
    axis_pt = P(sgn * ENGINE_X, PROP_S, ENGINE_H)
    axis = Vector((0, -1, 0))  # aft
    # cowl: lip at 0.30 m behind the prop, widest at 0.55, then the nacelle tapers back over the wing
    outer = [(0.30, 0.56), (0.32, 0.62), (0.36, 0.655), (0.45, COWL_R), (0.75, COWL_R), (1.05, 0.625),
             (1.35, 0.56), (1.65, 0.46), (1.95, 0.33), (2.20, 0.18), (2.36, 0.04)]
    rings = lathe(outer, 48, axis_pt, axis, Vector((1, 0, 0)))
    loft(bm, rings, closed=True, cap_end=True, mat_of=lambda i, j: 1 if i < 3 else 0)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    # the cowl's lining seen in its mouth, a dark sleeve, its own object (not the skin's paint)
    lb = bmesh.new()
    inner = [(0.30, 0.56), (0.36, 0.53), (0.55, 0.52), (0.62, 0.515)]
    loft(lb, list(reversed(lathe(inner, 48, axis_pt, axis, Vector((1, 0, 0))))), closed=True)
    lining = new_object("cowl_lining_left" if sgn < 0 else "cowl_lining_right", lb, smooth_angle=40)
    lining.data.materials.append(MAT["cowl_lining"])
    o = new_object("nacelle_left" if sgn < 0 else "nacelle_right", bm, smooth_angle=40)
    o.data.materials.append(MAT["paint"])
    o.data.materials.append(MAT["stripe"])
    return o


def build_engine(sgn):
    """The engine face behind the cowl's mouth: the grey nose case, nine dark finned cylinders with
    their grey heads, two pushrod tubes each in front of them, the ignition harness's ring round
    the nose case and a lead from it to each cylinder."""
    bm = bmesh.new()
    GREY, DARK, BRIGHT = 0, 1, 2
    c = P(sgn * ENGINE_X, PROP_S, ENGINE_H)
    axis = Vector((0, -1, 0))
    # nose case (reduction gear dome) and crankcase
    dome = [(0.12, 0.0), (0.13, 0.08), (0.16, 0.13), (0.22, 0.16), (0.32, 0.18), (0.42, 0.26), (0.62, 0.27), (0.70, 0.0)]
    loft(bm, lathe(dome, 32, c, axis, Vector((1, 0, 0))), closed=True, mat_of=lambda i, j: GREY)
    # the harness's ring round the nose case
    ring_c = c + axis * 0.44
    for q in range(36):
        a0, a1 = 2 * math.pi * q / 36, 2 * math.pi * (q + 1) / 36
        p0 = ring_c + (Vector((1, 0, 0)) * math.cos(a0) + Vector((0, 0, 1)) * math.sin(a0)) * 0.285
        p1 = ring_c + (Vector((1, 0, 0)) * math.cos(a1) + Vector((0, 0, 1)) * math.sin(a1)) * 0.285
        tube(bm, p0, p1, 0.013, 6, mat=BRIGHT)
    for k in range(9):
        a = 2 * math.pi * k / 9
        d = Vector((math.cos(a), 0, math.sin(a)))
        u = Vector((0, 1, 0))
        v = d.cross(u).normalized()
        base = c + axis * 0.58 + d * 0.21
        for f in range(13):
            r = 0.082 if f % 2 == 0 else 0.066
            r0 = 0.062
            z0 = 0.02 * f
            ring_pts = []
            seg = 16
            for side_r, off in ((r0, z0), (r, z0 + 0.004), (r, z0 + 0.026), (r0, z0 + 0.03)):
                ring_pts.append([base + d * off + (u * math.cos(2 * math.pi * q / seg) + v * math.sin(2 * math.pi * q / seg)) * side_r for q in range(seg)])
            loft(bm, ring_pts, closed=True, mat_of=lambda i, j: DARK)
        # head with its rocker boxes
        head = base + d * 0.26
        hr = [(0.0, 0.085), (0.04, 0.09), (0.09, 0.075), (0.11, 0.0)]
        loft(bm, lathe(hr, 16, head, d, Vector((0, 1, 0))), closed=True, mat_of=lambda i, j: GREY)
        for sx in (-1, 1):
            box = head + d * 0.06 + v * (sx * 0.05) - axis * 0.06
            bar(bm, box - d * 0.03, box + d * 0.03, v, 0.05, 0.05, 0.04, mat=GREY)
            # the pushrod tube, in front of the barrel from the crankcase to the rocker box
            tube(bm, c + axis * 0.47 + d * 0.22 + v * (sx * 0.035), box - axis * 0.01, 0.011, 6, mat=BRIGHT)
        # the plug lead from the harness to the head
        tube(bm, ring_c + d * 0.285, head + d * 0.02 - axis * 0.075, 0.006, 5, mat=DARK)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("engine_left" if sgn < 0 else "engine_right", bm, smooth_angle=50)
    for key in ("engine_grey", "dark_metal", "metal"):
        o.data.materials.append(MAT[key])
    return o


def build_exhaust(sgn):
    bm = bmesh.new()
    # a stack out of the cowl's outboard lower side, pointing aft
    start = P(sgn * (ENGINE_X + 0.46), PROP_S + 1.05, ENGINE_H - 0.36)
    end = P(sgn * (ENGINE_X + 0.52), PROP_S + 1.75, ENGINE_H - 0.40)
    axis = (end - start)
    rings = lathe([(0.0, 0.07), (axis.length, 0.065)], 16, start, axis, Vector((0, 0, 1)))
    loft(bm, rings, closed=True)
    inner = lathe([(axis.length, 0.065), (axis.length - 0.1, 0.055)], 16, start, axis, Vector((0, 0, 1)))
    loft(bm, inner, closed=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("exhaust_left" if sgn < 0 else "exhaust_right", bm, smooth_angle=50)
    o.data.materials.append(MAT["exhaust"])
    return o


def build_prop(sgn):
    """Hub and two blades; origin on the shaft (its local -Y forward, spinning about Y)."""
    bm = bmesh.new()
    centre = P(sgn * ENGINE_X, PROP_S, ENGINE_H)
    mats = {"dark_metal": 0, "black": 1, "prop_tip": 2}
    hb = bmesh.new()
    hub = [(-0.30, 0.0), (-0.28, 0.06), (-0.22, 0.10), (-0.12, 0.13), (0.0, 0.14), (0.10, 0.14), (0.14, 0.0)]
    rings = lathe(hub, 24, Vector((0, 0, 0)), Vector((0, -1, 0)), Vector((1, 0, 0)))
    loft(hb, rings, closed=True)
    bmesh.ops.recalc_face_normals(hb, faces=hb.faces[:])
    ho = new_object("prop_hub_left" if sgn < 0 else "prop_hub_right", hb, smooth_angle=40)
    ho.data.materials.append(MAT["dark_metal"])
    ho.location = centre
    # the disc the blades blur into when they turn fast (the game shows one or the other)
    db = bmesh.new()
    for (r0, r1, slot) in ((0.15, 1.05, 0), (1.05, 1.16, 1)):
        ring0 = [Vector((math.cos(2 * math.pi * k / 64) * r0, 0.02, math.sin(2 * math.pi * k / 64) * r0)) for k in range(64)]
        ring1 = [Vector((math.cos(2 * math.pi * k / 64) * r1, 0.02, math.sin(2 * math.pi * k / 64) * r1)) for k in range(64)]
        v0 = [db.verts.new(q) for q in ring0]
        v1 = [db.verts.new(q) for q in ring1]
        for k in range(64):
            f = db.faces.new((v0[k], v0[(k + 1) % 64], v1[(k + 1) % 64], v1[k]))
            f.material_index = slot
    do = new_object("prop_disc_left" if sgn < 0 else "prop_disc_right", db)
    do.data.materials.append(MAT["prop_disc"])
    do.data.materials.append(MAT["prop_disc_tip"])
    do.location = centre
    R = 1.16
    for b in range(2):
        a0 = math.pi * b
        rings = []
        radii = [0.12 + (R - 0.12) * (k / 30) ** 0.9 for k in range(31)]
        for k, r in enumerate(radii):
            u = (r - 0.12) / (R - 0.12)
            chord = 0.20 + 0.06 * math.sin(u * math.pi * 0.8) - 0.10 * u ** 4
            thick = 0.30 - 0.22 * u if u < 0.2 else 0.11 - 0.06 * u
            if u > 0.96:
                chord *= math.sqrt(max(1 - ((u - 0.96) / 0.04) ** 2, 0.05))
            pitch = math.radians(48 - 30 * u)
            pts = naca(min(thick, 0.3), camber=0.03 if u > 0.15 else 0.0, n=12)
            ring = []
            # blade along the radial direction d, chord in the plane of rotation turned by pitch
            d = Vector((math.cos(a0), 0, math.sin(a0)))
            tang = Vector((0, -1, 0)).cross(d) * sgn
            ax = Vector((0, -1, 0))
            for (px, py) in pts:
                cx = (px - 0.35) * chord
                cy = py * chord
                along = tang * math.cos(pitch) + ax * math.sin(pitch)
                normal = -tang * math.sin(pitch) + ax * math.cos(pitch)
                ring.append(d * r + along * cx + normal * cy)
            rings.append(ring)
        loft(bm, rings, closed=True, cap_end=True, mat_of=lambda i, j, rr=radii: 1 if rr[i] > R - 0.12 else 0)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("prop_left" if sgn < 0 else "prop_right", bm, smooth_angle=40)
    for key in ("black", "prop_tip"):
        o.data.materials.append(MAT[key])
    o.location = centre
    return o


nacelles = [build_nacelle(s) for s in (-1, 1)]
engines = [build_engine(s) for s in (-1, 1)]
exhausts = [build_exhaust(s) for s in (-1, 1)]
props = [build_prop(s) for s in (-1, 1)]


# ------------------------------------------------------------------------------------------------
# Wingtip floats on a pylon and a brace

FLOAT_X = 5.65
FLOAT_S0, FLOAT_L = 3.55, 2.05


def build_float(sgn):
    bm = bmesh.new()
    c_w, le, h, tw, th = wing_station(FLOAT_X)
    top = h - 0.12 - 1.05
    rings = []
    n = 28
    for k in range(41):
        u = k / 40
        s = FLOAT_S0 + FLOAT_L * u
        # plan and depth: a blunt nose, widest at 35 %, a step at 60 %, tapering to a point
        w = 0.24 * math.sin(math.pi * min(u / 0.35, 1.0) / 2) ** 0.6 * (1 - smooth(0.62, 1.0, u) * 0.92)
        depth = 0.42 * math.sin(math.pi * min(u / 0.30, 1.0) / 2) ** 0.7 * (1 - smooth(0.6, 1.0, u) * 0.75)
        step = 0.03 if u > 0.6 else 0.0
        ring = []
        for q in range(n):
            a = 2 * math.pi * q / n
            ca, sa = math.cos(a), math.sin(a)
            x = w * ca
            # V bottom below, round above
            z = (0.35 * depth * sa) if sa > 0 else -(depth * 0.65) * (abs(sa) ** 0.8) * (1 - 0.25 * abs(ca)) + step
            ring.append(P(sgn * FLOAT_X + x, s, top + z))
        rings.append(ring)
    loft(bm, rings, closed=True, cap_start=True, cap_end=True)
    # pylon: a streamlined strut from the float to the wing, and a brace inboard
    def strut(p0, p1, chord=0.16, thick=0.035):
        axis = p1 - p0
        pts = naca(0.22, n=10)
        rings = []
        for k in range(2):
            base = p0 + axis * k
            rings.append([base + Vector((0, -(px - 0.3) * chord, 0)) + Vector((py * thick * 4, 0, 0)) for (px, py) in pts])
        loft(bm, rings, closed=True, cap_start=True, cap_end=True)
    strut(P(sgn * FLOAT_X, FLOAT_S0 + 0.75, top + 0.10), P(sgn * FLOAT_X, FLOAT_S0 + 0.75, h - 0.08))
    strut(P(sgn * FLOAT_X, FLOAT_S0 + 1.10, top + 0.10), P(sgn * (FLOAT_X - 0.95), FLOAT_S0 + 1.10, h - 0.10), chord=0.10)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("float_left" if sgn < 0 else "float_right", bm, smooth_angle=40)
    o.data.materials.append(MAT["paint"])
    return o


floats = [build_float(s) for s in (-1, 1)]


# ------------------------------------------------------------------------------------------------
# The tail: the fin and rudder (hinged at 68 % of the fin's chord), the tailplane on the fin with
# its elevators, two struts under it to the hull

FIN_ROOT_S, FIN_ROOT_C, FIN_ROOT_H = 8.95, 2.45, 1.86
FIN_TOP_S, FIN_TOP_C, FIN_TOP_H = 10.25, 1.05, 4.30
RUDDER_HINGE = 0.68
TAIL_H = 2.55          # the tailplane's chord line over the keel
TAIL_S, TAIL_C, TAIL_SPAN = 10.05, 1.40, 5.60
ELEV_HINGE = 0.66


def fin_station(h):
    u = (h - FIN_ROOT_H) / (FIN_TOP_H - FIN_ROOT_H)
    le = FIN_ROOT_S + (FIN_TOP_S - FIN_ROOT_S) * u
    c = FIN_ROOT_C + (FIN_TOP_C - FIN_ROOT_C) * u
    # rounded top over its last 0.4 m
    if h > FIN_TOP_H - 0.4:
        k = (h - (FIN_TOP_H - 0.4)) / 0.4
        f = math.sqrt(max(1 - k * k, 0.0))
        le = le + c * (1 - f) * 0.5
        c = c * max(f, 0.05)
    return le, c


def fin_ring(h, lo, hi):
    le, c = fin_station(h)
    pts = [p for p in naca(0.11, n=28) if lo - 1e-9 <= p[0] <= hi + 1e-9]
    return [P(py * c, le + px * c, h) for (px, py) in pts]


def build_fin():
    bm = bmesh.new()
    hs = [FIN_ROOT_H - 0.25 + (FIN_TOP_H - FIN_ROOT_H + 0.25 - 0.002) * (k / 50) ** 0.9 for k in range(51)]
    loft(bm, [fin_ring(h, 0.0, RUDDER_HINGE - 0.01) for h in hs], closed=True, cap_end=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    fin = new_object("fin", bm, smooth_angle=30)
    fin.data.materials.append(MAT["paint"])
    bm = bmesh.new()
    loft(bm, [fin_ring(h, RUDDER_HINGE, 1.0) for h in hs], closed=True, cap_start=True, cap_end=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    rudder = new_object("rudder", bm, smooth_angle=30)
    rudder.data.materials.append(MAT["stripe"])
    le, c = fin_station((FIN_ROOT_H + FIN_TOP_H) / 2)
    hinge = P(0, FIN_ROOT_S + RUDDER_HINGE * FIN_ROOT_C, FIN_ROOT_H)
    for v in rudder.data.vertices:
        v.co -= hinge
    rudder.location = hinge
    return fin, rudder


def tail_ring(x, lo, hi):
    u = abs(x) / (TAIL_SPAN / 2)
    c = TAIL_C * (1 - 0.32 * u)
    le = TAIL_S + (TAIL_C - c) * 0.6
    r = 0.25
    if abs(x) > TAIL_SPAN / 2 - r:
        k = (abs(x) - (TAIL_SPAN / 2 - r)) / r
        f = math.sqrt(max(1 - k * k, 0.0))
        le += c * (1 - f) * 0.5
        c *= max(f, 0.05)
    pts = [p for p in naca(0.10, n=24) if lo - 1e-9 <= p[0] <= hi + 1e-9]
    return [P(x, le + px * c, TAIL_H + py * c) for (px, py) in pts]


def build_tailplane():
    xs = [-(TAIL_SPAN / 2 - 0.002) + (TAIL_SPAN - 0.004) * k / 60 for k in range(61)]
    bm = bmesh.new()
    loft(bm, [tail_ring(x, 0.0, ELEV_HINGE - 0.01) for x in xs], closed=True, cap_start=True, cap_end=True)
    # struts from under it to the hull
    for sgn in (1, -1):
        p0 = P(sgn * 1.25, TAIL_S + 0.45, TAIL_H - 0.06)
        p1 = P(sgn * 0.30, TAIL_S - 0.10, 1.55)
        axis = p1 - p0
        pts = naca(0.25, n=8)
        rings = [[p0 + axis * k + Vector((py * 0.12 * 4 * 0.3, -(px - 0.3) * 0.10, 0)) for (px, py) in pts] for k in (0, 1)]
        loft(bm, rings, closed=True, cap_start=True, cap_end=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    tail = new_object("tailplane", bm, smooth_angle=30)
    tail.data.materials.append(MAT["paint"])
    bm = bmesh.new()
    loft(bm, [tail_ring(x, ELEV_HINGE, 1.0) for x in xs], closed=True, cap_start=True, cap_end=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    elevator = new_object("elevator", bm, smooth_angle=30)
    elevator.data.materials.append(MAT["stripe"])
    hinge = P(0, TAIL_S + ELEV_HINGE * TAIL_C, TAIL_H)
    for v in elevator.data.vertices:
        v.co -= hinge
    elevator.location = hinge
    return tail, elevator


fin, rudder = build_fin()
tailplane, elevator = build_tailplane()


# ------------------------------------------------------------------------------------------------
# Wheels in their wells, the tail wheel, lights, the pitot and the radio mast

def build_wheels():
    """The main wheels folded up into their wells, as the Goose's ride: a ribbed tyre, a cast
    wheel of fourteen spokes, its hub cap and bolts, the brake drum behind; the cup of the well
    and its lip. The tail wheel in its fork under the hull's tail."""
    slots = ["tyre", "wheel", "metal", "dark_metal", "well", "lip"]
    T, W, M, D, WL, PT = range(6)
    bm = bmesh.new()
    def at(i, j, m):
        return m
    for side in (1, -1):
        c0 = on_skin(0.0, 0.0, side)
        n0 = (on_skin(0.0, 0.0, side, 0.05) - c0).normalized()
        fwd = Vector((0, 1, 0))
        fwd = (fwd - n0 * n0.dot(fwd)).normalized()
        up = n0.cross(fwd).normalized()
        circle = [2 * math.pi * k / 48 for k in range(48)]
        # the well: a cup 30 cm deep, dark; its lip a raised ring over the hole's edge
        rim = [on_skin(-(WELL_R - 0.015) * math.cos(a), (WELL_R - 0.015) * math.sin(a), side, -0.004) for a in circle]
        back = [p - n0 * 0.30 for p in rim]
        loft(bm, [rim, back], closed=True, mat_of=lambda i, j: WL)
        middle = bm.verts.new(c0 - n0 * 0.30)
        vb = [bm.verts.new(p) for p in back]
        for k in range(48):
            f = bm.faces.new((middle, vb[(k + 1) % 48], vb[k]))
            f.material_index = WL
        lip = []
        for (r, out) in ((WELL_R - 0.026, -0.012), (WELL_R - 0.02, 0.003), (WELL_R + 0.004, 0.0045), (WELL_R + 0.026, 0.0012), (WELL_R + 0.031, -0.001)):
            lip.append([on_skin(-r * math.cos(a), r * math.sin(a), side, out) for a in circle])
        loft(bm, lip, closed=True, mat_of=lambda i, j: PT)
        # the wheel: its axle 6.5 cm in, so the tyre's outer side stands 3 cm out of the skin
        axle = c0 - n0 * 0.065
        tyre = [(-0.07, 0.20), (-0.088, 0.225), (-0.095, 0.26), (-0.092, 0.295), (-0.08, 0.32), (-0.06, 0.334),
                (-0.045, 0.337), (-0.04, 0.332), (-0.033, 0.332), (-0.028, 0.339), (-0.008, 0.340), (-0.004, 0.335),
                (0.004, 0.335), (0.008, 0.340), (0.028, 0.339), (0.033, 0.332), (0.04, 0.332), (0.045, 0.337),
                (0.06, 0.334), (0.08, 0.32), (0.092, 0.295), (0.095, 0.26), (0.088, 0.225), (0.07, 0.20)]
        loft(bm, lathe(tyre, 72, axle, n0, fwd), closed=True, mat_of=lambda i, j: T)
        # the sidewall's raised bead ring
        loft(bm, lathe([(0.0937, 0.278), (0.0975, 0.282), (0.0965, 0.288), (0.0928, 0.29)], 72, axle, n0, fwd), closed=True, mat_of=lambda i, j: T)
        # the rim and its flange, the hub, the brake drum's face behind the spokes
        rim_prof = [(-0.07, 0.20), (-0.06, 0.18), (0.05, 0.178), (0.074, 0.186), (0.083, 0.198), (0.081, 0.206), (0.072, 0.203)]
        loft(bm, lathe(rim_prof, 72, axle, n0, fwd), closed=True, mat_of=lambda i, j: W)
        loft(bm, lathe([(-0.05, 0.085), (0.055, 0.085), (0.064, 0.074)], 32, axle, n0, fwd), closed=True, mat_of=lambda i, j: W)
        loft(bm, lathe([(0.0, 0.085), (0.0, 0.178)], 48, axle, n0, fwd), closed=True, mat_of=lambda i, j: D)
        cap = [(0.064, 0.07), (0.076, 0.068), (0.087, 0.056), (0.095, 0.036), (0.098, 0.012), (0.0985, 0.0)]
        loft(bm, lathe(cap, 32, axle, n0, fwd), closed=True, mat_of=lambda i, j: M)
        # fourteen spokes, dished a little: further out at the hub than at the rim
        for k in range(14):
            a = 2 * math.pi * (k + 0.25) / 14
            d = fwd * math.cos(a) + up * math.sin(a)
            across = n0.cross(d).normalized()
            bar(bm, axle + d * 0.082 + n0 * 0.058, axle + d * 0.181 + n0 * 0.044, across, 0.024, 0.014, 0.012, mat=W)
        # six bolts round the hub cap, the axle's nut
        for k in range(6):
            a = 2 * math.pi * k / 6
            d = fwd * math.cos(a) + up * math.sin(a)
            p = axle + d * 0.075 + n0 * 0.066
            tube(bm, p, p + n0 * 0.012, 0.008, 6, mat=M)
        tube(bm, axle + n0 * 0.096, axle + n0 * 0.112, 0.02, 6, mat=D)
    # The tail wheel: a small ribbed tyre in a fork under the hull's tail, on its castor
    st = 9.55
    kz = keel(st)
    centre = P(0, st, kz - 0.07)
    xa = Vector((1, 0, 0))
    small = [(-0.035, 0.07), (-0.042, 0.085), (-0.044, 0.105), (-0.036, 0.122), (-0.02, 0.13), (0.0, 0.131),
             (0.02, 0.13), (0.036, 0.122), (0.044, 0.105), (0.042, 0.085), (0.035, 0.07)]
    loft(bm, lathe(small, 40, centre, xa, Vector((0, 1, 0))), closed=True, mat_of=lambda i, j: T)
    loft(bm, lathe([(-0.036, 0.07), (-0.03, 0.05), (0.03, 0.05), (0.036, 0.07)], 32, centre, xa, Vector((0, 1, 0))), closed=True, mat_of=lambda i, j: W)
    for sx in (-1, 1):
        p0 = centre + xa * (sx * 0.06)
        p1 = P(sx * 0.06, st - 0.12, kz + 0.06)
        bar(bm, p0, p1, Vector((0, 1, 0)), 0.05, 0.06, 0.014, mat=D)
        tube(bm, centre + xa * (sx * 0.075), centre + xa * (sx * 0.045), 0.02, 8, mat=D)
    bar(bm, P(-0.075, st - 0.12, kz + 0.06), P(0.075, st - 0.12, kz + 0.06), Vector((0, 1, 0)), 0.07, 0.07, 0.03, mat=D)
    tube(bm, P(0, st - 0.12, kz + 0.06), P(0, st - 0.10, kz + 0.25), 0.03, 10, mat=D)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("wheels", bm, smooth_angle=40)
    for key in slots:
        o.data.materials.append(MAT[key])
    return o


wheels = build_wheels()


def build_lights():
    objs = []
    for name, mat, at in (("light_left", "red_light", P(-HALF + 0.05, LE_S + 0.55, wing_station(HALF - 0.1)[2])),
                          ("light_right", "green_light", P(HALF - 0.05, LE_S + 0.55, wing_station(HALF - 0.1)[2])),
                          ("light_tail", "white_light", P(0, FIN_TOP_S + FIN_TOP_C * 0.9, FIN_TOP_H - 0.25))):
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=12, v_segments=8, radius=0.045)
        bmesh.ops.translate(bm, verts=bm.verts[:], vec=at)
        o = new_object(name, bm)
        o.data.materials.append(MAT[mat])
        objs.append(o)
    # pitot under the left wing, the radio mast on the roof
    bm = bmesh.new()
    p0 = P(-4.8, LE_S + 0.3, WING_H + (4.8 - CENTRE) * math.tan(DIHEDRAL) - 0.18)
    rings = lathe([(0.0, 0.012), (0.55, 0.012), (0.56, 0.0)], 8, p0, Vector((0, 1, 0)), Vector((1, 0, 0)))
    loft(bm, rings, closed=True)
    m0 = P(0, 2.55, 2.12)
    rings = lathe([(0.0, 0.03), (0.42, 0.012), (0.43, 0.0)], 8, m0, Vector((0, -0.4, 1)), Vector((1, 0, 0)))
    loft(bm, rings, closed=True)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("pitot_mast", bm, smooth_angle=60)
    o.data.materials.append(MAT["metal"])
    objs.append(o)
    return objs


lights = build_lights()

# ------------------------------------------------------------------------------------------------
# The cockpit. Two pilots side by side, the pilot on the left; the instrument panel under the
# windshield with the basic six before each pilot and the engines' gauges between them; the
# throttles, propeller and mixture levers hanging from the ceiling between the pilots, as on the
# Goose; two control wheels on their columns; rudder pedals; seats. Behind: the cabin's seats.
# The game's cockpit camera sits on the empty `eye_pilot`.

MAT["marking"] = material("goose_marking", srgb(235, 232, 220), 0.0, 0.5, double=True)
MAT["sky"] = material("goose_attitude_sky", srgb(40, 110, 190), 0.0, 0.4)
MAT["ground"] = material("goose_attitude_ground", srgb(110, 70, 36), 0.0, 0.5)
MAT["orange"] = material("goose_orange", srgb(240, 120, 20), 0.0, 0.4)
MAT["knob_red"] = material("goose_knob_red", srgb(180, 20, 20), 0.0, 0.35)
MAT["knob_blue"] = material("goose_knob_blue", srgb(30, 60, 170), 0.0, 0.35)

EYE = (-0.38, 2.18, 1.60)
eye = bpy.data.objects.new("eye_pilot", None)
eye.location = P(*EYE)
scene.collection.objects.link(eye)

# The panel's face: centred at station 1.63, 1.04 m up, leaning back 12 degrees
TILT = math.radians(12)
PO = P(0.0, 1.63, 1.04)
PU = Vector((1, 0, 0))
PV = Vector((0, math.sin(TILT), math.cos(TILT)))
PN = Vector((0, -math.cos(TILT), math.sin(TILT)))     # towards the pilots


def on_panel(u, v, d=0.0):
    return PO + PU * u + PV * v + PN * d


class Parts:
    """Static geometry gathered by material into one mesh."""
    def __init__(self, name):
        self.name = name
        self.bm = bmesh.new()
        self.mats = {}

    def slot(self, key):
        return self.mats.setdefault(key, len(self.mats))

    def quad(self, pts, key):
        f = self.bm.faces.new([self.bm.verts.new(p) for p in pts])
        f.material_index = self.slot(key)
        return f

    def poly(self, pts, key):
        return self.quad(pts, key)

    def box(self, centre, ax, ay, az, key):
        """A box: centre and three half-axis vectors."""
        c = [centre + ax * sx + ay * sy + az * sz for sx in (-1, 1) for sy in (-1, 1) for sz in (-1, 1)]
        vs = [self.bm.verts.new(p) for p in c]
        idx = [(0, 1, 3, 2), (4, 6, 7, 5), (0, 4, 5, 1), (2, 3, 7, 6), (0, 2, 6, 4), (1, 5, 7, 3)]
        for q in idx:
            f = self.bm.faces.new([vs[i] for i in q])
            f.material_index = self.slot(key)

    def tube(self, rings, key, closed=True, cap=False):
        vs = [[self.bm.verts.new(p) for p in ring] for ring in rings]
        n = len(rings[0])
        for i in range(len(rings) - 1):
            for j in range(n if closed else n - 1):
                k = (j + 1) % n
                f = self.bm.faces.new((vs[i][j], vs[i][k], vs[i + 1][k], vs[i + 1][j]))
                f.material_index = self.slot(key)
        if cap:
            for ring, rev in ((vs[0], True), (vs[-1], False)):
                f = self.bm.faces.new(list(reversed(ring)) if rev else ring)
                f.material_index = self.slot(key)

    def disc(self, centre, radius, u, v, key, segments=40, inner=0.0):
        pts = [centre + (u * math.cos(2 * math.pi * k / segments) + v * math.sin(2 * math.pi * k / segments)) * radius for k in range(segments)]
        if inner <= 0:
            f = self.bm.faces.new([self.bm.verts.new(p) for p in pts])
            f.material_index = self.slot(key)
        else:
            ins = [centre + (u * math.cos(2 * math.pi * k / segments) + v * math.sin(2 * math.pi * k / segments)) * inner for k in range(segments)]
            vo = [self.bm.verts.new(p) for p in pts]
            vi = [self.bm.verts.new(p) for p in ins]
            for k in range(segments):
                f = self.bm.faces.new((vo[k], vo[(k + 1) % segments], vi[(k + 1) % segments], vi[k]))
                f.material_index = self.slot(key)

    def text(self, body, at, u, v, size, key, align="CENTER"):
        cu = bpy.data.curves.new("t", "FONT")
        cu.body = body
        cu.size = size
        cu.align_x = align
        cu.align_y = "CENTER"
        ob = bpy.data.objects.new("t", cu)
        scene.collection.objects.link(ob)
        dg = bpy.context.evaluated_depsgraph_get()
        me = ob.evaluated_get(dg).to_mesh()
        n = u.cross(v)
        for poly in me.polygons:
            pts = [at + u * me.vertices[i].co.x + v * me.vertices[i].co.y + n * 0.0004 for i in poly.vertices]
            f = self.bm.faces.new([self.bm.verts.new(q) for q in pts])
            f.material_index = self.slot(key)
        ob.evaluated_get(dg).to_mesh_clear()
        bpy.data.objects.remove(ob)
        bpy.data.curves.remove(cu)

    def finish(self, smooth_angle=40):
        bmesh.ops.remove_doubles(self.bm, verts=self.bm.verts[:], dist=1e-6)
        o = new_object(self.name, self.bm, smooth_angle=smooth_angle)
        for key, idx in sorted(self.mats.items(), key=lambda kv: kv[1]):
            o.data.materials.append(MAT[key])
        return o


def moving(name, build, at, u, v, n):
    """A part the game turns: built in its own frame (x along u, y along v, turning about z = n)
    and placed at `at` with that frame."""
    parts = Parts(name)
    build(parts)
    o = parts.finish(smooth_angle=50)
    m = mathutils.Matrix((u.to_4d(), v.to_4d(), n.to_4d(), Vector((0, 0, 0, 1)))).transposed()
    m.translation = at
    o.matrix_world = m
    return o


panel = Parts("cockpit_panel")
# The panel's slab and its glare shield
hw, top, bottom = 0.70, 0.25, -0.22
panel.box(on_panel(0, (top + bottom) / 2, -0.03), PU * hw, PV * ((top - bottom) / 2), PN * 0.03, "panel")
for k in range(13):
    a0, a1 = k / 13, (k + 1) / 13
    def shield(a, d):
        x = -0.72 + 1.44 * a
        bow = 0.035 * math.sin(math.pi * a)
        return on_panel(x, top + 0.005, 0.0) + PV * 0.0 + Vector((0, -d - bow, 0.035 + bow * 0.4))
    panel.quad([shield(a0, 0.0), shield(a1, 0.0), shield(a1, -0.22), shield(a0, -0.22)], "black")

GAUGES = [
    # name, u, v, radius, kind
    ("airspeed", -0.53, 0.115, 0.043, "airspeed"), ("attitude", -0.38, 0.115, 0.043, "attitude"),
    ("altimeter", -0.23, 0.115, 0.043, "altimeter"), ("turn", -0.53, -0.005, 0.043, "turn"),
    ("heading", -0.38, -0.005, 0.043, "heading"), ("vsi", -0.23, -0.005, 0.043, "vsi"),
    ("rpm_left", -0.085, 0.13, 0.036, "rpm"), ("rpm_right", 0.085, 0.13, 0.036, "rpm"),
    ("mp", 0.0, 0.045, 0.034, "mp"), ("oil_left", -0.09, -0.04, 0.024, "small"),
    ("oil_right", 0.09, -0.04, 0.024, "small"), ("fuel", 0.0, -0.06, 0.026, "fuel"),
    ("cht", -0.09, -0.115, 0.022, "small"), ("clock", 0.09, -0.115, 0.022, "clock"),
    ("airspeed2", 0.23, 0.115, 0.04, "airspeed"), ("altimeter2", 0.38, 0.115, 0.04, "altimeter"),
    ("vsi2", 0.53, 0.115, 0.04, "vsi"), ("suction", 0.30, -0.02, 0.025, "small"), ("amps", 0.46, -0.02, 0.025, "small"),
]


def dial(p, centre_uv, r, kind):
    """A gauge's face: bezel, black face, ticks and figures, the glass over it."""
    c = on_panel(*centre_uv)
    p.disc(c + PN * 0.004, r * 1.18, PU, PV, "dark_metal", inner=r * 0.98)
    # bezel's outer wall
    rings = [[c + PN * d + (PU * math.cos(2 * math.pi * k / 40) + PV * math.sin(2 * math.pi * k / 40)) * r * 1.18 for k in range(40)] for d in (0.0, 0.004)]
    p.tube(rings, "dark_metal")
    if kind != "attitude":
        p.disc(c + PN * 0.0005, r, PU, PV, "panel")
    # ticks round the dial: (from, to) angle in turns, how many, which are long
    spans = {"airspeed": (-0.42, 0.42, 36, 4), "altimeter": (0.0, 1.0, 50, 5), "vsi": (-0.35, 0.35, 28, 4),
             "rpm": (-0.38, 0.38, 30, 5), "mp": (-0.38, 0.38, 25, 5), "small": (-0.25, 0.25, 10, 5),
             "fuel": (-0.25, 0.25, 8, 4), "clock": (0.0, 1.0, 60, 5), "turn": (-0.2, 0.2, 2, 1), "heading": None, "attitude": None}
    sp = spans[kind]
    if sp:
        a0, a1, count, every = sp
        full = abs(a1 - a0 - 1.0) < 1e-6
        for k in range(count + (0 if full else 1)):
            a = a0 + (a1 - a0) * k / count
            ang = math.pi / 2 - 2 * math.pi * a
            d = PU * math.cos(ang) + PV * math.sin(ang)
            t = PU * -math.sin(ang) + PV * math.cos(ang)
            long = k % every == 0
            l0, w = (0.78 if long else 0.86), (0.006 if long else 0.003) * r / 0.043
            q = [c + d * r * l0 + t * w / 2, c + d * r * 0.96 + t * w / 2, c + d * r * 0.96 - t * w / 2, c + d * r * l0 - t * w / 2]
            p.quad([x + PN * 0.0012 for x in q], "marking")
            if long and kind in ("airspeed", "altimeter", "rpm", "vsi", "mp"):
                n = k // every
                label = {"airspeed": str(40 + n * 20), "altimeter": str(n % 10), "rpm": str(n * 5), "vsi": str(abs(n - 3) * 5 if count else n), "mp": str(10 + n * 10)}[kind]
                if kind == "altimeter" and k == count:
                    continue
                p.text(label, c + d * r * 0.62 + PN * 0.0012, PU, PV, r * 0.22, "marking")
    if kind == "heading":
        pass  # its card turns (`heading_card`)
    # the glass over it
    p.disc(c + PN * 0.0045, r * 0.99, PU, PV, "glass")


for name, u, v, r, kind in GAUGES:
    dial(panel, (u, v), r, kind)

# A row of toggle switches under the gauges, each with its placard; the magnetos' keys
for k in range(16):
    u = -0.62 + k * 0.042 if k < 8 else 0.18 + (k - 8) * 0.042
    base = on_panel(u, -0.185, 0.0)
    panel.disc(base + PN * 0.001, 0.008, PU, PV, "metal", segments=12)
    tip = base + PN * 0.022 + PV * 0.006
    for (a, b) in ((base + PU * 0.0025, tip + PU * 0.0018), (base - PU * 0.0025, tip - PU * 0.0018)):
        pass
    panel.quad([base + PU * 0.0025 + PN * 0.001, tip + PU * 0.0018, tip - PU * 0.0018, base - PU * 0.0025 + PN * 0.001], "metal")
    panel.quad([on_panel(u - 0.014, -0.215, 0.0006), on_panel(u + 0.014, -0.215, 0.0006), on_panel(u + 0.014, -0.204, 0.0006), on_panel(u - 0.014, -0.204, 0.0006)], "marking")
for u in (-0.08, 0.08):
    panel.disc(on_panel(u, -0.175, 0.002), 0.018, PU, PV, "dark_metal", segments=24)
    panel.quad([on_panel(u - 0.003, -0.188, 0.012), on_panel(u + 0.003, -0.188, 0.012), on_panel(u + 0.003, -0.162, 0.012), on_panel(u - 0.003, -0.162, 0.012)], "black")

# The needles: white, from the middle to the rim, turning about the panel's normal
NEEDLES = []
for name, u, v, r, kind in GAUGES:
    if kind in ("attitude", "heading"):
        continue
    hands = {"altimeter": [("needle_" + name, 0.88, 0.006), ("needle_" + name + "_short", 0.55, 0.010)],
             "clock": [("needle_" + name, 0.9, 0.004), ("needle_" + name + "_short", 0.6, 0.006)],
             "mp": [("needle_" + name, 0.88, 0.005), ("needle_" + name + "_2", 0.80, 0.005)]}.get(kind, [("needle_" + name, 0.88, 0.006)])
    for k, (nname, length, width) in enumerate(hands):
        def build(p, r=r, length=length, width=width):
            w = width * r / 0.043
            p.quad([Vector((-w, -0.12 * r, 0)), Vector((w, -0.12 * r, 0)), Vector((w * 0.25, length * r, 0)), Vector((-w * 0.25, length * r, 0))], "marking")
            p.disc(Vector((0, 0, 0.0002)), 0.12 * r, Vector((1, 0, 0)), Vector((0, 1, 0)), "black", segments=16)
        NEEDLES.append(moving(nname, build, on_panel(u, v, 0.0025 + 0.0004 * k), PU, PV, PN))


def build_heading(p, r=0.043):
    p.disc(Vector((0, 0, 0)), r * 0.97, Vector((1, 0, 0)), Vector((0, 1, 0)), "panel")
    for k in range(72):
        ang = 2 * math.pi * k / 72
        d = Vector((math.sin(ang), math.cos(ang), 0))
        t = Vector((math.cos(ang), -math.sin(ang), 0))
        long = k % 6 == 0
        l0 = 0.74 if long else 0.84
        w = 0.004 if long else 0.002
        p.quad([d * r * l0 + t * w / 2 + Vector((0, 0, 0.0004)), d * r * 0.95 + t * w / 2 + Vector((0, 0, 0.0004)),
                d * r * 0.95 - t * w / 2 + Vector((0, 0, 0.0004)), d * r * l0 - t * w / 2 + Vector((0, 0, 0.0004))], "marking")
        if k % 18 == 0:
            p.text("NESW"[k // 18], d * r * 0.55 + Vector((0, 0, 0.0004)), t * -1 if False else Vector((math.cos(-ang), math.sin(-ang), 0)) * -1 * -1, Vector((-math.sin(-ang), math.cos(-ang), 0)), r * 0.28, "marking")


heading_card = moving("heading_card", build_heading, on_panel(-0.38, -0.005, 0.0008), PU, PV, PN)


def build_attitude(p, r=0.043):
    """A ball behind the dial's window, sky over ground; the game turns it in pitch and roll."""
    R = r * 1.25
    seg, rings_n = 32, 24
    for i in range(rings_n):
        for j in range(seg):
            def pt(ii, jj):
                th = math.pi * ii / rings_n          # from +y (up) down
                ph = 2 * math.pi * jj / seg
                return Vector((math.sin(th) * math.cos(ph) * R, math.cos(th) * R, math.sin(th) * math.sin(ph) * R))
            q = [pt(i, j), pt(i, j + 1), pt(i + 1, j + 1), pt(i + 1, j)]
            key = "sky" if i < rings_n // 2 else "ground"
            p.quad(q, key)
    # the horizon line and pitch bars on the ball's front (towards +z)
    for deg in (-10, -5, 0, 5, 10):
        el = math.radians(deg * 1.6)
        w = R * (0.55 if deg == 0 else 0.25)
        y, zc = math.sin(el) * R * 1.001, math.cos(el) * R * 1.001
        p.quad([Vector((-w, y - 0.0007, zc)), Vector((w, y - 0.0007, zc)), Vector((w, y + 0.0007, zc)), Vector((-w, y + 0.0007, zc))], "marking")


attitude_ball = moving("attitude_ball", build_attitude, on_panel(-0.38, 0.115, -0.04), PU, PV, PN)


def build_attitude_plane(p, r=0.043):
    # the little aeroplane in front of the ball
    for (x0, x1) in ((-0.62, -0.18), (0.18, 0.62)):
        p.quad([Vector((x0 * r, -0.03 * r, 0)), Vector((x1 * r, -0.03 * r, 0)), Vector((x1 * r, 0.03 * r, 0)), Vector((x0 * r, 0.03 * r, 0))], "orange")
    p.disc(Vector((0, 0, 0.0003)), 0.06 * r, Vector((1, 0, 0)), Vector((0, 1, 0)), "orange", segments=12)


attitude_plane = moving("attitude_plane", build_attitude_plane, on_panel(-0.38, 0.115, 0.002), PU, PV, PN)

# Columns and control wheels: each turns about its column (roll) and slides along it (pitch)
YOKE = {}
for sgn, name in ((-1, "yoke_left"), (1, "yoke_right")):
    col_from = on_panel(sgn * 0.38, -0.18, 0.0)
    col_dir = (PN * 1.0 + PV * 0.10).normalized()
    hub = col_from + col_dir * 0.26

    def build(p):
        # ram's horn: a bar across with the grips turning down and back, a boss in the middle
        rings = []
        for k in range(25):
            a = -1.0 + 2.0 * k / 24
            x = a * 0.17
            y = -0.06 * abs(a) ** 3
            z = -0.02 * a * a
            cen = Vector((x, y, z))
            rad = 0.014 if abs(a) < 0.7 else 0.017
            ring = [cen + Vector((0, math.cos(2 * math.pi * q / 12) * rad, math.sin(2 * math.pi * q / 12) * rad)) for q in range(12)]
            rings.append(ring)
        p.tube(rings, "black", cap=True)
        p.tube([[Vector((math.cos(2 * math.pi * q / 16) * 0.03, math.sin(2 * math.pi * q / 16) * 0.03, d)) for q in range(16)] for d in (-0.02, 0.02)], "dark_metal", cap=True)
        # the column into the panel
        p.tube([[Vector((math.cos(2 * math.pi * q / 12) * 0.018, math.sin(2 * math.pi * q / 12) * 0.018, d)) for q in range(12)] for d in (-0.30, -0.02)], "metal", cap=True)
    YOKE[name] = moving(name, build, hub, PU, col_dir.cross(PU).normalized() * -1, col_dir)

# The engine levers hanging from the ceiling between the pilots: throttles (black knobs), the
# propellers' (blue), the mixtures (red); each swings fore and aft about its pivot in the box
QUAD_S, QUAD_H = 1.95, 1.86
quad_box = Parts("overhead_quadrant")
quad_box.box(P(0, QUAD_S, QUAD_H + 0.035), Vector((0.11, 0, 0)), Vector((0, 0.20, 0)), Vector((0, 0, 0.03)), "panel")
quad_box.finish()
LEVERS = []
for k, (name, x, key) in enumerate((("lever_throttle_left", -0.075, "black"), ("lever_throttle_right", -0.045, "black"),
                                   ("lever_prop_left", -0.012, "knob_blue"), ("lever_prop_right", 0.012, "knob_blue"),
                                   ("lever_mixture_left", 0.045, "knob_red"), ("lever_mixture_right", 0.075, "knob_red"))):
    def build(p, key=key):
        p.tube([[Vector((math.cos(2 * math.pi * q / 8) * 0.004, math.sin(2 * math.pi * q / 8) * 0.004, 0)) + Vector((0, 0, -d)) for q in range(8)] for d in (0.0, 0.13)], "metal", cap=True)
        # knob
        rings = []
        for i in range(9):
            th = math.pi * i / 8
            rings.append([Vector((math.cos(2 * math.pi * q / 12) * math.sin(th) * 0.016, math.sin(2 * math.pi * q / 12) * math.sin(th) * 0.016, -0.13 - 0.016 - math.cos(th) * 0.016)) for q in range(12)])
        p.tube(rings, key)
    LEVERS.append(moving(name, build, P(x, QUAD_S, QUAD_H), Vector((1, 0, 0)), Vector((0, 1, 0)), Vector((0, 0, 1))))

# Pedals, the pedestal between the seats, the compass on the windshield's post
cab = Parts("cockpit_fittings")
for sgn in (-1, 1):
    for side in (-1, 1):
        c = P(sgn * 0.38 + side * 0.09, 1.50, 0.58)
        cab.box(c, Vector((0.035, 0, 0)), Vector((0, 0.012, 0.0)), Vector((0, 0.03, 0.07)).normalized() * 0.07, "dark_metal")
cab.box(P(0, 1.85, 0.62), Vector((0.07, 0, 0)), Vector((0, 0.22, 0)), Vector((0, 0, 0.20)), "panel")
cab.tube([[P(0, 1.66, 1.80) + Vector((math.cos(2 * math.pi * q / 20) * 0.022, 0, math.sin(2 * math.pi * q / 20) * 0.022)) + Vector((0, d, 0)) for q in range(20)] for d in (0.0, -0.035)], "black", cap=True)
cab.finish()


def seat(parts, x, s, h_floor, scale=1.0, key="upholstery"):
    w = 0.23 * scale
    # pan
    parts.box(P(x, s, h_floor + 0.40), Vector((w, 0, 0)), Vector((0, 0.24, 0)), Vector((0, 0, 0.05)), key)
    # back, leaning back 12 degrees
    back = P(x, s + 0.26, h_floor + 0.72)
    lean = math.radians(12)
    parts.box(back, Vector((w, 0, 0)), Vector((0, math.sin(lean), math.cos(lean))) * 0.30, Vector((0, -math.cos(lean), math.sin(lean))) * 0.05, key)
    # legs and frame
    for sx in (-1, 1):
        for ss in (-1, 1):
            parts.box(P(x + sx * (w - 0.02), s + ss * 0.18, h_floor + 0.18), Vector((0.012, 0, 0)), Vector((0, 0.012, 0)), Vector((0, 0, 0.18)), "metal")


seats = Parts("seats")
seat(seats, -0.38, 2.30, 0.42)
seat(seats, 0.38, 2.30, 0.42)
for s_row in (3.63, 4.35, 5.07, 5.79):
    for sgn in (-1, 1):
        seat(seats, sgn * 0.42, s_row, 0.42, scale=0.95, key="upholstery")
# the bulkhead behind the cockpit with its doorway, and the cabin's rear wall
for (s_wall, door) in ((2.75, 0.30), (7.4, 0.0)):
    half = section(s_wall, [T_WIDE])[0][0] - 0.05
    top_h = interp(TOP, s_wall) - 0.06
    if door > 0:
        seats.quad([P(-half, s_wall, 0.42), P(-door, s_wall, 0.42), P(-door, s_wall, top_h), P(-half, s_wall, top_h)], "interior")
        seats.quad([P(door, s_wall, 0.42), P(half, s_wall, 0.42), P(half, s_wall, top_h), P(door, s_wall, top_h)], "interior")
    else:
        seats.quad([P(-half, s_wall, 0.42), P(half, s_wall, 0.42), P(half, s_wall, top_h), P(-half, s_wall, top_h)], "interior")
seats.finish()
panel_obj = panel.finish(smooth_angle=60)



# ------------------------------------------------------------------------------------------------
# The painted skin (`goose_textures.py`): each part's own coordinates, and its textured material

def textured(name, part, coat=0.0, coat_rough=0.06):
    # (no clear coat: in the game it lay over the paint like a white veil, the red pink; the
    # paint's own roughness gives its gloss)
    m = bpy.data.materials.new(name)
    m.use_nodes = True
    m.use_backface_culling = True
    nt = m.node_tree
    b = nt.nodes["Principled BSDF"]
    def image(kind, colour):
        tex = nt.nodes.new("ShaderNodeTexImage")
        img = bpy.data.images.load(os.path.join(TEX, f"{part}_{kind}.png"))
        img.colorspace_settings.name = "sRGB" if colour else "Non-Color"
        img.pack()
        tex.image = img
        return tex
    col = image("colour", True)
    nt.links.new(col.outputs["Color"], b.inputs["Base Color"])
    orm = image("orm", False)
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(orm.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], b.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], b.inputs["Metallic"])
    nrm = image("normal", False)
    nm = nt.nodes.new("ShaderNodeNormalMap")
    nt.links.new(nrm.outputs["Color"], nm.inputs["Color"])
    nt.links.new(nm.outputs["Normal"], b.inputs["Normal"])
    # (`GOOSE_COAT=0`: no clear coat, to compare)
    coat = float(os.environ.get("GOOSE_COAT", coat))
    for key, value in (("Coat Weight", coat), ("Coat Roughness", coat_rough)):
        if key in b.inputs:
            b.inputs[key].default_value = value
    m.diffuse_color = (0.8, 0.1, 0.1, 1.0)
    return m


def set_uv(obj, fn, wrap_u=False):
    """UVs from each loop's vertex: `fn(co) -> (u, v)`; faces across a wrapped u's seam unwrapped."""
    me = obj.data
    uvl = me.uv_layers[0] if me.uv_layers else me.uv_layers.new(name="UVMap")
    for poly in me.polygons:
        uvs = [fn(me.vertices[me.loops[li].vertex_index].co) for li in poly.loop_indices]
        if wrap_u:
            us = [u for u, _ in uvs]
            if max(us) - min(us) > 0.5:
                uvs = [((u + 1.0) if u < 0.5 else u, v) for u, v in uvs]
        for li, uv in zip(poly.loop_indices, uvs):
            uvl.data[li].uv = uv


def use_material(obj, m):
    obj.data.materials.clear()
    obj.data.materials.append(m)
    for poly in obj.data.polygons:
        poly.material_index = 0


def paint_skin():
    if not TEX:
        return
    hull_m = textured("goose_hull", "hull")
    for i, m in enumerate(hull.data.materials):
        if m is not None and m.name != "goose_glass":
            hull.data.materials[i] = hull_m
    # the wing and its ailerons: span across, chord round
    wing_m = textured("goose_wing", "wing")
    def wing_uv(co):
        x = co.x
        c, le, hh, tw, th = wing_station(abs(x))
        xc = min(max((S0 - co.y - le) / max(c, 1e-3), 0.0), 1.0)
        upper = (co.z + H0) > hh
        return ((x + HALF) / SPAN, 0.5 * (1 - xc) if upper else 0.5 + 0.5 * xc)
    for o in (wing, aileron_l, aileron_r):
        mw = o.matrix_world
        set_uv(o, lambda co, mw=mw: wing_uv(mw @ co))
        use_material(o, wing_m)
    # nacelles: round them from the outboard side, along them from the cowl's lip
    nac_m = textured("goose_nacelle", "nacelle")
    for o, sgn in ((nacelles[0], -1), (nacelles[1], 1)):
        def nac_uv(co, sgn=sgn):
            a = (S0 - co.y) - PROP_S
            xr, zr = (co.x - sgn * ENGINE_X) * sgn, co.z - (ENGINE_H - H0)
            return ((math.atan2(zr, xr) / (2 * math.pi)) % 1.0, min(max((a - 0.30) / 2.06, 0.0), 1.0))
        set_uv(o, nac_uv, wrap_u=True)
        use_material(o, nac_m)
    # floats: round them from the top, along them from the nose
    float_m = textured("goose_float", "float")
    for o, sgn in ((floats[0], -1), (floats[1], 1)):
        c_w, le, h, tw, th = wing_station(FLOAT_X)
        zc = h - 0.12 - 1.05 - H0
        def float_uv(co, sgn=sgn, zc=zc):
            xr, zr = (co.x - sgn * FLOAT_X) * sgn, co.z - zc
            return ((math.atan2(xr, zr) / (2 * math.pi) + 0.5) % 1.0, min(max((S0 - co.y - FLOAT_S0) / FLOAT_L, 0.0), 1.0))
        set_uv(o, float_uv, wrap_u=True)
        use_material(o, float_m)
    # fin and rudder: up the height, round the chord
    fin_m = textured("goose_fin", "fin")
    def fin_uv(co):
        h = co.z + H0
        le, c = fin_station(min(max(h, FIN_ROOT_H), FIN_TOP_H - 1e-3))
        xc = min(max((S0 - co.y - le) / max(c, 1e-3), 0.0), 1.0)
        return ((h - (FIN_ROOT_H - 0.25)) / (FIN_TOP_H - FIN_ROOT_H + 0.25), 0.5 * (1 - xc) if co.x >= 0 else 0.5 + 0.5 * xc)
    for o in (fin, rudder):
        mw = o.matrix_world
        set_uv(o, lambda co, mw=mw: fin_uv(mw @ co))
        use_material(o, fin_m)
    # tailplane and elevator: span across, chord round
    tail_m = textured("goose_tail", "tail")
    def tail_uv(co):
        x = co.x
        u = abs(x) / (TAIL_SPAN / 2)
        c = TAIL_C * (1 - 0.32 * min(u, 1.0))
        le = TAIL_S + (TAIL_C - c) * 0.6
        xc = min(max((S0 - co.y - le) / max(c, 1e-3), 0.0), 1.0)
        upper = (co.z + H0) > TAIL_H
        return ((x + TAIL_SPAN / 2) / TAIL_SPAN, 0.5 * (1 - xc) if upper else 0.5 + 0.5 * xc)
    for o in (tailplane, elevator):
        mw = o.matrix_world
        set_uv(o, lambda co, mw=mw: tail_uv(mw @ co))
        use_material(o, tail_m)
    print("goose: skin painted from", TEX)


# The cowls' polished lips, their flaps, the carburettors' scoops, the spinners
MAT["red"] = material("goose_red", srgb(196, 26, 22), 0.0, 0.18)
MAT["chrome"] = material("goose_chrome", srgb(230, 232, 235), 1.0, 0.12)


def build_cowl_details():
    for sgn in (-1, 1):
        axis_pt = P(sgn * ENGINE_X, PROP_S, ENGINE_H)
        axis = Vector((0, -1, 0))
        bm = bmesh.new()
        # the lip: a polished ring round the cowl's mouth
        lip = [(0.285, 0.545), (0.295, 0.585), (0.315, 0.628), (0.345, 0.652), (0.36, 0.657)]
        loft(bm, lathe(lip, 64, axis_pt, axis, Vector((1, 0, 0))), closed=True)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
        o = new_object("cowl_lip_left" if sgn < 0 else "cowl_lip_right", bm, smooth_angle=60)
        o.data.materials.append(MAT["chrome"])
        bm = bmesh.new()
        # cowl flaps: fourteen plates at the cowl's trailing edge, a little open
        for k in range(14):
            a0 = 2 * math.pi * (k + 0.06) / 14
            a1 = 2 * math.pi * (k + 0.94) / 14
            if math.sin(0.5 * (a0 + a1)) > 0.55:
                continue  # (not over the top, where the nacelle runs on over the wing)
            pts = []
            for (ax, r) in ((0.78, COWL_R + 0.002), (0.98, COWL_R + 0.035)):
                for a in (a0, a1):
                    pts.append(axis_pt + axis * ax + (Vector((1, 0, 0)) * math.cos(a) + Vector((0, 0, 1)) * math.sin(a)) * r)
            q = [pts[0], pts[1], pts[3], pts[2]]
            bm.faces.new([bm.verts.new(v) for v in q])
        # the carburettor's scoop on top: a short duct, its mouth forward
        top = axis_pt + Vector((0, 0, 1)) * (COWL_R - 0.02)
        rings = []
        for k, (ax, w, hh) in enumerate(((0.62, 0.11, 0.10), (0.68, 0.12, 0.12), (1.05, 0.11, 0.10), (1.35, 0.05, 0.03))):
            ring = []
            for q in range(16):
                a = 2 * math.pi * q / 16
                ring.append(top + axis * ax + Vector((math.cos(a) * w, 0, max(math.sin(a), -0.2) * hh)))
            rings.append(ring)
        loft(bm, rings, closed=True, cap_end=True)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
        o = new_object("cowl_flaps_left" if sgn < 0 else "cowl_flaps_right", bm, smooth_angle=40)
        o.data.materials.append(MAT["red"])
        # the spinner over the propeller's hub
        bm = bmesh.new()
        dome = [(-0.42, 0.0), (-0.40, 0.06), (-0.34, 0.12), (-0.24, 0.165), (-0.12, 0.185), (0.0, 0.19), (0.06, 0.19), (0.08, 0.0)]
        loft(bm, lathe(dome, 32, Vector((0, 0, 0)), Vector((0, -1, 0)), Vector((1, 0, 0))), closed=True)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
        o = new_object("spinner_left" if sgn < 0 else "spinner_right", bm, smooth_angle=60)
        o.data.materials.append(MAT["red"])
        o.location = axis_pt


build_cowl_details()


def hit(obj, origin, direction, distance=8.0):
    """Where a ray from `origin` along `direction` first meets `obj` (built in place: its frame is
    the world's), and the surface's normal there; None if it misses."""
    ok, loc, nrm, _ = obj.ray_cast(origin, direction.normalized(), distance=distance)
    return (loc, nrm.normalized()) if ok else None


def frame_of(n):
    """Two directions across a normal."""
    a = n.cross(Vector((0, 0, 1)))
    if a.length < 1e-3:
        a = n.cross(Vector((1, 0, 0)))
    a.normalize()
    return a, n.cross(a).normalized()


def build_fine_details():
    """What a close look finds: the radio's wire from the mast to the fin, with its insulators, and
    the loop aerial's housing on the roof (the radio the jazz comes in on); the fuel tanks' caps on
    the wing; the landing light in the left wing's leading edge; the oil coolers' scoops under the
    nacelles; the bow's mooring cleat and the towing eye on the stem; the cabin door's handle."""
    bpy.context.view_layer.update()
    bm = bmesh.new()
    CH, BK, GL, RD, DK, WH = range(6)
    # the wire: from the mast's tip to the fin's leading edge near its top
    m0 = P(0, 2.55, 2.12)
    tip = m0 + Vector((0, -0.4, 1)).normalized() * 0.42
    at_fin = hit(fin, P(0, FIN_TOP_S - 1.5, FIN_TOP_H - 0.12), Vector((0, -1, 0)))
    end = at_fin[0] + Vector((0, 0.01, 0)) if at_fin else P(0, FIN_TOP_S + 0.1, FIN_TOP_H - 0.12)
    tube(bm, tip, end, 0.0045, 6, mat=BK)
    for f in (0.06, 0.94):
        q = tip.lerp(end, f)
        d = (end - tip).normalized()
        tube(bm, q - d * 0.04, q + d * 0.04, 0.012, 8, mat=WH)
    # the loop aerial's teardrop on the roof behind the cockpit
    roof = hit(hull, P(0, 3.25, 3.5), Vector((0, 0, -1)))
    if roof:
        base = roof[0]
        drop = [(-0.24, 0.0), (-0.22, 0.03), (-0.15, 0.06), (-0.04, 0.07), (0.08, 0.06), (0.18, 0.035), (0.24, 0.0)]
        loft(bm, lathe(drop, 20, base + Vector((0, 0, 0.11)), Vector((0, -1, 0)), Vector((1, 0, 0))), closed=True, mat_of=lambda i, j: RD)
        bar(bm, base - Vector((0, 0, 0.01)), base + Vector((0, 0, 0.06)), Vector((0, 1, 0)), 0.16, 0.12, 0.02, mat=RD)
    # fuel caps: two each side, on the wing's top a third back
    for x in (-3.35, -1.45, 1.45, 3.35):
        c, le, h, tw, th = wing_station(abs(x))
        top = hit(wing, P(x, le + 0.32 * c, h + 1.0), Vector((0, 0, -1)))
        if not top:
            continue
        p0, n = top
        a, b = frame_of(n)
        loft(bm, lathe([(0.0, 0.072), (0.006, 0.07), (0.009, 0.055), (0.011, 0.02), (0.0115, 0.0)], 24, p0 - n * 0.002, n, a), closed=True, mat_of=lambda i, j: CH)
        bar(bm, p0 + n * 0.012 - a * 0.035, p0 + n * 0.012 + a * 0.035, b, 0.014, 0.014, 0.008, mat=BK)
    # the landing light in the left wing's leading edge
    c, le, h, tw, th = wing_station(3.75)
    front = hit(wing, P(-3.75, le - 1.0, h + 0.01), Vector((0, -1, 0)))
    if front:
        p0, n = front
        a, b = frame_of(n)
        loft(bm, lathe([(-0.03, 0.10), (0.002, 0.10), (0.004, 0.092), (0.0, 0.085)], 32, p0, n, a), closed=True, mat_of=lambda i, j: CH)
        loft(bm, lathe([(-0.03, 0.085), (-0.03, 0.0)], 32, p0, n, a), closed=True, mat_of=lambda i, j: CH)
        loft(bm, lathe([(-0.004, 0.086), (-0.004, 0.0)], 32, p0, n, a), closed=True, mat_of=lambda i, j: GL)
    # the oil coolers' scoops under the nacelles, behind the cowls
    for sgn, nac in zip((-1, 1), nacelles):
        under = hit(nac, P(sgn * ENGINE_X, PROP_S + 1.05, ENGINE_H - 2.0), Vector((0, 0, 1)))
        if not under:
            continue
        z0 = under[0].z
        rings = []
        for (ds, w, lo, hi) in ((0.92, 0.12, -0.11, 0.03), (0.98, 0.125, -0.115, 0.03), (1.25, 0.11, -0.09, 0.03), (1.55, 0.07, -0.02, 0.03)):
            y = S0 - (PROP_S + ds)
            rings.append([Vector((sgn * ENGINE_X + w * sx, y, z0 + (lo if sz < 0 else hi))) for (sx, sz) in ((1, 1), (-1, 1), (-1, -1), (1, -1))])
        loft(bm, rings, closed=True, cap_start=True, mat_of=lambda i, j: RD)
        # (its mouth dark)
        y = S0 - (PROP_S + 0.925)
        q = [Vector((sgn * ENGINE_X + 0.105 * sx, y, z0 + (0.0 if sz > 0 else -0.095))) for (sx, sz) in ((1, 1), (-1, 1), (-1, -1), (1, -1))]
        f = bm.faces.new([bm.verts.new(v) for v in q])
        f.material_index = BK
    # the bow's mooring cleat, and the towing eye on the stem
    deck = hit(hull, P(0, 0.62, 3.0), Vector((0, 0, -1)))
    if deck:
        p0, n = deck
        bar(bm, p0 + Vector((0, 0.07, 0)), p0 - Vector((0, 0.07, 0)), Vector((1, 0, 0)), 0.045, 0.045, 0.012, mat=CH)
        for sy in (-1, 1):
            post = p0 + Vector((0, 0.025 * sy, 0))
            tube(bm, post, post + n * 0.05, 0.011, 8, mat=CH)
            bar(bm, post + n * 0.05, post + n * 0.05 + Vector((0, 0.06 * sy, 0)), Vector((1, 0, 0)), 0.016, 0.01, 0.014, mat=CH)
    stem = hit(hull, P(0, -1.0, 0.72), Vector((0, -1, 0)))
    if stem:
        p0, n = stem
        a, b = frame_of(n)
        centre = p0 + n * 0.03
        for q in range(16):
            a0, a1 = 2 * math.pi * q / 16, 2 * math.pi * (q + 1) / 16
            tube(bm, centre + (n * math.cos(a0) + Vector((0, 0, 1)) * math.sin(a0)) * 0.028,
                 centre + (n * math.cos(a1) + Vector((0, 0, 1)) * math.sin(a1)) * 0.028, 0.007, 6, mat=CH)
    # the cabin door's handle (left side, aft of the wing)
    p0 = hull_point(7.30, 0.57, -1, 0.0)
    p1 = hull_point(7.30, 0.57, -1, 0.05)
    n = (p1 - p0).normalized()
    along = Vector((0, -1, 0))
    for d in (-0.05, 0.05):
        tube(bm, p0 + along * d, p0 + along * d + n * 0.03, 0.007, 6, mat=CH)
    tube(bm, p0 + along * -0.065 + n * 0.03, p0 + along * 0.065 + n * 0.03, 0.009, 8, mat=CH)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces[:])
    o = new_object("fine_details", bm, smooth_angle=45)
    for key in ("cap", "black", "glass", "red", "dark_metal", "paint"):
        o.data.materials.append(MAT[key])
    return o


# (the small fittings: aluminium worn dull, not a mirror: polished, the caps showed the sky's blue)
MAT["cap"] = material("goose_cap", srgb(176, 178, 182), 0.8, 0.42)
build_fine_details()



# ------------------------------------------------------------------------------------------------
# Skin detail: panel seams and rivet heads as normal maps, drawn along the parts' own parameters
# (the hull's stations and section parameter, the wing's span and chord), so the lines follow the
# structure: frames every 52 cm down the hull and seams along it, the door and the bow hatch; ribs
# every 50 cm along the wing and the spars' lines; rivets 35 mm apart beside every seam.

import numpy as np


def normal_image(name, height, metres_u, metres_v):
    """A tangent-space normal map (OpenGL: +Y up the texture) from a height field in metres,
    `metres_u` and `metres_v` the texture's extent across and up."""
    hgt, wid = height.shape
    du = metres_u / wid
    dv = metres_v / hgt
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) / (2 * du)
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) / (2 * dv)
    n = np.stack([-gx, -gy, np.ones_like(height)], axis=-1)
    n /= np.linalg.norm(n, axis=-1, keepdims=True)
    rgba = np.concatenate([n * 0.5 + 0.5, np.ones((hgt, wid, 1))], axis=-1).astype(np.float32)
    img = bpy.data.images.new(name, width=wid, height=hgt, alpha=False, float_buffer=False)
    img.colorspace_settings.name = "Non-Color"
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    return img


def seam(h, coord, at, width_px, depth):
    """A groove along constant `coord` (an array of each texel's coordinate, in texels) at `at`."""
    d = np.abs(coord - at)
    np.minimum(h, -depth * np.exp(-(d / width_px) ** 2), out=h)


def rivets(h, along, across, at, spacing_px, offset_px, radius_px, height):
    """Rows of rivet heads either side of a seam at `across` == `at`, every `spacing_px` along."""
    for off in (-offset_px, offset_px):
        row = np.abs(across - (at + off)) < radius_px * 1.5
        if not row.any():
            continue
        a = ((along[row] / spacing_px + 0.5) % 1.0 - 0.5) * spacing_px
        c = across[row] - (at + off)
        r2 = (a * a + c * c) / (radius_px * radius_px)
        dome = np.where(r2 < 1.0, height * np.sqrt(np.clip(1.0 - r2, 0.0, 1.0)), 0.0)
        h[row] = np.maximum(h[row], dome)


def grime_image(name, height, extra=None):
    """The paint's shade: 1 on clean paint, less in the seams and round the rivets' heads (the
    dirt that lies in them), times `extra` (stains)."""
    shade = np.clip(1.0 + height * 180.0, 0.72, 1.0) * np.clip(1.0 - np.maximum(height, 0.0) * 60.0, 0.9, 1.0)
    if extra is not None:
        shade = shade * extra
    hgt, wid = height.shape
    rgba = np.concatenate([np.repeat(shade[..., None], 3, axis=-1), np.ones((hgt, wid, 1))], axis=-1).astype(np.float32)
    img = bpy.data.images.new(name, width=wid, height=hgt, alpha=False)
    img.pixels.foreach_set(rgba.ravel())
    img.pack()
    return img


def with_normal_map(obj, img, strength=1.0, grime=None):
    """Gives `obj` its own copies of its materials, each with the normal map (and the grime,
    multiplying its colour)."""
    for i, m in enumerate(obj.data.materials):
        if m is None or m.name in ("goose_glass",):
            continue
        c = m.copy()
        c.name = m.name + "_" + obj.name
        nt = c.node_tree
        bsdf = nt.nodes["Principled BSDF"]
        tex = nt.nodes.new("ShaderNodeTexImage")
        tex.image = img
        nm = nt.nodes.new("ShaderNodeNormalMap")
        nm.inputs["Strength"].default_value = strength
        nt.links.new(tex.outputs["Color"], nm.inputs["Color"])
        nt.links.new(nm.outputs["Normal"], bsdf.inputs["Normal"])
        if grime is not None:
            colour = tuple(bsdf.inputs["Base Color"].default_value)
            g = nt.nodes.new("ShaderNodeTexImage")
            g.image = grime
            mix = nt.nodes.new("ShaderNodeMix")
            mix.data_type = "RGBA"
            mix.blend_type = "MULTIPLY"
            mix.inputs["Factor"].default_value = 1.0
            mix.inputs["A"].default_value = colour
            nt.links.new(g.outputs["Color"], mix.inputs["B"])
            nt.links.new(mix.outputs["Result"], bsdf.inputs["Base Color"])
        obj.data.materials[i] = c


def hull_detail():
    W, H = 2048, 4096          # u across the girth (both sides), v along the hull
    v = np.arange(H, dtype=np.float32)[:, None] + 0.5
    u = np.arange(W, dtype=np.float32)[None, :] + 0.5
    v = np.broadcast_to(v, (H, W))
    u = np.broadcast_to(u, (H, W))
    h = np.zeros((H, W), np.float32)
    px_v = LENGTH / H                      # metres a texel along
    px_u = 6.4 / W                         # about, round both sides
    groove, rivet = 0.0012, 0.0007
    # frames across the hull
    for k in range(1, 22):
        st = 0.40 + k * 0.52
        if abs(st - STEP) < 0.15:
            continue
        seam(h, v, st / LENGTH * H, 0.7, groove)
        rivets(h, u, v, st / LENGTH * H, 0.035 / px_u, 0.012 / px_v, 0.0022 / px_v, rivet)
    # seams along it, both sides (u = t/2 on the right, 1 - t/2 on the left)
    for t in (0.30, 0.40, 0.46, 0.60, 0.77, 0.90):
        for at in (t / 2 * W, (1 - t / 2) * W):
            seam(h, u, at, 0.7, groove)
            rivets(h, v, u, at, 0.035 / px_v, 0.012 / px_u, 0.0022 / px_u, rivet)
    # the door, on the left aft of the wing, and the bow's mooring hatch on top
    def outline(s0, s1, u0, u1):
        inside = (v > s0 / LENGTH * H) & (v < s1 / LENGTH * H) & (u > u0 * W) & (u < u1 * W)
        edge = inside & ~((v > s0 / LENGTH * H + 1.5) & (v < s1 / LENGTH * H - 1.5) & (u > u0 * W + 1.5) & (u < u1 * W - 1.5))
        h[edge] = -groove * 1.6
    outline(6.62, 7.44, 1 - 0.74 / 2, 1 - 0.40 / 2)
    outline(0.35, 0.85, 0.44, 0.56)
    img = normal_image("goose_hull_normal", h, 6.4, LENGTH)
    # a waterline's stain along both sides, a little above the chines, and its fading
    tt = np.minimum(u / W, 1.0 - u / W) * 2.0
    stain = 1.0 - 0.10 * np.exp(-((tt - 0.255) / 0.012) ** 2) - 0.04 * np.exp(-((tt - 0.24) / 0.04) ** 2)
    with_normal_map(hull, img, grime=grime_image("goose_hull_grime", h, stain))


def wing_detail():
    W, H = 4096, 1024          # u along the span, v round the chord (upper TE 0, LE 0.5, lower TE 1)
    v = np.broadcast_to(np.arange(H, dtype=np.float32)[:, None] + 0.5, (H, W))
    u = np.broadcast_to(np.arange(W, dtype=np.float32)[None, :] + 0.5, (H, W))
    h = np.zeros((H, W), np.float32)
    px_u = SPAN / W
    px_v = 2 * ROOT_C / H
    groove, rivet = 0.0012, 0.0007
    for k in range(-14, 15):
        x = k * 0.5
        at = (x + HALF) / SPAN * W
        seam(h, u, at, 0.6, groove)
        rivets(h, v, u, at, 0.035 / px_v, 0.012 / px_u, 0.0022 / px_u, rivet)
    for xc in (0.12, 0.45, 0.70):
        for at in ((0.5 * (1 - xc)) * H, (0.5 + 0.5 * xc) * H):
            seam(h, v, at, 0.6, groove)
            rivets(h, u, v, at, 0.035 / px_u, 0.012 / px_v, 0.0022 / px_v, rivet)
    img = normal_image("goose_wing_normal", h, SPAN, 2 * ROOT_C)
    # The wing's UVs from its points: span across, chord round
    me = wing.data
    uvl = me.uv_layers.new(name="UVMap") if not me.uv_layers else me.uv_layers[0]
    for poly in me.polygons:
        for li in poly.loop_indices:
            co = me.vertices[me.loops[li].vertex_index].co
            x = co.x
            c, le, hh, tw, th = wing_station(abs(x))
            s_ = S0 - co.y
            xc = min(max((s_ - le) / max(c, 1e-3), 0.0), 1.0)
            upper = (co.z + H0) > hh
            uvl.data[li].uv = ((x + HALF) / SPAN, 0.5 * (1 - xc) if upper else 0.5 + 0.5 * xc)
    with_normal_map(wing, img, grime=grime_image("goose_wing_grime", h))


if TEX:
    paint_skin()
else:
    hull_detail()
    wing_detail()


def hull_x(s, z):
    """The hull's half-width at station s and height z on its side (bisecting its parameter)."""
    lo, hi = T_FLARE, 0.85
    for _ in range(40):
        mid = 0.5 * (lo + hi)
        (x, zz), = section(s, [mid])
        if zz < z:
            lo = mid
        else:
            hi = mid
    return section(s, [0.5 * (lo + hi)])[0][0]


def registration(text="F-OTWD", s0=7.55, height=0.30):
    """The aircraft's mark on both sides of the rear hull, each letter's points laid onto the skin."""
    bm = bmesh.new()
    cu = bpy.data.curves.new("reg", "FONT")
    cu.body = text
    cu.size = height
    cu.align_y = "CENTER"
    ob = bpy.data.objects.new("reg", cu)
    scene.collection.objects.link(ob)
    dg = bpy.context.evaluated_depsgraph_get()
    me = ob.evaluated_get(dg).to_mesh()
    zc = interp(WIDE_H, s0 + 0.8) + 0.06
    for side in (1, -1):
        for poly in me.polygons:
            pts = []
            for i in poly.vertices:
                a, b = me.vertices[i].co.x, me.vertices[i].co.y
                # (reading towards the nose on the right side, towards the tail on the left)
                st = s0 + (1.55 - a if side > 0 else a)
                z = zc + b
                x = hull_x(st, z) + 0.004
                pts.append(P(side * x, st, z))
            if side < 0:
                pts.reverse()
            bm.faces.new([bm.verts.new(q) for q in pts])
    ob.evaluated_get(dg).to_mesh_clear()
    bpy.data.objects.remove(ob)
    bpy.data.curves.remove(cu)
    o = new_object("registration", bm)
    o.data.materials.append(MAT["stripe"])
    return o


if not TEX:
    registration()

# ------------------------------------------------------------------------------------------------
# Everything under one root, then out

root = bpy.data.objects.new("goose", None)
scene.collection.objects.link(root)
for o in list(scene.collection.objects):
    if o is not root and o.parent is None:
        o.parent = root

stats = (sum(len(o.data.polygons) for o in scene.objects if o.type == "MESH"))
print(f"goose: {len([o for o in scene.objects if o.type == 'MESH'])} parts, {stats} faces")

bpy.ops.export_scene.gltf(filepath=OUT, export_format="GLB", export_yup=True, export_apply=False, export_tangents=True)
print("goose: written", OUT)

if PREVIEW:
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE" if TEX else "MATERIAL"
    scene.display.shading.show_cavity = True
    scene.display.shading.show_object_outline = False
    scene.render.resolution_x = 1400
    scene.render.resolution_y = 900
    cam_data = bpy.data.cameras.new("cam")
    cam = bpy.data.objects.new("cam", cam_data)
    scene.collection.objects.link(cam)
    scene.camera = cam
    shots = {
        "side": ((30, 0, 0.3), (0, 0, 0.3), "ORTHO", 13.5),
        "top": ((0, -0.5, 30), (0, -0.5, 0), "ORTHO", 16.5),
        "front": ((0, 30, 0.6), (0, 0, 0.6), "ORTHO", 16.5),
        "three": ((11, 13, 5), (0, -1.0, 0.4), "PERSP", 0),
        "rear": ((-9, -16, 4), (0, -1.0, 0.6), "PERSP", 0),
        "nose": ((3.2, 7.5, 1.4), (0, 2.0, 0.6), "PERSP", 0),
        "cockpit": (tuple(P(*EYE)), tuple(P(EYE[0] + 0.05, 1.0, 1.36)), "PERSP", -1),
        "panel": (tuple(P(-0.15, 2.05, 1.45)), tuple(P(-0.15, 1.6, 1.02)), "PERSP", -2),
        "wheel": (tuple(P(2.3, 4.0, 0.75)), tuple(P(0.8, 4.55, 0.86)), "PERSP", 0),
        "wheel_low": (tuple(P(1.9, 5.6, 0.2)), tuple(P(0.8, 4.55, 0.86)), "PERSP", 0),
        "wheel_graze": (tuple(P(1.25, 3.05, 0.95)), tuple(P(0.86, 4.55, 0.86)), "PERSP", 0),
        "tailwheel": (tuple(P(1.2, 8.6, 0.6)), tuple(P(0, 9.55, 1.15)), "PERSP", 0),
        "engine": (tuple(P(ENGINE_X + 1.6, PROP_S - 3.2, ENGINE_H + 0.5)), tuple(P(ENGINE_X, PROP_S + 0.3, ENGINE_H)), "PERSP", 0),
        "tail": (tuple(P(2.5, 12.6, 2.6)), tuple(P(0, 9.8, 2.2)), "PERSP", 0),
    }
    for name, (pos, target, kind, scale) in shots.items():
        cam.location = pos
        d = Vector(target) - Vector(pos)
        cam.rotation_euler = d.to_track_quat("-Z", "Y").to_euler()
        cam_data.type = kind
        cam_data.clip_start = 0.01
        if kind == "ORTHO":
            cam_data.ortho_scale = scale
        elif scale == -1:
            cam_data.lens = 18
        elif scale == -2:
            cam_data.lens = 28
        else:
            cam_data.lens = 35
        path = PREVIEW.replace(".png", f"_{name}.png")
        scene.render.filepath = path
        bpy.ops.render.render(write_still=True)
    print("goose: previews", PREVIEW)
