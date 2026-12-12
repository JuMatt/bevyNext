"""One place in a film of a flight (`FILM`, `film.rs`), as large in every picture: what it goes
through as the camera comes nearer.

    python3 docs/trade_wind/follow.py film.rgb out.png frame x y metres [count]

The place seen at pixel x, y of `frame`, found by how it moves in the frames before; a square
`metres` wide round it, from as far as the film has it to `frame`, at even steps of the distance's
logarithm. The distances are printed."""
import sys
import numpy as np
import cv2

path, out, frame, x, y, metres = sys.argv[1], sys.argv[2], int(sys.argv[3]), float(sys.argv[4]), float(sys.argv[5]), float(sys.argv[6])
count = int(sys.argv[7]) if len(sys.argv) > 7 else 12
W, H = 1280, 720
film = np.memmap(path, np.uint8, "r").reshape(-1, H, W, 3)
pose = np.loadtxt(path.replace(".rgb", ".txt"))
eye, right, up, back, fov = pose[:, 1:4], pose[:, 4:7], pose[:, 7:10], pose[:, 10:13], pose[:, 13]


def ray(k, px, py):
    f = H / 2 / np.tan(fov[k] / 2)
    d = right[k] * (px - W / 2) / f - up[k] * (py - H / 2) / f - back[k]
    return d / np.linalg.norm(d)


def project(k, p):
    d = p - eye[k]
    f = H / 2 / np.tan(fov[k] / 2)
    z = -d @ back[k]
    return W / 2 + f * (d @ right[k]) / z, H / 2 - f * (d @ up[k]) / z, f / max(z, 1e-3), z


# Back along the optical flow, then the point nearest to all its rays
flow = cv2.DISOpticalFlow_create(cv2.DISOPTICAL_FLOW_PRESET_MEDIUM)
grey = lambda k: cv2.cvtColor(np.asarray(film[k]), cv2.COLOR_RGB2GRAY)
at, rays = np.array([x, y]), [(frame, x, y)]
for k in range(frame, max(frame - 14, 0), -1):
    v = flow.calc(grey(k), grey(k - 1), None)
    i, j = int(np.clip(at[0], 8, W - 9)), int(np.clip(at[1], 8, H - 9))
    at = at + np.median(v[j - 6 : j + 7, i - 6 : i + 7].reshape(-1, 2), 0)
    rays.append((k - 1, at[0], at[1]))
A, b = np.zeros((3, 3)), np.zeros(3)
for k, px, py in rays:
    d = ray(k, px, py)
    P = np.eye(3) - np.outer(d, d)
    A += P; b += P @ eye[k]
point = np.linalg.solve(A, b)
far = np.array([project(k, point)[3] for k in range(frame + 1)])
print("the place:", point.round(1), "from", far.max().round(), "to", far[frame].round(1), "m")
wanted = np.geomspace(far.max(), far[frame], count)
size = 380
cells = []
for d in wanted:
    k = int(np.abs(far - d).argmin())
    px, py, scale, z = project(k, point)
    r = metres / 2 * scale
    M = np.float32([[size / 2 / r, 0, size / 2 - px * size / 2 / r], [0, size / 2 / r, size / 2 - py * size / 2 / r]])
    cell = cv2.warpAffine(np.asarray(film[k]), M, (size, size), flags=cv2.INTER_AREA if r > size / 2 else cv2.INTER_CUBIC)
    cv2.putText(cell, f"{z:.0f} m", (6, 18), cv2.FONT_HERSHEY_SIMPLEX, 0.55, (255, 255, 255), 1, cv2.LINE_AA)
    cells.append(cell)
rows = [np.concatenate(cells[i : i + 4] + [np.zeros_like(cells[0])] * (4 - len(cells[i : i + 4])), 1) for i in range(0, len(cells), 4)]
cv2.imwrite(out, cv2.cvtColor(np.concatenate(rows, 0), cv2.COLOR_RGB2BGR))
