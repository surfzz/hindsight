# What recording costs

Measured on 24 November 2026. Read the limits first: the numbers are real, but they are not
from real games.

**Machine**: Ryzen 7 7700 (8 cores, 16 threads), RTX 5070, 32 GB, 2560×1440 at 200 Hz,
Windows 11 build 26300, driver 32.0.16.1742.

**Workload**: `bench-game`, an uncapped Direct3D 11 renderer at 2560×1440 with adjustable
shader load. It stands in for a demanding game; it is not one.

**Method**: recording on and off, interleaved so background noise hits both, medians. Recording
was the real engine: window capture, NVENC H.264, desktop audio, replay buffer in memory.

## Version 0.3.0: less memory, less CPU

Same PC, same test scene at 2560x1440, desktop audio, 30 s of replay with the buffer full, old
and new one after the other, measured the way Task Manager counts. CPU is in processor cycles,
because the usual counters miss most of the work of a program that wakes up for a fraction of a
millisecond.

| | 0.2.0 | 0.3.0 |
|---|---|---|
| Memory, 60 FPS at 28.5 Mbps | 151 MB, recorder alone | **49 MB, whole app** |
| Memory, 120 FPS at 64.5 Mbps | 292 MB, recorder alone | **65 MB, whole app** |
| CPU, 60 FPS (million cycles/s) | 82 to 88 | **66 to 68 (-20%)** |
| CPU, 120 FPS (million cycles/s) | 252 | **207 (-18%)** |
| Bitrate this scene needed, 60 FPS | 28.5 Mbps | 11 Mbps, same picture (PSNR 52 dB between them) |
| Window open behind a game | | 16 MB, and 99 MB for the browser engine |
| Frames lost | 0 or 1 | 0 |
| Picture against sound | 18.6 to 20.9 ms late | 17.7 to 20.4 ms late |

The last row includes the delay of the test itself. It is there to show that nothing moved; one
run of the new version measured 31.9 ms and could not be reproduced.

Where the memory went: about 35 MB was start-up memory of the graphics driver, and most of the
rest were bits the encoder spent because it was allowed to. **The second part depends on the
game.** The test scene is smooth; a game full of grass and particles needs its whole bitrate, and
then a 30 s buffer at 28.5 Mbps is 107 MB again. Memory the app returned is still part of its
"commit size", which shrank less: 225 to 160 MB in the first row.

66 million cycles a second are 1.7% of one core of this processor, or 0.11% of all 16 threads.

Taking a screenshot used to restart the recorder twice and throw the replay away, because
Windows' Snipping Tool fills the screen and was taken for a game. That also showed up as a spike
of CPU in every screenshot of Task Manager. It no longer happens.

Playing a clip used to redraw the whole player with every screen refresh. Script time over the
same five seconds of playback went from 1100 to 56 ms. On a PC made four times slower, the
position bar moved in 777 of 800 screen refreshes instead of 295.

The tables below were measured with 0.1.0.

## Limits of these numbers

* **No real game was measured**, and neither was input latency, AMD or Intel graphics, 4K, or
  sessions of several hours.
* **The test window was covered by other windows**, because the PC was in use. A fullscreen game
  takes a different path through Windows; use `--fullscreen` for that.
* **The PC was in use** (Discord, browser, audio software). Runs with recording off varied by
  1.3% to 4.9%.
* **The tables below slightly understate the cost.** In those runs recording covered about 82%
  of the measured time, so the true figures are roughly a fifth larger. The script has since
  been corrected. A corrected rerun had to be discarded after its first round, because another
  program started using the graphics card. That one clean round showed −5% to −7% in the
  GPU-bound scene.

**Expect 4 to 7% of average FPS when a game already uses the whole graphics card, and 1 to 3%
when there is headroom.**

## GPU-bound, 175 FPS without recording

The worst case: the graphics card has nothing to spare. Three runs each.

| Recording | Average FPS | 1% low | Recorder CPU | Recorder RAM | Frames lost | Encoder load |
|---|---|---|---|---|---|---|
| Off | 174.5 | 143.0 | | | | 0% |
| Performance (1080p60) | 168.5 (−3.4%) | 136.2 (−4.7%) | 0.20% | 118 MB | 0 of 1982 | 7% |
| Balanced (1440p60) | 165.2 (−5.3%) | 127.0 (−11.2%) | 0.12% | 123 MB | 0 of 1981 | 23% |
| Quality (1440p60) | 164.8 (−5.5%) | 135.5 (−5.3%) | 0.26% | 162 MB | 0 of 1981 | 32% |
| 1440p at 120 FPS | 159.1 (−8.8%) | 125.7 (−12.1%) | 0.27% | 153 MB | 37 of 3935 | 45% |

CPU is the share of all 16 threads. RAM includes the replay buffer, which had about 13 seconds
in it; a full 60 seconds in Balanced needs about 215 MB.

Afterwards the compositor was asked for fewer surplus frames. Six runs each, recording active
for 93% of the measurement, Balanced:

| Balanced | Average FPS | 1% low |
|---|---|---|
| Off | 176.5 | 152.2 |
| Before the change | 169.9 (−3.7%) | 147.6 (−3.0%) |
| **After the change (shipped)** | **170.2 (−3.6%)** | **150.3 (−1.2%)** |

Lowering the recorder's GPU priority made the game no faster and the recording worse, so the
raised priority stays.

## High frame rate, 432 FPS without recording

| Recording | Average FPS | 1% low | Frames lost |
|---|---|---|---|
| Off | 432.1 | 319.7 | |
| Performance | 425.3 (−1.6%) | 304.5 (−4.8%) | 0 of 1980 |
| Balanced | 419.8 (−2.8%) | 295.0 (−7.7%) | 0 of 1980 |
| Quality | 426.8 (−1.2%) | 303.6 (−5.1%) | 0 of 1980 |
| 1440p at 120 FPS | 411.1 (−4.9%) | 332.8 (+4.1%) | 3 of 3961 |

## Every CPU thread busy

With 16 extra threads of pure computation, runs *without* recording varied by 32%, so nothing
can be said about FPS. What was checked instead is the recording itself: seven files captured
under that load all have exactly 60.00 FPS with no gap over 17 ms.

That check also found a bug, since fixed: the thread that saves a replay could start up to two
seconds late, and the clip lost its beginning. The footage is now secured at the key press.

## Other measurements

| | |
|---|---|
| Saving a replay | 0.16 to 0.18 s, including a 0.15 s wait for trailing audio |
| Hotkey to clip in the library | 0.5 to 0.7 s, including starting the script that pressed it |
| Idle in the tray, not capturing | 10 MB, one process |
| Window open | 110 to 240 MB more, all released when it closes |
| Recording accuracy | 60.00 and 120.00 FPS, no duplicate frames, no drift over the clip |
| Audio/video offset | −13 to +14 ms, under one frame at 60 FPS |
| Killed mid-recording | the file still plays; about the last two seconds are lost |
| Quit mid-recording | recording finalized, process gone in 0.4 s |

## Reading it

Recording costs almost no CPU or memory and loses practically no frames. It is **not** free on
the graphics card. Most of the cost is Windows handing over the picture, which is why the
presets differ less in FPS than in file size. If every frame counts, use Performance.

## Run it yourself

```powershell
. .\scripts\env.ps1
cargo build --release -p hindsight-engine --bins
python .\scripts\benchmark.py "$env:CARGO_TARGET_DIR\release" result.json --reps 3 --seconds 15 --fullscreen
```

Close other programs that use the graphics card first. For a real game, compare its own
benchmark (or PresentMon) with background capture off and on in Settings, in the same scene.
