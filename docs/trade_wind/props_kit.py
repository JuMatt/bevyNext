"""Run inside Blender (through the MCP add-on's `execute_code`, or `blender --python`):
converts Poly Haven models (glTF, as downloaded) into the pieces the island's props layer
streams (`examples/3d/meshlet_forest/props.rs`): one `<piece>.mesh` per piece (positions,
normals, UVs, triangles; metres, y up, standing on y = 0 at its middle) for the textures the
caller converts. Leaves drawn with an alpha cut-out are cut into real geometry (and the cut's edge slid onto
the leaf's outline): the cluster renderer draws no cut-outs.

    convert(source_gltf, out_dir, pieces, cut=None, max_tris=None)

`pieces`: {object name in the glTF: piece name}. `cut`: edge length in metres to cut the leaves
out at, with `alpha` the path of the cut-out map (Poly Haven's separate `Alpha` map: its glTF's
JPEG base colour carries none). `max_tris`: decimate above this.

File format: b"TWPM", u32 vertex count, u32 index count, then f32 x 3 positions, f32 x 3
normals, f32 x 2 UVs per vertex, then u32 indices."""
import bpy, bmesh, struct, os
import numpy as np


def _alpha(path):
    """The cut-out map (white = leaf) as (h, w) floats, row 0 at v = 0."""
    image = bpy.data.images.load(path)
    w, h = image.size
    px = np.empty(w * h * 4, dtype=np.float32)
    image.pixels.foreach_get(px)
    return px.reshape(h, w, 4)[:, :, 0]


def _cut(obj, alpha, edge):
    """Subdivides until no edge is longer than `edge`, drops the faces the cut-out hides, and
    merges what stays flat."""
    me = obj.data
    bm = bmesh.new()
    bm.from_mesh(me)
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    for _ in range(12):
        long = [e for e in bm.edges if e.calc_length() > edge]
        if not long:
            break
        bmesh.ops.subdivide_edges(bm, edges=long, cuts=1)
        bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3])
    uv = bm.loops.layers.uv.active
    h, w = alpha.shape
    gone = []
    for f in bm.faces:
        # (the centroid and a point towards each corner: a face goes when most of it is hidden)
        us = [l[uv].uv for l in f.loops]
        cu = sum(u.x for u in us) / len(us)
        cv = sum(u.y for u in us) / len(us)
        hits = 0
        for (pu, pv) in [(cu, cv)] + [((cu + u.x) * 0.5, (cv + u.y) * 0.5) for u in us]:
            x = min(max(int((pu % 1.0) * w), 0), w - 1)
            y = min(max(int((pv % 1.0) * h), 0), h - 1)
            hits += alpha[y, x] >= 0.5
        if hits * 2 < len(us) + 1:
            gone.append(f)
    bmesh.ops.delete(bm, geom=gone, context='FACES')
    # What is left ends in the steps of the triangles that happened to stay. Each vertex still
    # outside the leaf slides along an edge to a neighbour inside it, as far as the cut-out's
    # own outline: the edge of the mesh becomes the edge of the leaf
    def inside(u, v):
        x = min(max(int((u % 1.0) * w), 0), w - 1)
        y = min(max(int((v % 1.0) * h), 0), h - 1)
        return alpha[y, x] >= 0.5
    at = {v: v.link_loops[0][uv].uv.copy() for v in bm.verts if v.link_loops}
    moves = {}
    for v, uvv in at.items():
        if inside(uvv.x, uvv.y):
            continue
        best = None
        for e in v.link_edges:
            o = e.other_vert(v)
            if o in at and inside(at[o].x, at[o].y):
                if best is None or e.calc_length() < best[1]:
                    best = (o, e.calc_length())
        if best is None:
            continue
        o = best[0]
        lo, hi = 0.0, 1.0
        for _ in range(7):
            mid = (lo + hi) * 0.5
            p = uvv.lerp(at[o], mid)
            if inside(p.x, p.y):
                hi = mid
            else:
                lo = mid
        moves[v] = (v.co.lerp(o.co, hi), uvv.lerp(at[o], hi))
    for v, (co, new_uv) in moves.items():
        v.co = co
        for l in v.link_loops:
            l[uv].uv = new_uv
    bmesh.ops.dissolve_limit(bm, angle_limit=0.07, verts=bm.verts[:], edges=bm.edges[:], delimit={'UV', 'SEAM'})
    bmesh.ops.triangulate(bm, faces=bm.faces[:])
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context='VERTS')
    bm.to_mesh(me)
    bm.free()


def _write(obj, path):
    me = obj.data
    me.calc_loop_triangles()
    try:
        me.calc_normals_split()
    except Exception:
        pass
    n = len(me.loops)
    co = np.empty(len(me.vertices) * 3, dtype=np.float32)
    me.vertices.foreach_get('co', co)
    co = co.reshape(-1, 3)
    vi = np.empty(n, dtype=np.int32)
    me.loops.foreach_get('vertex_index', vi)
    try:
        nor = np.empty(n * 3, dtype=np.float32)
        me.corner_normals.foreach_get('vector', nor)
    except Exception:
        nor = np.empty(n * 3, dtype=np.float32)
        me.loops.foreach_get('normal', nor)
    nor = nor.reshape(-1, 3)
    uv = np.empty(n * 2, dtype=np.float32)
    me.uv_layers.active.data.foreach_get('uv', uv)
    uv = uv.reshape(-1, 2)
    tri = np.empty(len(me.loop_triangles) * 3, dtype=np.int32)
    me.loop_triangles.foreach_get('loops', tri)
    # World space, then Blender's z up to y up
    m = np.array(obj.matrix_world)
    pos = co[vi] @ m[:3, :3].T + m[:3, 3]
    nm = np.linalg.inv(m[:3, :3]).T
    nor = nor @ nm.T
    nor /= np.maximum(np.linalg.norm(nor, axis=1, keepdims=True), 1e-9)
    pos = np.stack([pos[:, 0], pos[:, 2], -pos[:, 1]], axis=1)
    nor = np.stack([nor[:, 0], nor[:, 2], -nor[:, 1]], axis=1)
    uv = np.stack([uv[:, 0], 1.0 - uv[:, 1]], axis=1)
    # Standing on y = 0 at its middle
    lo, hi = pos.min(axis=0), pos.max(axis=0)
    pos -= np.array([(lo[0] + hi[0]) * 0.5, lo[1], (lo[2] + hi[2]) * 0.5], dtype=np.float32)
    # One vertex per distinct corner
    key = np.concatenate([np.round(pos, 5), np.round(nor, 3), np.round(uv, 5)], axis=1)
    _, first, inverse = np.unique(key, axis=0, return_index=True, return_inverse=True)
    inverse = inverse.reshape(-1)
    verts = np.concatenate([pos[first], nor[first], uv[first]], axis=1).astype('<f4')
    idx = inverse[tri].astype('<u4')
    with open(path, 'wb') as f:
        f.write(b'TWPM' + struct.pack('<II', len(verts), len(idx)))
        f.write(verts.tobytes())
        f.write(idx.tobytes())
    size = (hi - lo)
    return len(verts), len(idx) // 3, [round(float(s), 3) for s in size]


def convert(source, out_dir, pieces, cut=None, max_tris=None, alpha=None):
    alpha_map = _alpha(alpha) if cut else None
    for o in list(bpy.data.objects):
        bpy.data.objects.remove(o, do_unlink=True)
    bpy.ops.import_scene.gltf(filepath=source)
    report = {}
    for obj in list(bpy.data.objects):
        if obj.type != 'MESH' or obj.name not in pieces:
            continue
        bpy.context.view_layer.objects.active = obj
        if cut:
            _cut(obj, alpha_map, cut)
        if max_tris and len(obj.data.polygons) > max_tris:
            mod = obj.modifiers.new('decimate', 'DECIMATE')
            mod.ratio = max_tris / len(obj.data.polygons)
            bpy.ops.object.select_all(action='DESELECT')
            obj.select_set(True)
            bpy.ops.object.modifier_apply(modifier=mod.name)
        report[pieces[obj.name]] = _write(obj, os.path.join(out_dir, pieces[obj.name] + '.mesh'))
    return report
