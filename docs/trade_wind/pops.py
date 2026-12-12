"""What changes at once in a film of a flight (`FILM`, `film.rs`): trees that swap their level of
detail, plants that appear, light that jumps.

    python3 docs/trade_wind/pops.py film.rgb [out_prefix] [--from n] [--to n]

Each frame is moved onto the next by the optical flow between them. What the flow explains is the
flight; what it does not is noise, the sea, the wind, or a pop. A pop is there in one step and then
stays, so a tile of the picture scores the change that lasts: the mean of the three frames after a
step less the mean of the three before, all moved onto the same frame, over how much that tile
changes from frame to frame anyway.

Prints the share of the picture that pops a second, and writes a sheet of the worst ones: before,
after, and what changed, four times as strong.
"""
import sys
import numpy as np
import cv2

args = [a for a in sys.argv[1:] if not a.startswith("--")]
opt = {sys.argv[i][2:]: sys.argv[i + 1] for i in range(1, len(sys.argv) - 1) if sys.argv[i].startswith("--")}
args = [a for a in args if a not in opt.values()]
path = args[0]
prefix = args[1] if len(args) > 1 else path.replace(".rgb", "")
W, H = int(opt.get("w", 1280)), int(opt.get("h", 720))
film = np.memmap(path, np.uint8, "r").reshape(-1, H, W, 3)
first, last = int(opt.get("from", 0)), int(opt.get("to", len(film)))
SPAN = 3  # frames on each side of a step
TILE = 8

flow_of = cv2.DISOpticalFlow_create(cv2.DISOPTICAL_FLOW_PRESET_MEDIUM)
grid = np.stack(np.meshgrid(np.arange(W), np.arange(H)), -1).astype(np.float32)


def moved(image, flow):
    """`image`, where each pixel of the other frame has come from."""
    return cv2.remap(image, grid + flow, None, cv2.INTER_LINEAR, borderMode=cv2.BORDER_REPLICATE)


def tiles(v):
    return v.reshape(H // TILE, TILE, W // TILE, TILE, -1).mean((1, 3))


grey = [cv2.cvtColor(np.asarray(f), cv2.COLOR_RGB2GRAY) for f in film[first:last]]
n = len(grey)
back, forth = [], []  # from a frame to the one before it, and to the one after it
for k in range(n - 1):
    back.append(flow_of.calc(grey[k + 1], grey[k], None))
    forth.append(flow_of.calc(grey[k], grey[k + 1], None))

steps, jitters = [], []
for k in range(SPAN, n - SPAN):
    # every frame round the step from k-1 to k, moved onto frame k
    frames = {k: np.asarray(film[first + k], np.float32)}
    inside = np.ones((H, W), bool)  # (what has been in the picture all along)
    for way, flows in ((-1, back), (1, forth)):
        total = np.zeros((H, W, 2), np.float32)
        for d in range(1, SPAN + 1 if way < 0 else SPAN):
            j = k + way * (d - 1)
            flow = flows[j - 1] if way < 0 else flows[j]
            total = total + moved(flow, total)
            at = grid + total
            inside &= (at[..., 0] > 6) & (at[..., 0] < W - 7) & (at[..., 1] > 6) & (at[..., 1] < H - 7)
            frames[k + way * d] = moved(np.asarray(film[first + k + way * d], np.float32), total)
    before = [tiles(frames[k - d]) for d in range(1, SPAN + 1)]
    after = [tiles(frames[k + d]) for d in range(SPAN)]
    step = np.abs(np.mean(after, 0) - np.mean(before, 0)).mean(-1)
    jitter = np.mean([np.abs(a - b).mean(-1) for s in (before, after) for a, b in zip(s, s[1:])], 0)
    whole = cv2.erode(inside.astype(np.uint8), np.ones((9, 9), np.uint8)).reshape(H // TILE, TILE, W // TILE, TILE).min((1, 3)) > 0
    steps.append(np.where(whole, step, 0.0))
    jitters.append(jitter)
steps, jitters = np.array(steps), np.array(jitters)
# (what a tile does in an ordinary frame, over the film: the sea glitters, leaves move)
usual = np.median(jitters, 0)
score = steps - 1.5 * jitters - usual
popped = score > 2.5  # of 255
share = popped.mean((1, 2))
print(f"{n} frames; tiles that pop: {share.mean() * 30 * 100:.2f} % of the picture a second; worst step {share.max() * 100:.2f} % at frame {first + SPAN + int(share.argmax())}")
print("by tenths of the film (% a second):", " ".join(f"{s.mean() * 3000:.2f}" for s in np.array_split(share, 10)))
rows = popped.mean((0, 2)) * 3000
print("by height in the picture, top to bottom:", " ".join(f"{r.mean():.2f}" for r in np.array_split(rows, 9)))

# The worst places: clusters of popped tiles in space and time
blur = np.stack([cv2.GaussianBlur(np.maximum(s, 0.0).astype(np.float32), (0, 0), 1.6) for s in score])
sheet = []
taken = np.zeros_like(blur, bool)
for _ in range(int(opt.get("n", 8))):
    b = np.where(taken, 0.0, blur)
    k, j, i = np.unravel_index(int(b.argmax()), b.shape)
    if b[k, j, i] <= 0.0:
        break
    taken[max(k - 4, 0) : k + 5, max(j - 8, 0) : j + 9, max(i - 10, 0) : i + 11] = True
    frame = first + SPAN + k
    cx, cy = int(np.clip(i * TILE, 100, W - 100)), int(np.clip(j * TILE, 75, H - 75))
    box = (slice(cy - 75, cy + 75), slice(cx - 100, cx + 100))
    a, c = np.asarray(film[frame - 1][box], np.float32), np.asarray(film[frame][box], np.float32)
    a = np.asarray(moved(np.asarray(film[frame - 1], np.float32), back[frame - first - 1])[box])
    d = np.clip(128 + 4 * (c - a), 0, 255)
    row = np.concatenate([np.asarray(film[frame - 3][box], np.float32), a, c, d], 1)
    row = cv2.resize(row.astype(np.uint8), None, fx=2, fy=2, interpolation=cv2.INTER_LANCZOS4)
    cv2.putText(row, f"frame {frame}  at {cx},{cy}  {b[k, j, i]:.1f}", (6, 18), cv2.FONT_HERSHEY_SIMPLEX, 0.5, (255, 255, 255), 1, cv2.LINE_AA)
    print(f"  frame {frame} at {cx},{cy}: {b[k, j, i]:.1f}")
    sheet.append(row)
if sheet:
    cv2.imwrite(prefix + "_pops.png", cv2.cvtColor(np.concatenate(sheet, 0), cv2.COLOR_RGB2BGR))
heat = np.clip(np.sqrt(np.maximum(score, 0).sum(0)) * 12, 0, 255).astype(np.uint8)
cv2.imwrite(prefix + "_heat.png", cv2.resize(heat, (W, H), interpolation=cv2.INTER_NEAREST))
np.save(prefix + "_share.npy", share)
