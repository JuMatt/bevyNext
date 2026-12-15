"""Trade Wind's recorded sounds, made ready for the game.

Loops cut from public-domain (CC0) field recordings on Freesound (the sea, the surf, a lagoon's
lapping, the forest, a waterfall; radial engines inside and out, water along a hull), and the
seaplane's radio: Kevin MacLeod's jazz (incompetech.com, CC BY 4.0), as broadcast on the AM band
and as it plays clean.

    python3 -I sound_loops.py fetch <cache>                 the recordings (Freesound's previews, by id)
                                                            and the radio's tracks (incompetech's mp3s)
    python3 -I sound_loops.py loops <cache> <assets>        cut, loop, level -> <assets>/trade_wind/audio
    python3 -I sound_loops.py radio <cache>/radio <assets>  the radio's tracks, clean and as broadcast

A loop: a stretch of a recording whose last moments are faded into its first (so it goes round
without a seam), at 44.1 kHz, levelled to -20 LUFS where its peaks allow (the levels it got are
written to audio/levels.json: the game sets each from there), as Ogg Vorbis. Needs ffmpeg,
numpy and soundfile.
"""
import json
import os
import re
import subprocess
import sys
import tempfile
import time
import urllib.parse
import urllib.request

import numpy as np
import soundfile as sf

RATE = 44100
TARGET = -20.0
CEILING = -1.0

# (served as, Freesound id, recorded by, from, to (seconds), channels, fade (seconds), what it is)
LOOPS = [
    ("plane/out_idle", 479518, "craigsmith", 2.0, 26.0, 1, 0.35, "a propeller plane taxiing, outside"),
    ("plane/out_power", 437793, "craigsmith", 42.0, 80.0, 1, 0.35, "a WWII fighter's radial run up, outside"),
    ("plane/in_idle", 437835, "craigsmith", 12.5, 24.0, 1, 0.35, "inside a C-47, its two radials idling"),
    ("plane/in_cruise", 437835, "craigsmith", 45.0, 88.0, 1, 0.35, "inside a C-47, its radials run up"),
    ("plane/in_power", 437844, "craigsmith", 3.0, 22.0, 1, 0.35, "inside a propeller airliner taking off"),
    ("plane/hull_rush", 675799, "craigsmith", 1.0, 42.0, 1, 0.8, "water rushing past, constant"),
    ("plane/hull_slap", 328306, "felix.blume", 10.0, 100.0, 2, 1.5, "the sea against a boat by a reef"),
    ("beds/sea", 779128, "YannSauvin", 60.0, 150.0, 2, 2.5, "the Atlantic offshore"),
    ("beds/surf", 651239, "trubalesk", 20.0, 120.0, 2, 2.5, "surf on a tropical beach"),
    ("beds/lapping", 741561, "mycompasstv", 10.0, 85.0, 2, 2.0, "water lapping a beach"),
    ("beds/forest", 676675, "felix.blume", 5.0, 115.0, 2, 2.5, "a rainforest in the morning"),
    ("beds/falls", 690224, "Nox_Sound", 0.5, 24.5, 2, 1.5, "a big waterfall"),
]

UA = {"User-Agent": "Mozilla/5.0"}


def get(url, binary=False):
    with urllib.request.urlopen(urllib.request.Request(url, headers=UA), timeout=60) as r:
        data = r.read()
    return data if binary else data.decode("utf-8", "replace")


RADIO = ["Night in Venice", "Cool Vibes", "George Street Shuffle", "Sidewalk Shade", "Vivacity", "Long Stroll"]


def fetch(cache):
    os.makedirs(os.path.join(cache, "radio"), exist_ok=True)
    for title in RADIO:
        path = os.path.join(cache, "radio", title + ".mp3")
        if not os.path.exists(path):
            url = "https://incompetech.com/music/royalty-free/mp3-royaltyfree/" + urllib.parse.quote(title + ".mp3")
            with open(path, "wb") as f:
                f.write(get(url, binary=True))
            print(f"{title}: {os.path.getsize(path) / 1e6:.1f} MB")
            time.sleep(1.0)
    for sid in sorted({l[1] for l in LOOPS}):
        path = os.path.join(cache, f"{sid}.mp3")
        if os.path.exists(path):
            continue
        page = get(f"https://freesound.org/s/{sid}/")
        if "publicdomain/zero/1.0" not in page:
            sys.exit(f"{sid}: not marked CC0 any more")
        previews = re.findall(r"(https://cdn\.freesound\.org/previews/\d+/\d+_\d+-hq\.mp3)", page)
        with open(path, "wb") as f:
            f.write(get(previews[0], binary=True))
        print(f"{sid}: {os.path.getsize(path) / 1e6:.1f} MB")
        time.sleep(1.0)


def decode(path, start, end, channels):
    raw = subprocess.run(
        ["ffmpeg", "-v", "error", "-ss", str(start), "-to", str(end), "-i", path, "-ac", str(channels), "-ar", str(RATE), "-f", "f32le", "-"],
        capture_output=True, check=True,
    ).stdout
    return np.frombuffer(raw, dtype=np.float32).reshape(-1, channels).copy()


def loudness(x):
    """Integrated loudness (EBU R128), by ffmpeg."""
    with tempfile.TemporaryDirectory() as folder:
        tmp = os.path.join(folder, "loudness.wav")
        sf.write(tmp, x, RATE, subtype="FLOAT")
        err = subprocess.run(["ffmpeg", "-nostats", "-i", tmp, "-af", "ebur128", "-f", "null", "-"], capture_output=True, text=True).stderr
    return float(re.findall(r"I:\s+(-?[\d.]+) LUFS", err)[-1])


def write_ogg(path, x):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with sf.SoundFile(path, "w", samplerate=RATE, channels=x.shape[1], format="OGG", subtype="VORBIS") as out:
        for k in range(0, len(x), 8192):
            out.write(x[k:k + 8192])


def loops(cache, assets):
    root = os.path.join(assets, "trade_wind", "audio")
    levels = {}
    for name, sid, who, start, end, channels, fade, what in LOOPS:
        x = decode(os.path.join(cache, f"{sid}.mp3"), start, end + fade, channels)
        n = len(x) - int(fade * RATE)
        body, tail = x[:n].copy(), x[n:]
        # The end runs on into the start: equal power, so the level does not dip at the seam
        k = len(tail)
        a = np.linspace(0.0, 1.0, k, dtype=np.float32)[:, None]
        body[:k] = body[:k] * np.sin(a * np.pi / 2) + tail * np.cos(a * np.pi / 2)
        lufs = loudness(np.concatenate([body, body]))
        peak = 20 * np.log10(np.abs(body).max() + 1e-9)
        gain = min(TARGET - lufs, CEILING - peak)
        body *= 10 ** (gain / 20)
        write_ogg(os.path.join(root, name + ".ogg"), body)
        levels[name] = round(lufs + gain, 2)
        print(f"{name:18s} {len(body) / RATE:6.1f} s  {channels} ch  {lufs:6.1f} LUFS -> {lufs + gain:6.1f} (peak {peak + gain:5.1f} dB)  {sid} by {who}: {what}")
    with open(os.path.join(root, "levels.json"), "w") as f:
        json.dump(levels, f, indent=1)
    with open(os.path.join(root, "CREDITS.txt"), "w") as f:
        f.write("Recordings: Freesound (freesound.org), public domain (CC0 1.0):\n")
        for name, sid, who, start, end, channels, fade, what in LOOPS:
            f.write(f"  {name}: {what}, freesound.org/s/{sid} by {who}\n")
        f.write(RADIO_CREDIT)


RADIO_CREDIT = """
The seaplane's radio: music by Kevin MacLeod (incompetech.com), licensed under Creative Commons:
By Attribution 4.0 License, http://creativecommons.org/licenses/by/4.0/ : "Night in Venice",
"Cool Vibes", "George Street Shuffle", "Sidewalk Shade", "Vivacity", "Long Stroll".
"""

# The AM band as a 1950s cockpit's receiver gave it: one channel, 300 Hz to 3 kHz, squeezed,
# a little hiss and the odd crackle
RADIO_CHAIN = (
    "[0:a]aformat=channel_layouts=mono,highpass=f=310,highpass=f=310,lowpass=f=3100,lowpass=f=3100,"
    "acompressor=threshold=-22dB:ratio=4:attack=8:release=120,volume=1.4,asoftclip=type=tanh[m];"
    "[1:a]highpass=f=500,lowpass=f=4000[h];[2:a]highpass=f=800,lowpass=f=3500[c];"
    "[m][h][c]amix=inputs=3:duration=first:normalize=0,loudnorm=I=-21:TP=-2:LRA=6"
)


def radio(folder, assets):
    root = os.path.join(assets, "trade_wind", "audio", "radio")
    os.makedirs(root, exist_ok=True)
    for f in sorted(os.listdir(folder)):
        if not f.endswith(".mp3"):
            continue
        src = os.path.join(folder, f)
        base = f[:-4].lower().replace(" ", "_")
        for kind, args in (
            ("clean", ["-i", src, "-vn", "-af", "loudnorm=I=-20:TP=-2:LRA=9", "-ac", "2"]),
            ("radio", ["-i", src, "-f", "lavfi", "-i", "anoisesrc=color=pink:amplitude=0.012:seed=7", "-f", "lavfi",
                       "-i", "anoisesrc=color=velvet:amplitude=0.05:density=0.0004:seed=3", "-filter_complex", RADIO_CHAIN, "-vn", "-ac", "1"]),
        ):
            raw = subprocess.run(["ffmpeg", "-v", "error"] + args + ["-ar", str(RATE), "-f", "f32le", "-"], capture_output=True, check=True).stdout
            x = np.frombuffer(raw, dtype=np.float32).reshape(-1, 2 if kind == "clean" else 1)
            write_ogg(os.path.join(root, f"{base}_{kind}.ogg"), x)
        print(f"{base}: {len(x) / RATE:.0f} s")


if __name__ == "__main__":
    what = sys.argv[1] if len(sys.argv) > 1 else ""
    if what == "fetch" and len(sys.argv) == 3:
        fetch(sys.argv[2])
    elif what == "loops" and len(sys.argv) == 4:
        loops(sys.argv[2], sys.argv[3])
    elif what == "radio" and len(sys.argv) == 4:
        radio(sys.argv[2], sys.argv[3])
    else:
        sys.exit(__doc__)
