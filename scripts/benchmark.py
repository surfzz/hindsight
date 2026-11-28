import json
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

bin_dir, out_file = Path(sys.argv[1]), Path(sys.argv[2])


def option(name, default):
    return type(default)(sys.argv[sys.argv.index(name) + 1]) if name in sys.argv else default


REPS = option("--reps", 3)
SECONDS = option("--seconds", 15)
FULLSCREEN = "--fullscreen" in sys.argv
WARMUP = 4

SCENES = {
    "GPU-bound, 1440p": ["--load", "300"],
    "High FPS, 1440p": ["--load", "120"],
    "CPU saturated, 1440p": ["--load", "120", "--cpu", "16"],
}
CONFIGS = {
    "off": None,
    "Performance (1080p60, 13.5 Mbps)": ["--height", "1080", "--fps", "60", "--bitrate", "13500", "--quality", "0"],
    "Balanced (1440p60, 28.5 Mbps)": ["--fps", "60", "--bitrate", "28500", "--quality", "50"],
    "Quality (1440p60, 54 Mbps)": ["--fps", "60", "--bitrate", "54000", "--quality", "100"],
    "Balanced at 120 FPS (50 Mbps)": ["--fps", "120", "--bitrate", "50000", "--quality", "50"],
}

smi = shutil.which("nvidia-smi")


def gpu_sample():
    if not smi:
        return None
    try:
        r = subprocess.run(
            [smi, "--query-gpu=utilization.gpu,utilization.encoder,power.draw", "--format=csv,noheader,nounits"],
            capture_output=True, text=True, timeout=5).stdout
        gpu, enc, power = [float(x) for x in r.strip().splitlines()[0].split(",")]
        return {"gpu": gpu, "encoder": enc, "watts": power}
    except Exception:
        return None


def run(scene, config):
    tmp = Path(tempfile.mkdtemp(prefix="hsbench"))
    game = [str(bin_dir / "bench-game.exe"), "--width", "2560", "--height", "1440", "--warmup", str(WARMUP),
            "--seconds", str(SECONDS), "--tail", "5", "--json", str(tmp / "game.json"), *SCENES[scene]]
    if FULLSCREEN:
        game.append("--topmost")
    g = subprocess.Popen(game, stdout=subprocess.PIPE, text=True)
    time.sleep(1.2)
    rec = None
    if CONFIGS[config] is not None:
        rec = subprocess.Popen(
            [str(bin_dir / "engine-cli.exe"), "record", "--window", "Hindsight Bench Game", "--seconds",
             str(WARMUP + SECONDS - 1), "--replay", "60", "--audio", "system", "--out", str(tmp), *CONFIGS[config]],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    time.sleep(WARMUP + SECONDS / 2 - 1.2)
    gpu = gpu_sample()
    g.wait()
    result = json.loads((tmp / "game.json").read_text())
    if rec:
        text = rec.communicate(timeout=60)[0]
        for line in text.splitlines():
            if line.startswith("{") and "encodedFps" in line:
                result["recorder"] = json.loads(line)
                if result["recorder"]["targetLost"]:
                    print("  discarded: the test window closed before the recorder was done", flush=True)
                    return run(scene, config)
            if line.startswith("{") and "saveTookMs" in line:
                result["save"] = json.loads(line)
    result["gpu"] = gpu
    shutil.rmtree(tmp, ignore_errors=True)
    return result


data = {}
total = len(SCENES) * len(CONFIGS) * REPS
done = 0
for rep in range(REPS):
    for scene in SCENES:
        names = list(CONFIGS)
        for config in names[rep % len(names):] + names[:rep % len(names)]:
            r = run(scene, config)
            data.setdefault(scene, {}).setdefault(config, []).append(r)
            done += 1
            print(f"[{done}/{total}] {scene} | {config}: {r['avgFps']:.1f} fps, 1% low {r['low1Fps']:.1f}", flush=True)
            out_file.write_text(json.dumps(data, indent=1))
            time.sleep(1)


def med(rows, f):
    vals = [f(r) for r in rows if f(r) is not None]
    return statistics.median(vals) if vals else float("nan")


lines = []
for scene, configs in data.items():
    base = configs["off"]
    b_avg, b_low = med(base, lambda r: r["avgFps"]), med(base, lambda r: r["low1Fps"])
    spread = max(r["avgFps"] for r in base) / min(r["avgFps"] for r in base) - 1
    lines += [f"\n### {scene}\n", f"Run-to-run spread with recording off: {spread * 100:.1f}%\n",
              "| Recording | Avg FPS | 1% low | 0.1% low | Recorder CPU (of all cores) | Recorder RAM | Frames dropped | GPU encoder | Power |",
              "|---|---|---|---|---|---|---|---|---|"]
    for config, rows in configs.items():
        avg, low, low01 = (med(rows, lambda r, k=k: r[k]) for k in ("avgFps", "low1Fps", "low01Fps"))
        rec = [r for r in rows if "recorder" in r]
        cores = 16
        cpu = med(rec, lambda r: r["recorder"]["cpuPercentOfOneCore"] / cores) if rec else None
        ram = med(rec, lambda r: r["recorder"]["memoryMb"]) if rec else None
        dropped = sum(r["recorder"]["droppedEncoder"] + r["recorder"]["droppedLate"] for r in rec) if rec else None
        frames = sum(r["recorder"]["sessionFps"] * r["recorder"]["wall"] for r in rec) if rec else None
        enc = med(rows, lambda r: r["gpu"] and r["gpu"]["encoder"])
        watts = med(rows, lambda r: r["gpu"] and r["gpu"]["watts"])
        d = lambda v, b: "" if config == "off" else f" ({(v / b - 1) * 100:+.1f}%)"
        lines.append(
            f"| {config} | {avg:.1f}{d(avg, b_avg)} | {low:.1f}{d(low, b_low)} | {low01:.1f} | "
            f"{'' if cpu is None else f'{cpu:.2f}%'} | {'' if ram is None else f'{ram:.0f} MB'} | "
            f"{'' if dropped is None else f'{int(dropped)} of {int(frames)}'} | {enc:.0f}% | {watts:.0f} W |")
print(re.sub(r"\n{3,}", "\n\n", "\n".join(lines)))
