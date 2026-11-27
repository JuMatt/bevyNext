"""USD tree (Megaplants style) to glTF, with the point instancer realized by hand.

Blender imports the instancer as a geometry-nodes point cloud that neither the glTF exporter
nor Convert to Mesh realizes, so the instances are read from `usdcat` text and placed as
linked copies of the prototype meshes.

Usage: blender -b --python usd_to_glb.py -- in.usd out.glb [decimate_ratio] [--trunk R]
An optional ratio below 1 decimates each prototype mesh (the twigs, with their leaves) once
before it is instanced, so a tree of 20 million triangles can be brought to a size the
meshlet builder bakes in memory. `--trunk R` decimates the meshes that are not instanced
(the trunk and main limbs), which carry most of the bark triangles.

Only the `st` UV set is kept (the leaf atlas and the bark tiling); meshes without one, like
the trunk, get a box projection in metres (`BARK_TILE` metres per texture repeat), so the
glTF can carry textured PBR materials."""
import bpy, bmesh, sys, re, subprocess
from mathutils import Matrix, Quaternion, Vector

args = sys.argv[sys.argv.index("--") + 1:]
trunk_ratio = 1.0
if "--trunk" in args:
    at = args.index("--trunk")
    trunk_ratio = float(args[at + 1])
    del args[at:at + 2]
src, dst = args[0], args[1]
ratio = float(args[2]) if len(args) > 2 else 1.0
BARK_TILE = 1.2
text = subprocess.run(["usdcat", src], capture_output=True, text=True).stdout
block = text[text.index('def PointInstancer'):]

def array(name):
    m = re.search(r'\b' + name + r' = \[(.*?)\]\n', block, re.S)
    return m.group(1)

def tuples(body):
    return [tuple(float(v) for v in t.split(',')) for t in re.findall(r'\(([^()]*)\)', body)]

positions = tuples(array('positions'))
orientations = tuples(array('orientations'))
scales = tuples(array('scales'))
proto_indices = [int(v) for v in array('protoIndices').split(',')]
proto_names = re.findall(r'/Prototypes/.*?/([^/>]+)>', re.search(r'rel prototypes = \[(.*?)\]', block, re.S).group(1))
assert len(positions) == len(orientations) == len(scales) == len(proto_indices), "instancer arrays disagree"
print("INSTANCES", len(positions), "PROTOTYPES", proto_names)

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.wm.usd_import(filepath=src)

def top_named(name):
    # The prototype root empty is named exactly like the USD prim
    return bpy.data.objects[name]

def meshes_under(obj):
    out = []
    stack = [obj]
    while stack:
        o = stack.pop()
        if o.type == 'MESH':
            out.append(o)
        stack.extend(o.children)
    return out

instancer = next(o for o in bpy.data.objects if o.type == 'POINTCLOUD')

def decimate(m, r):
    if m.data.users > 1:
        m.data = m.data.copy()
    for mod in list(m.modifiers):
        m.modifiers.remove(mod)
    mod = m.modifiers.new("decimate", 'DECIMATE')
    mod.ratio = r
    mod.use_collapse_triangulate = True
    bpy.context.view_layer.objects.active = m
    bpy.ops.object.modifier_apply(modifier=mod.name)

def keep_st(me):
    for uv in list(me.uv_layers):
        if uv.name != "st":
            me.uv_layers.remove(uv)
    if "st" in me.uv_layers:
        me.uv_layers["st"].active = True
        me.uv_layers["st"].active_render = True
        return True
    return False

def box_uv(o):
    """UVs from the face's dominant axis, in metres over BARK_TILE, v along the height."""
    me = o.data
    bm = bmesh.new()
    bm.from_mesh(me)
    layer = bm.loops.layers.uv.new("st")
    scale = o.matrix_world.to_scale()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in face.loops:
            p = loop.vert.co
            p = Vector((p.x * scale.x, p.y * scale.y, p.z * scale.z))
            # USD trees are Z up in Blender: bark runs along Z
            if az >= ax and az >= ay:
                uv = (p.x, p.y)
            elif ax >= ay:
                uv = (p.y, p.z)
            else:
                uv = (p.x, p.z)
            loop[layer].uv = (uv[0] / BARK_TILE, uv[1] / BARK_TILE)
    bm.to_mesh(me)
    bm.free()

for o in [o for o in bpy.data.objects if o.type == 'MESH']:
    is_prototype = any(o.name == m.name for name in proto_names for m in meshes_under(top_named(name)))
    if not is_prototype and trunk_ratio < 1.0:
        decimate(o, trunk_ratio)
    if not keep_st(o.data):
        box_uv(o)
        keep_st(o.data)
print("UVS kept; trunk decimated to", trunk_ratio)
if ratio < 1.0:
    for name in proto_names:
        for m in meshes_under(top_named(name)):
            decimate(m, ratio)
    print("DECIMATED prototypes to", ratio)
prototypes = []
for name in proto_names:
    root = top_named(name)
    prototypes.append([(m.data, root.matrix_world.inverted() @ m.matrix_world) for m in meshes_under(root)])

collection = instancer.users_collection[0]
placed = 0
for p, q, s, i in zip(positions, orientations, scales, proto_indices):
    basis = Matrix.LocRotScale(Vector(p), Quaternion(q), Vector(s))
    for data, local in prototypes[i]:
        o = bpy.data.objects.new(f"inst_{placed}", data)
        collection.objects.link(o)
        o.parent = instancer
        o.matrix_parent_inverse = Matrix.Identity(4)
        o.matrix_basis = basis @ local
        placed += 1

# Remove the prototype templates and the point cloud itself
for name in proto_names:
    for o in meshes_under(top_named(name)):
        bpy.data.objects.remove(o, do_unlink=True)
instancer.modifiers.clear()
for o in bpy.data.objects:
    for m in list(getattr(o, "modifiers", [])):
        if m.type == 'ARMATURE':
            o.modifiers.remove(m)

polys = sum(len(o.data.polygons) for o in bpy.data.objects if o.type == 'MESH')
print("PLACED", placed, "MESH POLYGONS", polys)
bpy.ops.export_scene.gltf(
    filepath=dst, export_format='GLB', export_apply=False, export_texcoords=True, export_normals=True
)
print("EXPORTED", dst)
