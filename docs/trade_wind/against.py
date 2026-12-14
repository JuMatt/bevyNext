"""against.py <film.rgb> <reference.rgb>: how far one film of a flight is from another of the same flight.

Two films of one flight (`FILM=`, `film.rs`) start at the same place and at the same moment of the game's clock,
so they can be laid over each other frame by frame. Drawn once with the detail in use and once with all of it
(`PIXEL_ERROR=0.5`), what is left between them is the simplification and nothing of the flight.

It says how light the first is over the second, by height in the picture and by time; and how that changes from one
frame to the next, followed along the reference's own optical flow: light averaged over some 24 pixels, at every
fourth pixel. A step there is something that jumped.
"""
import sys

import cv2
import numpy as np

WIDTH, HEIGHT = 1280, 720
BLUR, EVERY = 25, 4
LUMA = np.array([0.2126, 0.7152, 0.0722], np.float32)
srgb = np.arange(256) / 255.0
LINEAR = np.where(srgb <= 0.04045, srgb / 12.92, ((srgb + 0.055) / 1.055) ** 2.4).astype(np.float32)


def light(frame):
    return cv2.blur(cv2.blur(LINEAR[np.asarray(frame)] @ LUMA, (BLUR, BLUR)), (9, 9))


def main():
    film, reference = (np.memmap(p, np.uint8, "r").reshape(-1, HEIGHT, WIDTH, 3) for p in sys.argv[1:3])
    count = min(len(film), len(reference))
    flow = cv2.DISOpticalFlow_create(cv2.DISOPTICAL_FLOW_PRESET_MEDIUM)
    grid = np.stack(np.meshgrid(np.arange(WIDTH), np.arange(HEIGHT)), -1).astype(np.float32)
    rows = np.array_split(np.arange(HEIGHT), 9)
    ours, theirs = np.zeros((count, 9)), np.zeros((count, 9))
    steps, whole, ratio_before, grey_before = [], [], None, None
    for k in range(count):
        a, b = light(film[k]), light(reference[k])
        ours[k], theirs[k] = [a[r].mean() for r in rows], [b[r].mean() for r in rows]
        ratio = np.log((a + 0.004) / (b + 0.004))
        grey = cv2.cvtColor(np.asarray(reference[k]), cv2.COLOR_RGB2GRAY)
        if ratio_before is not None:
            back = flow.calc(grey, grey_before, None)
            at = grid + back
            inside = (at[..., 0] > 16) & (at[..., 0] < WIDTH - 17) & (at[..., 1] > 16) & (at[..., 1] < HEIGHT - 17)
            # (where the flow does not come back to where it left, something has passed before something else)
            forth = flow.calc(grey_before, grey, None)
            off = back + cv2.remap(forth, at[..., 0], at[..., 1], cv2.INTER_LINEAR)
            good = inside & ((off**2).sum(-1) < 1.0)
            was = cv2.remap(ratio_before, at[..., 0], at[..., 1], cv2.INTER_LINEAR)
            step = np.where(good, ratio - was, np.nan)[HEIGHT // 9 :: EVERY, ::EVERY]
            steps.append(step)
            whole.append(np.nanmean(step))
        ratio_before, grey_before = ratio, grey

    print("light over the reference (rows: from below the sky to the picture's foot; columns: time)")
    times = np.array_split(np.arange(count), 8)
    for i in range(1, 9):
        print("  ", " ".join(f"{ours[t, i].mean() / theirs[t, i].mean():.3f}" for t in times))
    sizes = np.abs(np.concatenate([s[np.isfinite(s)] for s in steps]))
    over = " ".join(f"over {100 * x:.0f} %: {100 * (sizes > x).mean():.3f} %" for x in (0.03, 0.06, 0.12))
    print(f"steps in one frame: mean {100 * sizes.mean():.2f} %, 99 of 100 under {100 * np.percentile(sizes, 99):.1f} %; of the picture {over}")
    print(f"the whole picture's largest step in a frame: {100 * np.max(np.abs(whole)):.2f} %")


if __name__ == "__main__":
    main()
