"""USD tree (Megaplants style) to glTF, with the point instancer realized by hand.

Blender imports the instancer as a geometry-nodes point cloud that neither the glTF exporter
nor Convert to Mesh realizes, so the instances are read from `usdcat` text and placed as
linked copies of the prototype meshes."""
import bpy, sys, re, subprocess
from mathutils import Matrix, Quaternion, Vector

src, dst = sys.argv[sys.argv.index("--") + 1:]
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
bpy.ops.export_scene.gltf(filepath=dst, export_format='GLB', export_apply=False)
print("EXPORTED", dst)
