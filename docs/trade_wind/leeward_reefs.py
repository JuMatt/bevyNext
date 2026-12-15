"""Traces the Leeward Islands' barrier reefs from satellite pictures (north up, any scale), over
the reef lines `add_leeward_islands.py` worked out from the motus alone.

For each picture, given a point in the middle of its island (latitude, longitude):

- its pixels are sorted: the pale turquoise of the reef flats (bright, green and blue well over
  red), and what the map service draws over them (labels, pins, roads, routes: white, black,
  pink, purple, grey), which is filled in from the pixels round it;
- it is laid on the map by its land (grey-green, inside the pale ring) against the elevation
  model's: scale and position, by correlation;
- along 720 rays from the island's middle, the reef's crest is the outermost pale pixel before
  1.2 km of open water. Rays that leave the picture first, or cross another island, say
  nothing.

Where a ray has its crest, the map's lagoon (`reef_rim.r32` < 0) is cut back to it or carried
out to it; elsewhere it stays as it was. The pale flats, as a share of each cell, are written to
`reef_flat.u8` (0 to 255): the game makes them shallow and the lagoon between them deep.

The pictures are not kept with the map, nor anything but these two files.

Pictures in PNG or JPEG (on a Mac, `sips -s format png picture.heic --out picture.png` converts a
screenshot). The ones the map was made with: Bora Bora at -16.500:-151.741, Huahine at
-16.755:-151.000, Taha'a at -16.625:-151.495, Raiatea's south at -16.860:-151.430.

Usage: python3 leeward_reefs.py assets/trade_wind/society picture.png:-16.500:-151.741 ..."""
import json
import os
import sys

import numpy as np
from PIL import Image
from scipy import ndimage, signal
from scipy.spatial import ConvexHull
from matplotlib.path import Path

folder = sys.argv[1]
meta = json.load(open(os.path.join(folder, "height.json")))
H = np.memmap(os.path.join(folder, "height.r32"), "<f4", mode="r", shape=(meta["height"], meta["width"]))
lw, lh = meta["leeward_width"], meta["leeward_height"]
# (the reef as worked out from the motus alone: running this again starts from it again)
rim = np.fromfile(os.path.join(folder, "reef_rim_motus.r32"), "<f4").reshape(lh, lw)
dry = np.array(H[:lh, :lw]) > 0.5


def sort_pixels(a):
    """Pale reef flats, and the picture with its overlays filled in from round them."""
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    v = a.max(-1) / 255.0
    s = (v - a.min(-1) / 255.0) / np.maximum(v, 1e-4)
    # (white and grey too, filled in; but the reef's own surf is white, so only the coloured
    # pins and routes and the labels' dark outlines say a crest found there is not to be trusted)
    drawn = ((r > g + 25) & (r > 90)) | ((b > g + 40) & (r > g + 20)) | (v < 0.10)
    overlay = drawn | ((v > 0.78) & (s < 0.18)) | ((s < 0.07) & (v > 0.45))
    overlay = ndimage.binary_dilation(overlay, iterations=3)
    drawn = ndimage.binary_dilation(drawn, iterations=3)
    idx = ndimage.distance_transform_edt(overlay, return_distances=False, return_indices=True)
    clean = ndimage.median_filter(a[idx[0], idx[1]], size=(5, 5, 1))
    r, g, b = clean[..., 0], clean[..., 1], clean[..., 2]
    pale = (g - r > 22) & (b - r > 35) & (clean.max(-1) > 105)
    return ndimage.binary_opening(pale, iterations=1), clean, drawn


def register(clean, pale, lat, lon, metres_e, metres_s):
    """The picture's scale (metres per pixel) and the map cell of its corner, from its land."""
    r, g, b = clean[..., 0], clean[..., 1], clean[..., 2]
    pts = np.argwhere(ndimage.binary_opening(pale, iterations=2))
    hull = Path(pts[ConvexHull(pts[:, ::-1]).vertices][:, ::-1])
    yy, xx = np.mgrid[0:pale.shape[0], 0:pale.shape[1]]
    inside = hull.contains_points(np.c_[xx.ravel(), yy.ravel()]).reshape(pale.shape)
    land = (b - g < 17) & (clean.max(-1) < 150) & ~pale & inside
    land = ndimage.binary_fill_holes(ndimage.binary_closing(ndimage.binary_opening(land, iterations=2), iterations=3))
    row_c = (meta["lat0"] - lat) / meta["dlat"]
    col_c = (lon - meta["lon0"]) / meta["dlon"]
    half = int(16000.0 / 30.0)  # (the model's land 16 km round the island's middle)
    r0, c0 = max(int(row_c) - half, 0), max(int(col_c) - half, 0)
    sub = (np.array(H[r0:r0 + 2 * half, c0:c0 + 2 * half]) > 0.5).astype(np.float32)

    def search(scales, q):
        L = ndimage.gaussian_filter(ndimage.zoom(land.astype(np.float32), 1 / q, order=1), 1.5)
        L -= L.mean()
        best = None
        for s in scales:
            sr, sc = s * q / metres_s, s * q / metres_e
            ny, nx = int(sub.shape[0] / sr), int(sub.shape[1] / sc)
            if ny < L.shape[0] or nx < L.shape[1]:
                continue
            gy, gx = np.mgrid[0:ny, 0:nx]
            S = ndimage.gaussian_filter(ndimage.map_coordinates(sub, [gy * sr, gx * sc], order=1), 1.5)
            S -= S.mean()
            cc = signal.fftconvolve(S, L[::-1, ::-1], mode="valid")
            k = np.unravel_index(np.argmax(cc), cc.shape)
            window = S[k[0]:k[0] + L.shape[0], k[1]:k[1] + L.shape[1]]
            score = cc[k] / (np.sqrt((L * L).sum() * (window * window).sum()) + 1e-6)
            if best is None or score > best[0]:
                best = (score, s, r0 + k[0] * sr, c0 + k[1] * sc)
        return best

    # (pictures of these islands on a screen are some 4 to 20 m a pixel)
    coarse = search(np.geomspace(4.0, 20.0, 48), 6)
    return search(np.linspace(coarse[1] * 0.95, coarse[1] * 1.05, 21), 3)


def crest(pale, land, overlay, cu, cv, s):
    """Metres from (cu, cv) to the reef's crest along 720 rays (0 north, clockwise), NaN where
    the picture does not say."""
    hh, ww = pale.shape
    open_px = 1200.0 / s
    # (a crest found under what the map service drew there, filled in, is not to be trusted)
    hidden = ndimage.binary_dilation(overlay, iterations=int(60.0 / s) + 1)
    out = np.full(720, np.nan)
    for k in range(720):
        t = 2 * np.pi * (k + 0.5) / 720
        du, dv = np.sin(t), -np.cos(t)
        last, run, seen, d = None, 0.0, False, 0.0
        while True:
            u, v = cu + du * d, cv + dv * d
            if not (0 <= u < ww - 1 and 0 <= v < hh - 1):
                if run < open_px:
                    last = None
                break
            iu, iv = int(u), int(v)
            if land[iv, iu] == 2:
                last = None  # another island
                break
            if pale[iv, iu] or land[iv, iu]:
                seen |= bool(pale[iv, iu])
                last, run = d, 0.0
            else:
                run += 1.0
                if seen and run >= open_px:
                    break
            d += 1.0
        if last is not None and seen:
            iu, iv = int(cu + du * last), int(cv + dv * last)
            if not hidden[min(iv, hh - 1), min(iu, ww - 1)]:
                out[k] = last * s
    # Rays that stray (a pale patch past the reef: foam, a sand bar): more than 250 m from the
    # median of the 15 round them
    near = np.array([np.nanmedian(np.take(out, range(k - 7, k + 8), mode="wrap")) if np.isfinite(out[k]) else np.nan for k in range(720)])
    out[np.abs(out - near) > 250.0] = np.nan
    # Gaps of up to 20 degrees bridged from the rays either side; then smoothed over 5 rays
    good = np.nonzero(np.isfinite(out))[0]
    if len(good) >= 2:
        for k in range(720):
            if np.isfinite(out[k]):
                continue
            after = good[np.searchsorted(good, k) % len(good)]
            before = good[np.searchsorted(good, k) - 1]
            span = (after - before) % 720
            if 0 < span <= 40:
                t = ((k - before) % 720) / span
                out[k] = out[before] * (1 - t) + out[after] * t
    said = np.isfinite(out)
    smooth = np.array([np.nanmean(np.take(out, range(k - 2, k + 3), mode="wrap")) if said[k] else np.nan for k in range(720)])
    return smooth


# The model's islands, to tell a picture's own from its neighbours'
lab, count = ndimage.label(dry, structure=np.ones((3, 3)))
middles = np.array(ndimage.center_of_mass(dry, lab, range(1, count + 1)))
areas = ndimage.sum(dry, lab, range(1, count + 1))
inside_claim = np.zeros((lh, lw), bool)
outside_claim = np.zeros((lh, lw), bool)
flat = np.zeros((lh, lw), np.float32)
for arg in sys.argv[2:]:
    path, lat, lon = arg.rsplit(":", 2)
    lat, lon = float(lat), float(lon)
    me, ms = 30.87 * np.cos(np.radians(abs(lat))), 30.72  # true metres a cell here
    a = np.asarray(Image.open(path).convert("RGB")).astype(np.float32)
    pale, clean, overlay = sort_pixels(a)
    score, s, row0, col0 = register(clean, pale, lat, lon, me, ms)
    hh, ww = pale.shape
    gy, gx = np.mgrid[0:hh, 0:ww]
    rows, cols = row0 + gy * s / ms, col0 + gx * s / me
    # the model's land in the picture: 1 the island's own, 2 another island's (more than 3 km2,
    # its middle more than 12 km from this one's)
    ri, ci = np.clip(rows.astype(int), 0, lh - 1), np.clip(cols.astype(int), 0, lw - 1)
    labels = lab[ri, ci]
    row_m, col_m = (meta["lat0"] - lat) / meta["dlat"], (lon - meta["lon0"]) / meta["dlon"]
    far = np.hypot((middles[:, 0] - row_m) * ms, (middles[:, 1] - col_m) * me) > 12000.0
    other_ids = np.concatenate([[False], far & (areas * me * ms > 3e6)])
    island = np.where(labels == 0, 0, np.where(other_ids[labels], 2, 1)).astype(np.uint8)
    cu, cv = ((lon - meta["lon0"]) / meta["dlon"] - col0) * me / s, ((meta["lat0"] - lat) / meta["dlat"] - row0) * ms / s
    radius = crest(pale, island, overlay, cu, cv, s)
    said = np.isfinite(radius)
    # (`REEF_DEBUG=dir`: the picture with the model's coast in orange and the crest found in red)
    if os.environ.get("REEF_DEBUG"):
        check = a.astype(np.uint8).copy()
        coast = (island > 0) ^ ndimage.binary_erosion(island > 0, iterations=2)
        check[coast] = (255, 120, 0)
        for k in np.nonzero(said)[0]:
            t = 2 * np.pi * (k + 0.5) / 720
            u, v = int(cu + np.sin(t) * radius[k] / s), int(cv - np.cos(t) * radius[k] / s)
            check[max(v - 3, 0):v + 4, max(u - 3, 0):u + 4] = (255, 30, 30)
        picture = Image.fromarray(check)
        picture.thumbnail((1000, 1000))
        picture.save(os.path.join(os.environ["REEF_DEBUG"], "reef_" + os.path.basename(path)))
    print(f"{os.path.basename(path)}: {s:.2f} m a pixel, correlation {score:.3f}; the crest on {said.sum()} of 720 rays, "
          f"{np.nanmin(radius):.0f} to {np.nanmax(radius):.0f} m out")
    # Claims on the map's cells round it
    r_lo, r_hi = max(int(rows.min()), 0), min(int(rows.max()) + 1, lh)
    c_lo, c_hi = max(int(cols.min()), 0), min(int(cols.max()) + 1, lw)
    cy, cx = np.mgrid[r_lo:r_hi, c_lo:c_hi]
    row_c, col_c = (meta["lat0"] - lat) / meta["dlat"], (lon - meta["lon0"]) / meta["dlon"]
    dx, dy = (cx + 0.5 - col_c) * me, (cy + 0.5 - row_c) * ms
    dist = np.hypot(dx, dy)
    ang = (np.degrees(np.arctan2(dx, -dy)) % 360.0) / 0.5 - 0.5
    k0 = np.floor(ang).astype(int) % 720
    k1 = (k0 + 1) % 720
    t = ang - np.floor(ang)
    r0v, r1v = radius[k0], radius[k1]
    both = np.isfinite(r0v) & np.isfinite(r1v)
    rr = np.where(both, r0v * (1 - t) + r1v * t, np.nan)
    # (only within the picture)
    pu, pv = (cx + 0.5 - col0) * me / s, (cy + 0.5 - row0) * ms / s
    seen = (pu >= 0) & (pu < ww) & (pv >= 0) & (pv < hh) & both
    inside_claim[r_lo:r_hi, c_lo:c_hi] |= seen & (dist <= rr)
    outside_claim[r_lo:r_hi, c_lo:c_hi] |= seen & (dist > rr + 30.0)
    # The flats' share of each cell (the picture's pale averaged over a cell)
    cell_px = max(1, int(round(30.0 / s)))
    share = ndimage.uniform_filter(pale.astype(np.float32), size=cell_px)
    inpic = (pu >= 0) & (pu < ww - 1) & (pv >= 0) & (pv < hh - 1)
    sampled = np.zeros_like(pu, dtype=np.float32)
    sampled[inpic] = share[pv[inpic].astype(int), pu[inpic].astype(int)]
    flat[r_lo:r_hi, c_lo:c_hi] = np.maximum(flat[r_lo:r_hi, c_lo:c_hi], np.where(inpic, sampled, 0.0))

# The lagoon: as worked out from the motus, carried out to the crests the pictures show and cut
# back where they show open sea; a little smoothing where the two meet
lagoon = ((rim < 0) | inside_claim) & ~(outside_claim & ~inside_claim)
lagoon |= dry & (rim < 0)
lagoon = ndimage.binary_opening(ndimage.binary_closing(lagoon, iterations=2), iterations=2) | (dry & (rim < 0))
lagoon = ndimage.binary_fill_holes(lagoon)
sampling = (30.72, meta["metres_east"])
new_rim = np.where(lagoon, -ndimage.distance_transform_edt(lagoon, sampling=sampling), ndimage.distance_transform_edt(~lagoon, sampling=sampling)).astype(np.float32)
new_rim = np.clip(new_rim, -6000.0, 20000.0)
moved = np.abs(new_rim - rim)
print(f"Lagoons {lagoon.sum() * 30.72 * meta['metres_east'] / 1e6:.0f} km2 (were {(rim < 0).sum() * 30.72 * meta['metres_east'] / 1e6:.0f}); "
      f"the crest moved by up to {moved[np.abs(rim) < 300].max():.0f} m")
new_rim.astype("<f4").tofile(os.path.join(folder, "reef_rim.r32"))
flat = np.where(lagoon & ~dry, flat, 0.0)
(np.clip(flat, 0.0, 1.0) * 255.0).astype(np.uint8).tofile(os.path.join(folder, "reef_flat.u8"))
print(f"Flats: {np.sum(flat > 0.5) * 30.72 * meta['metres_east'] / 1e6:.0f} km2 of the lagoons")
