import math
import struct
import subprocess
import sys

ffmpeg, path = sys.argv[1], sys.argv[2]
scale = float(sys.argv[3]) if len(sys.argv) > 3 else 1.0


def probe(entries):
    p = ffmpeg.replace("ffmpeg.exe", "ffprobe.exe")
    return subprocess.run(
        [p, "-v", "error", "-select_streams", "v:0", "-show_entries", entries, "-of", "csv=p=0", path],
        capture_output=True, text=True, check=True).stdout.split()


width, height = map(int, probe("stream=width,height")[0].split(",")[:2])
cell = round(24 * scale)
cw, ch = cell * 26, cell
pts = [float(x.split(",")[0]) for x in probe("frame=pts_time") if x[0] not in "N"]

raw = subprocess.run(
    [ffmpeg, "-v", "error", "-i", path, "-map", "0:v:0", "-vf", f"crop={cw}:{ch}:0:0,format=gray",
     "-fps_mode", "passthrough", "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
n = len(raw) // (cw * ch)
codes = []
for i in range(n):
    f = raw[i * cw * ch:(i + 1) * cw * ch]
    row = f[(ch // 2) * cw:(ch // 2 + 1) * cw]
    bits = [row[int((k + 0.5) * cell)] > 127 for k in range(26)]
    if not bits[0] or bits[25]:
        codes.append(None)
        continue
    v = 0
    for b in bits[1:25]:
        v = (v << 1) | b
    codes.append(v)

good = [(t, c) for t, c in zip(pts, codes) if c is not None]
print(f"frames {n}  readable {len(good)}  {width}x{height}")
off = [c - t * 1000 for t, c in good]
base = sum(off) / len(off)
dev = [o - base for o in off]
print(f"clock error vs source  mean-abs {sum(map(abs, dev)) / len(dev):.2f} ms  max {max(map(abs, dev)):.1f} ms")
first, last = sum(off[:30]) / 30, sum(off[-30:]) / 30
print(f"drift over clip        {last - first:+.2f} ms")
steps = [b[1] - a[1] for a, b in zip(good, good[1:])]
print(f"frame steps (ms)       min {min(steps)}  max {max(steps)}  duplicates {sum(s == 0 for s in steps)}")

box = round(160 * scale)
raw = subprocess.run(
    [ffmpeg, "-v", "error", "-i", path, "-map", "0:v:0", "-vf",
     f"crop={box}:{box}:0:{height - box},scale=1:1:flags=area,format=gray", "-fps_mode", "passthrough",
     "-f", "rawvideo", "-"], capture_output=True, check=True).stdout
flashes = [pts[i] for i in range(1, len(raw)) if raw[i] > 128 >= raw[i - 1]]

pcm = subprocess.run(
    [ffmpeg, "-v", "error", "-i", path, "-map", "0:a:0?", "-af", "aresample=async=1:first_pts=0", "-ac", "1", "-ar", "48000", "-f", "f32le", "-"],
    capture_output=True).stdout
if pcm:
    s = struct.unpack(f"<{len(pcm) // 4}f", pcm)
    win = 48
    env = [math.sqrt(sum(x * x for x in s[i:i + win]) / win) for i in range(0, len(s) - win, win)]
    peak = max(env) if env else 0
    thr = peak * 0.4
    beeps = [i * win / 48000 for i in range(1, len(env)) if env[i] > thr >= env[i - 1]]
    merged = []
    for b in beeps:
        if not merged or b - merged[-1] > 0.5:
            merged.append(b)
    print(f"audio peak {peak:.4f}  flashes {len(flashes)}  beeps {len(merged)}")
    deltas = []
    for f in flashes:
        near = min(merged, key=lambda b: abs(b - f), default=None)
        if near is not None and abs(near - f) < 0.5:
            deltas.append((near - f) * 1000)
    if deltas:
        print("A/V offset (audio minus video) ms: " + ", ".join(f"{d:+.1f}" for d in deltas))
        print(f"mean {sum(deltas) / len(deltas):+.1f} ms")
else:
    print("no audio")
