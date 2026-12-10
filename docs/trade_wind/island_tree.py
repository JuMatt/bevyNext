"""Converts a Poly Haven tree (glTF with trunk, branches and leaves materials, e.g. the CC0
`island_tree_01`) into the two-material GLB the `meshlet_forest` bench bakes: `bark` (trunk and
branches, their textures packed side by side into one atlas, UVs remapped) and `leaves`.
The tree is scaled to `height` metres.

Writes `<out_dir>/<name>.glb` and, next to the bench's other textures, the atlas maps
`<name>_bark_{diff,nor_gl,arm}_1k.png` and the leaf maps `<name>_leaf_{albedo,normal,arm}.png`.

Usage: python3 island_tree.py source.gltf out_dir textures_dir name height"""
import json, struct, sys, os
import numpy as np
from PIL import Image

src, out_dir, tex_dir, name, height = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], float(sys.argv[5])
g = json.load(open(src))
base = os.path.dirname(src)
buf = open(os.path.join(base, g["buffers"][0]["uri"]), "rb").read()

def accessor(i, comps):
    a = g["accessors"][i]
    bv = g["bufferViews"][a["bufferView"]]
    off = bv.get("byteOffset", 0) + a.get("byteOffset", 0)
    dtype = {5126: "<f4", 5125: "<u4", 5123: "<u2"}[a["componentType"]]
    return np.frombuffer(buf, dtype=dtype, count=a["count"] * comps, offset=off).reshape(-1, comps) if comps > 1 \
        else np.frombuffer(buf, dtype=dtype, count=a["count"], offset=off).astype(np.uint32)

parts = {}
for p in g["meshes"][0]["primitives"]:
    mat = g["materials"][p["material"]]["name"]
    kind = "leaves" if "leaves" in mat else ("branches" if "branches" in mat else "trunk")
    parts[kind] = (accessor(p["attributes"]["POSITION"], 3).copy(), accessor(p["attributes"]["NORMAL"], 3).copy(),
                   accessor(p["attributes"]["TEXCOORD_0"], 2).copy(), accessor(p["indices"], 1).copy())

# Scale to the wanted height, base at y = 0
top = max(parts[k][0][:, 1].max() for k in parts)
scale = height / top
for k in parts:
    parts[k][0][:] *= scale

# Bark: trunk on the left half of the atlas, branches on the right (u packed into 0.5 each)
tp, tn, tu, ti = parts["trunk"]
bp, bn, bu, bi = parts["branches"]
tu = tu.copy(); tu[:, 0] = tu[:, 0] * 0.5
bu = bu.copy(); bu[:, 0] = 0.5 + bu[:, 0] * 0.5
bark = (np.vstack([tp, bp]), np.vstack([tn, bn]), np.vstack([tu, bu]), np.concatenate([ti, bi + len(tp)]))
leaves = parts["leaves"]

def find_tex(*suffixes):
    """The first texture ending in one of `suffixes` (Poly Haven names a trunk's maps
    `<stem>_<map>`, or `<stem>_trunk_<map>`; its branches' `_branches_` or `_branch_`)."""
    d = os.path.join(base, "textures")
    for suffix in suffixes:
        for f in sorted(os.listdir(d)):
            if f.endswith(suffix):
                return os.path.join(d, f)
    raise SystemExit("missing " + " or ".join(suffixes))

stem = os.path.basename(src).replace("_1k.gltf", "")
for kind, out_name in [("diff", "diff_1k"), ("nor_gl", "nor_gl_1k"), ("arm", "arm_1k")]:
    trunk = Image.open(find_tex(f"{stem}_{kind}_1k.jpg", f"{stem}_trunk_{kind}_1k.jpg")).convert("RGB")
    branch = Image.open(find_tex(f"{stem}_branches_{kind}_1k.jpg", f"{stem}_branch_{kind}_1k.jpg")).convert("RGB")
    atlas = Image.new("RGB", (2048, 1024))
    atlas.paste(trunk.resize((1024, 1024)), (0, 0))
    atlas.paste(branch.resize((1024, 1024)), (1024, 0))
    atlas.save(os.path.join(tex_dir, f"{name}_bark_{out_name}.png"))
for kind, out_name in [("diff", "albedo"), ("nor_gl", "normal"), ("arm", "arm")]:
    Image.open(find_tex(f"{stem}_leaves_{kind}_1k.jpg")).convert("RGB").save(
        os.path.join(tex_dir, f"{name}_leaf_{out_name}.png"))

# GLB: one mesh, two primitives, materials named so the bench tells leaves from bark
blob = bytearray()
views, accessors = [], []
def add(arr, target, comp_type, typ):
    global blob
    while len(blob) % 4:
        blob += b"\0"
    off = len(blob)
    data = arr.astype("<f4" if comp_type == 5126 else "<u4").tobytes()
    blob += data
    views.append({"buffer": 0, "byteOffset": off, "byteLength": len(data), "target": target})
    acc = {"bufferView": len(views) - 1, "componentType": comp_type, "count": int(arr.shape[0]), "type": typ}
    if typ == "VEC3" and comp_type == 5126:
        acc["min"] = arr.min(0).tolist(); acc["max"] = arr.max(0).tolist()
    accessors.append(acc)
    return len(accessors) - 1

prims = []
for i, (p, n, u, idx) in enumerate([bark, leaves]):
    prims.append({
        "attributes": {"POSITION": add(p, 34962, 5126, "VEC3"), "NORMAL": add(n, 34962, 5126, "VEC3"),
                       "TEXCOORD_0": add(u, 34962, 5126, "VEC2")},
        "indices": add(idx, 34963, 5125, "SCALAR"),
        "material": i,
    })
doc = {
    "asset": {"version": "2.0", "generator": "island_tree.py"},
    "scene": 0, "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0, "name": name}],
    "meshes": [{"name": name, "primitives": prims}],
    "materials": [{"name": f"{name}_bark"}, {"name": f"{name}_leaves", "doubleSided": True}],
    "buffers": [{"byteLength": len(blob)}], "bufferViews": views, "accessors": accessors,
}
js = json.dumps(doc).encode()
js += b" " * ((4 - len(js) % 4) % 4)
while len(blob) % 4:
    blob += b"\0"
with open(os.path.join(out_dir, f"{name}.glb"), "wb") as f:
    f.write(struct.pack("<III", 0x46546C67, 2, 12 + 8 + len(js) + 8 + len(blob)))
    f.write(struct.pack("<II", len(js), 0x4E4F534A)); f.write(js)
    f.write(struct.pack("<II", len(blob), 0x004E4942)); f.write(blob)
print(name, "bark tris", len(bark[3]) // 3, "leaf tris", len(leaves[3]) // 3, "scale", round(scale, 2))
