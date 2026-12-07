exec(open('/private/tmp/claude-501/s/868179190158/scratchpad/assets_job/common.py').read())

WING_C = [0.0, 0.12, 0.42, 0.8, 1.0, 0.8, 0.42, 0.12]          # chord fractions round the section
WING_U = [0.0, 0.06, 0.21, 0.40, 0.5, 0.60, 0.79, 0.94, 1.0]   # texture u round the section

def wing_mesh(P, side):
    """side=+1 right wing. returns MB in world coords and shoulder position"""
    sh = V(P['shoulder']); b = P['semispan']; keys = P['wing']   # (s, yLE, yTE, z, thick) metres rel. to shoulder
    n = P.get('wing_st', 15)
    ss = [1 - (1 - i / (n - 1)) ** 1.25 for i in range(n)]
    vals = spline(keys, ss)
    rings = []
    for s, (yl, yt, z, th) in zip(ss, vals):
        x = sh.x + s * b
        ch = yl - yt
        ring = []
        for k, c in enumerate(WING_C):
            y = yl - c * ch
            prof = math.sqrt(max(c, 0)) * (1 - c) * 2.2
            camber = math.sin(pi * c) * ch * 0.05
            zz = z + camber + (th * prof if k < 4 else -0.35 * th * prof) if k not in (0, 4) else z + (0 if k == 0 else -ch * 0.02)
            ring.append(V((x, sh.y + y, sh.z + zz)))
        rings.append(ring)
    mb = MB()
    mb.loft(rings, mat=P.get('wing_mat', 0), cap0=True, cap1=True, us=WING_U, vs=ss)
    if side < 0:
        mb.v = [(-p[0], p[1], p[2]) for p in mb.v]
        sh = V((-sh.x, sh.y, sh.z))
    return mb, sh

def bird(name, P, mats):
    """mats: list; indices referenced by P['body_mat'], 'bill_mat', 'eye_mat', 'tail_mat', 'wing_mat'"""
    mb = MB()
    nr = P.get('body_ring', 14); ns = P.get('body_st', 20)
    rings, ys = body_rings(P['body'], ns, nr)
    y0, y1 = ys[0], ys[-1]
    mb.loft(rings, mat=P.get('body_mat', 0), cap0=True, cap1=True, vs=[(y - y0) / (y1 - y0) for y in ys])
    # bill: path + radii (a vertical, b lateral)
    bp = smooth_path(P['bill_path'], P.get('bill_st', 6))
    br = spline(P['bill_r'], np.linspace(0, 1, len(bp)))
    mb.tube(bp, [(r[0], r[1]) for r in br], n=6, mat=P.get('bill_mat', 1), hint=(0, 0, 1), cap0=False, cap1=True)
    if 'bill2' in P:   # extra tube (e.g. hooked tip / second colour)
        for q in P['bill2']:
            bp2 = smooth_path(q['path'], q.get('st', 5)); br2 = spline(q['r'], np.linspace(0, 1, len(bp2)))
            mb.tube(bp2, [(r[0], r[1]) for r in br2], n=6, mat=q['mat'], cap0=False, cap1=True)
    # eyes
    ex, ey, ez = P['eye']; er = P['eye_r']
    for sx in (-1, 1):
        mb.ellipsoid((sx * ex, ey, ez), (er * 0.55, er, er), nu=8, nv=3, mat=P.get('eye_mat', 2))
        if 'eye_ring' in P:
            rr = P['eye_ring']
            mb.ellipsoid((sx * (ex - er * 0.25), ey, ez), (er * 0.5, rr, rr * 0.9), nu=8, nv=3, mat=P.get('eye_ring_mat', 2))
    # tail: stations across x, tips given by keys (xfrac, ytip)
    tb = P['tail_base']; tw = P['tail_w']; tz = P.get('tail_z', 0.0); tt = P.get('tail_th', 0.003)
    nt = P.get('tail_st', 11)
    xs = np.linspace(-1, 1, nt)
    tips = spline(P['tail'], np.abs(xs))[:, 0]
    trings = []
    for xf, yt in zip(xs, tips):
        wroot = P.get('tail_root_w', tw * 0.45)
        x_root = xf * wroot; x_tip = xf * tw
        k = math.sqrt(max(1 - xf * xf, 0.0)) * 0.9 + 0.1
        ym = (tb + yt) / 2; xm = (x_root + x_tip) / 2
        trings.append([V((x_root, tb, tz)), V((xm, ym, tz + tt * k)), V((x_tip, yt, tz - abs(xf) * tt)), V((xm, ym, tz - tt * 0.5 * k))])
    mb.loft(trings, mat=P.get('tail_mat', 0), cap0=True, cap1=True, us=[0, 0.25, 0.5, 0.75, 1], vs=[(x + 1) / 2 for x in xs])
    if 'extra' in P:
        P['extra'](mb)
    root = mb.obj(name, mats)
    for side, nm in ((1, 'r'), (-1, 'l')):
        w, sh = wing_mesh(P, side)
        w.obj('%s_wing_%s' % (name, nm), mats, origin=sh, parent=root)
    return root
