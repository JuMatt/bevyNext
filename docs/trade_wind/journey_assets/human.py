# simple, correctly proportioned people for the canoe crew. exec after common.py
# person-local frame: feet/seat reference at the origin, facing +Y, Z up, right hand towards +X.
SKINUV = (0.03, 0.03)
M_SKIN, M_HAIR, M_CLOTH, M_GREEN, M_FLOWER, M_WOOD, M_CLOTH2 = range(7)


def face_tex(skin, seed=0, lip='5e2f28', n=256, aged=False):
    vv, uu = np.mgrid[0:n, 0:n] / n
    phi = (uu - 0.5) * 2 * pi; t = vv * 2 - 1
    sk = np.array(hexc(skin), np.float32)
    img = np.zeros((n, n, 3), np.float32) + sk
    img = img * (0.94 + 0.12 * fbm(n, 6, 6, 3, seed))[..., None]
    front = 1 - sstep(0.9, 1.5, np.abs(phi))
    # soft shading: eye sockets, under the nose, under the lower lip, cheeks a little warmer
    for sg in (-1, 1):
        ex = 0.40 * sg
        sock = np.exp(-(((phi - ex) / 0.22) ** 2 + ((t - 0.05) / 0.11) ** 2))
        img = img * (1 - 0.22 * sock)[..., None]
        chk = np.exp(-(((phi - 0.55 * sg) / 0.25) ** 2 + ((t + 0.3) / 0.18) ** 2))
        img = lerp3(img, sk * np.array([1.12, 0.92, 0.85], np.float32), chk * 0.35)
    img = img * (1 - 0.25 * np.exp(-((phi / 0.2) ** 2 + ((t + 0.43) / 0.035) ** 2)))[..., None]
    img = img * (1 - 0.18 * np.exp(-((phi / 0.3) ** 2 + ((t + 0.68) / 0.04) ** 2)))[..., None]
    if aged:
        wr = fbm(n, 3, 40, 2, seed + 5)
        img = img * (1 - 0.18 * sstep(0.55, 0.8, wr) * front)[..., None]
    for sg in (-1, 1):
        ex = 0.40 * sg
        de = ((phi - ex) / 0.150) ** 2 + ((t - 0.02) / 0.050) ** 2
        img = lerp3(img, (0.90, 0.87, 0.82), sstep(1.0, 0.75, de))                 # eye white
        di = ((phi - ex) / 0.072) ** 2 + ((t - 0.022) / 0.054) ** 2
        img = lerp3(img, hexc('20120c'), sstep(1.0, 0.75, di) * (de < 1.0))        # iris
        dp = ((phi - ex) / 0.03) ** 2 + ((t - 0.022) / 0.024) ** 2
        img = lerp3(img, (0.02, 0.02, 0.02), sstep(1.0, 0.6, dp))
        img = lerp3(img, (0.95, 0.95, 0.95), sstep(1.0, 0.3, ((phi - ex - 0.025) / 0.012) ** 2 + ((t - 0.04) / 0.012) ** 2))
        lid = 0.02 + 0.050 * np.sqrt(np.clip(1 - ((phi - ex) / 0.155) ** 2, 0, 1))
        img = lerp3(img, hexc('1a100c'), sstep(0.018, 0.006, np.abs(t - lid)) * (np.abs(phi - ex) < 0.16))   # upper lash line
        low = 0.02 - 0.050 * np.sqrt(np.clip(1 - ((phi - ex) / 0.155) ** 2, 0, 1))
        img = lerp3(img, sk * 0.6, sstep(0.012, 0.004, np.abs(t - low)) * (np.abs(phi - ex) < 0.15) * 0.6)
        bx = (phi - ex * 1.08) / 0.24
        brow = 0.175 + 0.035 * (1 - bx ** 2) - 0.02 * bx * sg
        img = lerp3(img, hexc('9a9690') if aged else hexc('140e0b'),
                    sstep(0.034, 0.012, np.abs(t - brow)) * (np.abs(bx) < 1) * (1 - 0.5 * np.abs(bx)) * 0.95)
        img = lerp3(img, sk * 0.35, sstep(1.0, 0.4, ((phi - 0.105 * sg) / 0.05) ** 2 + ((t + 0.385) / 0.022) ** 2) * 0.85)  # nostrils
    lipc = np.array(hexc(lip), np.float32)
    lw = 0.27
    up = sstep(1.0, 0.7, (phi / lw) ** 2 + ((t + 0.535) / 0.040) ** 2) * (t > -0.56)
    lo = sstep(1.0, 0.7, (phi / (lw * 0.9)) ** 2 + ((t + 0.585) / 0.048) ** 2) * (t <= -0.56)
    img = lerp3(img, lipc, (up + lo) * 0.85)
    img = lerp3(img, lipc * 0.45, sstep(0.012, 0.004, np.abs(t + 0.56 - 0.01 * np.cos(phi / lw * pi))) * (np.abs(phi) < lw * 0.98))
    return img


HEAD_KEYS = [(-1.0, 0.022, 0.060, 0.000), (-0.9, 0.040, 0.076, -0.018), (-0.75, 0.054, 0.083, -0.038), (-0.56, 0.064, 0.087, -0.058),
             (-0.3, 0.071, 0.087, -0.086), (0.0, 0.0745, 0.087, -0.099), (0.3, 0.077, 0.090, -0.104), (0.6, 0.072, 0.080, -0.099),
             (0.82, 0.055, 0.056, -0.078), (0.95, 0.030, 0.028, -0.046), (1.0, 0.012, 0.010, -0.02)]
HEAD_T = [-1, -0.94, -0.85, -0.74, -0.64, -0.56, -0.48, -0.40, -0.31, -0.2, -0.09, 0.02, 0.12, 0.2, 0.32, 0.46, 0.62, 0.78, 0.91, 1.0]
HEAD_HH = 0.113


def _bump(x, c, w):
    return math.exp(-((x - c) / w) ** 2)


def head_pt(phi, t, feat=True, child=False):
    hw, yf, yb = spline(HEAD_KEYS, [t])[0]
    if child:
        if t < -0.2:                       # children: rounder cheeks, smaller jaw
            k = min(1.0, (-0.2 - t) / 0.8)
            hw *= 1 + 0.12 * math.sin(k * pi); yf *= 1 - 0.05 * k
    yc = (yf + yb) / 2; hd = (yf - yb) / 2
    s, c = math.sin(phi), math.cos(phi)
    e = 2 / 2.35
    x = hw * math.copysign(abs(s) ** e, s); y = yc + hd * math.copysign(abs(c) ** e, c)
    if feat:
        a = abs(phi)
        f = 0.0
        if a < 1.3:
            nose_len = 0.0 if t > 0.1 or t < -0.44 else ((0.1 - t) / 0.4 if t > -0.3 else (t + 0.44) / 0.14)
            f += (0.017 if child else 0.024) * nose_len * math.exp(-(phi / (0.14 + 0.10 * nose_len)) ** 2)
            f += 0.004 * _bump(t, 0.16, 0.07) * _bump(a, 0.42, 0.3)                 # brow ridge
            f -= 0.0065 * _bump(t, 0.02, 0.07) * _bump(a, 0.42, 0.16)               # eye sockets
            f += 0.0045 * _bump(t, -0.56, 0.07) * _bump(a, 0.0, 0.3)                # lips
            f -= 0.003 * _bump(t, -0.68, 0.04) * _bump(a, 0.0, 0.3)
            f += 0.004 * _bump(t, -0.86, 0.09) * _bump(a, 0.0, 0.35)                # chin
            f += 0.004 * _bump(t, -0.22, 0.14) * _bump(a, 0.62, 0.22)               # cheekbones
        y += f
    return V((x, y, t * HEAD_HH))


def ik2(a, tgt, l1, l2, pole):
    a = V(a); tgt = V(tgt); pole = V(pole)
    d = tgt - a; L = d.length
    Lc = min(max(L, abs(l1 - l2) + 1e-3), (l1 + l2) * 0.999)
    u = d / max(L, 1e-9)
    tgt = a + u * Lc
    x = (l1 * l1 - l2 * l2 + Lc * Lc) / (2 * Lc)
    h = math.sqrt(max(l1 * l1 - x * x, 0.0))
    pp = pole - u * pole.dot(u)
    if pp.length < 1e-6:
        pp = u.orthogonal()
    pp.normalize()
    return a + u * x + pp * h, tgt


def limb(mb, A, J, B, rk, n=8, mat=0, hint=(1, 0, 0), round0=True, uvconst=SKINUV, scale=1.0, fil=0.05, cap1=True, lod=1):
    """rk: radius keys over par 0..2 (0 = A, 1 = joint, 2 = B)"""
    mid, par = fillet_path(A, J, B, fil=fil, n=4)
    A = V(A); B = V(B)
    fr_ = (0.33, 0.66) if lod else (0.5, 0.5001)
    pts = [A, A + (mid[0] - A) * fr_[0], A + (mid[0] - A) * fr_[1]] + mid + [mid[-1] + (B - mid[-1]) * (1 - fr_[1]), mid[-1] + (B - mid[-1]) * (1 - fr_[0]), B]
    if not lod:
        del pts[2]; del pts[-3]
    l1 = (V(J) - A).length; l2 = (B - V(J)).length
    nb = (len(pts) - len(mid)) // 2
    pr = [(q - A).length / l1 for q in pts[:nb]] + list(par) + [2 - (B - q).length / l2 for q in pts[nb + len(mid):]]
    rr = [float(np.interp(p, [k[0] for k in rk], [k[1] for k in rk])) * scale for p in pr]
    return mb.tube(pts, rr, n=n, mat=mat, hint=hint, cap0=True, cap1=cap1, round0=round0, uvconst=uvconst), pts


def person(name, P, mats, parent=None, loc=(0, 0, 0), yaw=0.0, target=None, M0=None, make_objects=True):
    """Build a person. P: pose/appearance dict. Returns root object (or the three MBs if make_objects False).
    target: optional (body_mb, head_mb) to build into (used for the child carried in the woman's object)."""
    H = P.get('H', 1.72); k = H / 1.72; g = k * P.get('girth', 1.0)
    fem = P.get('female', False); child = P.get('child', False)
    hs = k * P.get('head_scale', 1.0)
    body = MB(); head = MB(); arm = MB()
    Z = V((0, 0, 1))
    # ---------------- frames
    P0 = V(P.get('pelvis', (0, 0, 0.53 * H)))
    S = V(P.get('spine', (0, 0, 1))).normalized()
    pyaw = P.get('pyaw', 0.0); twist = P.get('twist', 0.0)
    TL = 0.315 * H

    def RF(t):
        a = pyaw + twist * min(max(t, 0.0), 1.0)
        R = V((math.cos(a), math.sin(a), 0)); R = (R - S * R.dot(S)).normalized()
        return R, S.cross(R)
    TK = [(-0.20, 0.06, 0.05, 0.06), (-0.12, 0.135, 0.088, 0.108), (0.0, 0.175, 0.104, 0.122), (0.14, 0.166, 0.102, 0.104),
          (0.28, 0.152, 0.098, 0.09), (0.45, 0.160, 0.106, 0.097), (0.62, 0.176, 0.120, 0.105), (0.78, 0.190, 0.114, 0.104),
          (0.89, 0.200, 0.088, 0.09), (0.96, 0.125, 0.072, 0.08), (1.0, 0.062, 0.058, 0.062)]
    if fem:
        TK = [(t, hw * (1.05 if t < 0.2 else (0.9 if t < 0.5 else 0.91)), df + (0.022 if 0.5 < t < 0.75 else 0), db) for t, hw, df, db in TK]
    if child:
        TK = [(t, hw * (1.0 if t > 0.5 else 1.06), df * 1.08, db * 1.05) for t, hw, df, db in TK]
    lod = P.get('lod', 1)
    NT = 16 if lod else 10
    LN = 8 if lod else 6

    def tring(t, sc=1.0, add=0.0):
        hw, df, db = spline(TK, [t])[0]
        R, F = RF(t)
        c = P0 + S * (t * TL)
        out = []
        for j in range(NT):
            a = 2 * pi * j / NT
            ca, sa = math.cos(a), math.sin(a); e = 2 / 2.4
            d = df if sa > 0 else db
            out.append(c + R * ((hw * g * sc + add) * math.copysign(abs(ca) ** e, ca)) + F * ((d * g * sc + add) * math.copysign(abs(sa) ** e, sa)))
        return out
    tt = [-0.20, -0.12, 0.0, 0.14, 0.28, 0.45, 0.62, 0.78, 0.89, 0.96, 1.0]
    body.loft([tring(t) for t in tt], mat=M_SKIN, cap0=True, cap1=False, uvconst=SKINUV)
    Rp, Fp = RF(0.0); Rc, Fc = RF(1.0)
    N = P0 + S * TL
    # ---------------- legs
    l_th = 0.245 * H; l_sh = 0.246 * H; ank_h = 0.042 * H
    LEG = [(0, 0.098), (0.4, 0.088), (0.9, 0.062), (1.0, 0.059), (1.25, 0.064), (1.65, 0.044), (2.0, 0.037)]
    thighs = {}
    for side, sn in ((1, 'r'), (-1, 'l')):
        hip = P0 + Rp * (side * 0.088 * k) - S * 0.01
        default = V((side * 0.10 * k, 0.02, ank_h))
        tgt = V(P.get(sn + 'f', default))
        pole = V(P.get(sn + 'k', (side * 0.15, 1, 0.2)))
        knee, tgt = ik2(hip, tgt, l_th, l_sh, pole)
        limb(body, hip, knee, tgt, LEG, n=LN, hint=Fp, scale=g, fil=0.06 * k, cap1=False, lod=lod)
        thighs[side] = (hip, knee)
        fd = V(P.get(sn + 'fd', (side * 0.18, 1, 0))).normalized()
        shin = (tgt - knee).normalized()
        if sn + 'fn' in P:
            up = V(P[sn + 'fn']).normalized()
        else:
            up = (-shin - fd * (-shin).dot(fd))
            if up.length < 0.3:
                up = Z - fd * Z.dot(fd)
            up.normalize()
        fd = (fd - up * fd.dot(up)).normalized()
        lat = fd.cross(up)
        sole = tgt - up * ank_h
        FS = [(-0.058, 0.018, 0.028), (-0.04, 0.03, 0.056), (-0.005, 0.034, 0.078), (0.05, 0.04, 0.058), (0.105, 0.048, 0.034),
              (0.15, 0.047, 0.023), (0.185, 0.038, 0.016), (0.2, 0.02, 0.01)]
        rings = []
        for s_, w, h in FS:
            w *= g; h *= k; s_ *= k
            c = sole + fd * s_ + lat * (side * -0.004)
            rings.append([c + lat * (x * w) + up * (z * h + 0.002) for x, z in
                          ((-0.8, 0), (0.8, 0), (1, 0.38), (0.66, 0.86), (0, 1), (-0.66, 0.86), (-1, 0.38))])
        body.loft(rings, mat=M_SKIN, cap0=True, cap1=True, uvconst=SKINUV)
    # ---------------- arms
    l_ua = 0.172 * H; l_fa = 0.150 * H
    ARM = [(0, 0.050), (0.14, 0.056), (0.5, 0.048), (1.0, 0.038), (1.2, 0.044), (1.6, 0.035), (2.0, 0.027)]
    hands = {}
    for side, sn in ((1, 'r'), (-1, 'l')):
        mbx = arm if (P.get('sep_arm') == sn) else body
        sh = P0 + S * (0.855 * TL) + Rc * (side * (0.172 if fem else 0.19) * g)
        default = sh + Rc * (side * 0.055) + Fc * 0.05 - Z * ((l_ua + l_fa) * 0.985)
        tgt = V(P.get(sn + 'h', default))
        pole = V(P.get(sn + 'e', (side * 0.5, -1, -0.2)))
        elbow, tgt = ik2(sh, tgt, l_ua, l_fa, pole)
        limb(mbx, sh, elbow, tgt, ARM, n=LN, hint=Rc, scale=g * (0.92 if fem else 1.0), fil=0.045 * k, cap1=False, lod=lod)
        fa = (tgt - elbow).normalized()
        hd = V(P.get(sn + 'hd', fa)).normalized()
        hint = V(P.get(sn + 'hn', Rc * side))
        grip = P.get(sn + 'grip', False)
        if grip:
            pts = [tgt - fa * 0.01, tgt + hd * 0.035 * k, tgt + hd * 0.075 * k, tgt + hd * 0.10 * k]
            rr = [(0.024, 0.028), (0.03, 0.04), (0.031, 0.041), (0.022, 0.032)]
        else:
            curl = (hd + hint.normalized() * -0.0).normalized()
            pts = [tgt - fa * 0.01, tgt + hd * 0.04 * k, tgt + hd * 0.09 * k, tgt + curl * 0.14 * k,
                   tgt + curl * 0.165 * k]
            rr = [(0.022, 0.027), (0.016, 0.040), (0.013, 0.041), (0.010, 0.035), (0.006, 0.022)]
        rr = [(a * g, b * g) for a, b in rr]
        mbx.tube(pts, rr, n=LN, mat=M_SKIN, hint=hint, cap0=False, cap1=True, uvconst=SKINUV, round1=False)
        # thumb
        fr = frames(pts, hint)[1]
        tb = pts[1] + fr[2] * (0.036 * g) * (1 if True else -1)
        tdir = (hd * 0.8 + fr[2] * 0.6).normalized()
        if not grip and lod:
            mbx.tube([tb - tdir * 0.012, tb + tdir * 0.03 * k, tb + tdir * 0.058 * k], [0.011 * g, 0.009 * g, 0.006 * g], n=4, mat=M_SKIN, cap0=False,
                     cap1=True, uvconst=SKINUV)
        hands[sn] = tgt
        if P.get('sep_arm') == sn:
            arm_origin = sh
    # ---------------- clothing (barkcloth)
    wrap = P.get('wrap', 'maro')
    CL = (0.03, 0.03)

    def cloth_torso(t0, t1, add=0.012, nlev=5, cap0=False):
        lv = [t0 + (t1 - t0) * i / (nlev - 1) for i in range(nlev)]
        rings = [tring(t, 1.0, add) for t in lv]
        rings.append(tring(t1, 1.0, add * 0.1))
        body.loft(rings, mat=M_CLOTH, cap0=cap0, cap1=False, uvconst=CL)
    if P.get('chest'):
        cloth_torso(0.18, 0.80, nlev=6)
    if wrap in ('maro', 'maro_long'):
        cloth_torso(-0.22, 0.2, cap0=True)
        for side in (1, -1):
            hip, knee = thighs[side]
            d = knee - hip
            f1 = 0.34 if wrap == 'maro' else 0.6
            pts = [hip + d * f for f in (0.0, f1 * 0.5, f1, f1 + 0.01)]
            rr = [0.112 * g, (0.102 if wrap == 'maro' else 0.096) * g, (0.096 if wrap == 'maro' else 0.086) * g, 0.08 * g]
            body.tube(pts, rr, n=LN, mat=M_CLOTH, hint=Fp, cap0=False, cap1=False, uvconst=CL, round0=True)
        # hanging front flap
        c0 = P0 + S * (0.17 * TL) + Fp * (0.112 * g)
        dn = (-Z * 0.9 + Fp * 0.12).normalized() if abs(S.z) > 0.8 and P.get('flap', True) else None
        if dn is not None and (thighs[1][1] - thighs[1][0]).normalized().z < -0.6:
            L = 0.34 * k
            body.loft([[c0 + Rp * x - S * 0.0 + dn * (L * f) + Fp * (0.006 + 0.02 * math.sin(f * 3)) * (1 if s else 0) for x, s in
                        ((-0.075 * g, 0), (0.075 * g, 0), (0.07 * g, 1), (-0.07 * g, 1))] for f in (0, 0.5, 1.0)],
                      mat=M_CLOTH2 if P.get('flap2') else M_CLOTH, cap0=True, cap1=True, uvconst=CL)
    if wrap in ('pareu', 'pareu_chest', 'pareu_long'):
        if wrap == 'pareu_chest':
            cloth_torso(0.18, 0.80, nlev=6)
        t_w = 0.22
        rings = [tring(t_w, 1.0, 0.004), tring(t_w, 1.0, 0.016), tring(0.0, 1.0, 0.018)]
        hem = 0.95 if wrap != 'pareu_long' else 1.0
        for f in (0.25, 0.5, 0.75, hem):
            pr = thighs[1][0] + (thighs[1][1] - thighs[1][0]) * f
            pl = thighs[-1][0] + (thighs[-1][1] - thighs[-1][0]) * f
            dr = ((thighs[1][1] - thighs[1][0]).normalized() + (thighs[-1][1] - thighs[-1][0]).normalized()).normalized()
            e = pr - pl
            a1 = e - dr * e.dot(dr)
            if a1.length < 1e-4:
                a1 = Rp.copy()
            a1.normalize(); a2 = a1.cross(dr)
            rt = float(np.interp(f, [0, 0.45, 0.9, 1.0], [0.092, 0.08, 0.06, 0.058])) * g
            hw = e.length / 2 + rt + 0.022 + 0.02 * f; dd = rt + 0.03 + 0.025 * f
            c = (pr + pl) / 2
            ring = []
            for j in range(NT):
                a = 2 * pi * j / NT; ca, sa = math.cos(a), math.sin(a); ex = 2 / 2.6
                ring.append(c + a1 * (hw * math.copysign(abs(ca) ** ex, ca)) + a2 * (dd * math.copysign(abs(sa) ** ex, sa)))
            rings.append(ring)
        if wrap == 'pareu_long':      # fall below the knees for standing figures
            last = rings[-1]; cz = sum(p.z for p in last) / NT
            rings.append([V((p.x * 1.0 + (p.x - P0.x) * 0.04, p.y + (p.y - P0.y) * 0.04, p.z - 0.2 * k)) for p in last])
        body.loft(rings, mat=M_CLOTH, cap0=False, cap1=False, uvconst=CL)
    if P.get('sash'):      # a second strip of cloth over one shoulder
        pts = [tring(t, 1.0, 0.016) for t in (0.2, 0.45, 0.62, 0.78, 0.9)]
        pass
    # ---------------- head (separate rigid part, origin at the base of the neck)
    ly, lp = P.get('look', (0.0, 0.0))
    Fh = V((-math.sin(ly) * math.cos(lp), math.cos(ly) * math.cos(lp), math.sin(lp)))
    Fh = (Rc * Fh.x + Fc * Fh.y + S * Fh.z) if P.get('look_rel', True) else Fh
    Fh.normalize()
    upref = (S + Z).normalized()
    Rh = Fh.cross(upref).normalized(); Uh = Rh.cross(Fh)
    nd = (S * 0.6 + Uh * 0.4).normalized()
    C = N + nd * (0.152 * k) + Fh * 0.012 * k
    Mh = Matrix(((Rh.x, Fh.x, Uh.x, C.x), (Rh.y, Fh.y, Uh.y, C.y), (Rh.z, Fh.z, Uh.z, C.z), (0, 0, 0, 1))) @ Matrix.Scale(hs, 4)
    head.tube([N - nd * 0.025, N + nd * 0.03 * k, C - Uh * 0.045 * hs - Fh * 0.012 * hs], [0.066 * g, 0.058 * g, 0.056 * g], n=8, mat=M_SKIN,
              hint=Fc, cap0=False, cap1=False, uvconst=SKINUV)
    NH = 18 if lod else 12
    HT = HEAD_T if lod else HEAD_T[::2] + [1.0]
    phis = []
    for j in range(NH):
        th = 2 * pi * j / NH - pi
        phis.append(th - 0.42 * math.sin(th))
    rings = [[head_pt(ph, t, child=child) for ph in phis] for t in HT]
    us = [ph / (2 * pi) + 0.5 for ph in phis] + [1.0]
    head.loft(rings, mat=M_SKIN, cap0=True, cap1=True, us=us, vs=[(t + 1) / 2 for t in HT], M=Mh, capuv=SKINUV)
    # ears
    for sg in ((-1, 1) if lod else ()):
        head.ellipsoid((sg * 0.076, -0.012, -0.012), (0.008, 0.016, 0.028), nu=6, nv=3, mat=M_SKIN, M=Mh, uvconst=SKINUV)
    # hair: a cap following the skull down to the hairline
    hair = P.get('hair', 'short')

    def hairline(ph):
        a = abs(ph)
        return float(np.interp(a, [0, 0.5, 0.95, 1.25, 1.7, 2.3, pi], [0.50, 0.46, 0.30, 0.02, -0.12, -0.52, -0.6 if hair != 'long' else -0.72]))
    hr = []
    for kk in range(5):
        f = kk / 4
        ring = []
        for ph in phis:
            t = 1.0 + (hairline(ph) - 1.0) * f
            p = head_pt(ph, min(t, 0.999), feat=False)
            sc = 1.075 if kk < 4 else 1.03
            ring.append(V((p.x * sc, p.y * sc - 0.002, p.z * sc + 0.003)))
        hr.append(ring)
    hr = hr[::-1]
    head.loft(hr, mat=M_HAIR, cap0=False, cap1=True, M=Mh, uvconst=CL)
    if hair == 'knot':      # hair tied up in a knot on the crown
        head.ellipsoid((0, -0.035, 0.128), (0.042, 0.046, 0.038), nu=8, nv=4, mat=M_HAIR, M=Mh, uvconst=CL)
        head.tube([V((0.046 * math.cos(a), -0.035 + 0.05 * math.sin(a), 0.108)) for a in np.linspace(0, 2 * pi, 9)], 0.007, n=3, mat=M_CLOTH,
                  M=Mh, uvconst=CL, cap0=False, cap1=False, hint=(0, 0, 1))
    if hair == 'long':      # falling down the back
        pts = [V((0, -0.075, 0.03)), V((0, -0.105, -0.07)), V((0, -0.115, -0.2)), V((0, -0.11, -0.33)), V((0, -0.10, -0.40))]
        head.tube(pts, [(0.03, 0.075), (0.036, 0.085), (0.034, 0.09), (0.026, 0.08), (0.01, 0.04)], n=8, mat=M_HAIR, M=Mh, uvconst=CL,
                  hint=(0, -1, 0), cap0=False, cap1=True)
    if hair == 'bun':       # low bun at the nape
        head.ellipsoid((0, -0.10, -0.03), (0.05, 0.045, 0.048), nu=8, nv=4, mat=M_HAIR, M=Mh, uvconst=CL)
    if P.get('beard'):
        head.ellipsoid((0, 0.062, -0.098), (0.036, 0.022, 0.03), nu=7, nv=3, mat=M_HAIR, M=Mh, uvconst=CL)
    wr = P.get('wreath')
    if wr:      # hei: wreath of leaves (and flowers)
        rnd = random.Random(hash(name) % 1000)
        nw = 14
        for i in range(nw):
            a = 2 * pi * i / nw
            p = head_pt(a, 0.50, feat=False)
            c = V((p.x * 1.10, p.y * 1.10 - 0.003, 0.058 + 0.012 * math.cos(a)))
            tang = V((math.cos(a), -math.sin(a), 0))
            out = V((math.sin(a), math.cos(a), 0.35)).normalized()
            L = 0.05
            q0 = c - tang * L * 0.6; q1 = c + tang * L * 0.6
            i0 = [head.vert(Mh @ x) for x in (q0, c + out * 0.022 + V((0, 0, 0.016)), q1, c + out * 0.012 - V((0, 0, 0.018)))]
            head.face(i0, [(0.2, 0.1), (0.8, 0.5), (0.2, 0.9), (0.5, 0.5)], M_GREEN)
            if wr == 'flowers' and i % 2 == 0:
                head.ellipsoid(c + out * 0.016, (0.014, 0.014, 0.012), nu=5, nv=2, mat=M_FLOWER, M=Mh, uvconst=CL)
    if P.get('ear_flower'):
        head.ellipsoid((0.079, 0.012, 0.026), (0.016, 0.016, 0.014), nu=6, nv=3, mat=M_FLOWER, M=Mh, uvconst=CL)
    if 'props' in P:
        P['props'](body, dict(hands=hands, P0=P0, N=N, k=k))
    if not make_objects:
        return body, head, N
    Mw = Matrix.Translation(V(loc)) @ Matrix.Rotation(yaw, 4, 'Z')
    if 'extra_person' in P:      # e.g. the small child sitting with the woman: merged into her body mesh
        b2, h2, M2 = P['extra_person']
        body.merge(b2, M=M2); body.merge(h2, M=M2)
    root = body.obj(name, mats, sharp=62)
    root.matrix_world = Mw
    root.parent = parent
    root.matrix_parent_inverse = Matrix.Identity(4)
    root.location = V(loc); root.rotation_euler = (0, 0, yaw)
    head.obj(name + '_head', mats, origin=N, parent=root, sharp=62)
    if P.get('sep_arm'):
        arm.obj(name + '_arm', mats, origin=arm_origin, parent=root, sharp=62)
    return root
