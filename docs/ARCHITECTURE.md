# Hindsight architecture

```
┌──────────────────────────── Hindsight.exe ────────────────────────────┐
│  WebView2 (React + TS)      created on demand, destroyed in the tray  │
│    Home · My Clips · Editor · Recordings · Settings · Export          │
│         │ typed IPC (invoke / events)      │ media:// (range requests)│
│  ───────┴──────────────────────────────────┴──────────────────────────│
│  src-tauri        commands, tray, hotkeys, controller, perf sampler   │
│  ├── crates/store   SQLite library, projects, settings                │
│  ├── crates/media   FFmpeg: probe, thumbnails, waveforms, export      │
│  └── crates/engine  capture → convert → encode → ring buffer → MP4    │
└───────────────────────────────────────────────────────────────────────┘
          │ child processes, low priority, only when needed
          └── ffmpeg.exe   (never involved in recording)

crates/setup: the installer. One exe that carries the app, compressed with Windows' own
LZMS, installs for the current user without administrator rights, and becomes uninstall.exe.
```

## Recording pipeline

```
Windows Graphics Capture ─┐   (window or monitor, GPU texture)
Desktop Duplication ──────┴─► latest frame ─► D3D11 video processor ─► NV12 texture
                                  ▲              crop + scale + BGRA→NV12, on the GPU
                          pacing thread (high-resolution timer, one wake per frame, picks frames up itself)
                                                                        │
                                   Media Foundation hardware encoder ◄──┘
                                   NVENC / AMF / Quick Sync, texture in, bitstream out
WASAPI loopback ─┐                                                      │
WASAPI process ──┼─► mixer (40 ms ticks) ─► AAC ──────────────┐         │
WASAPI mic ──────┘                                            ▼         ▼
                                                        ┌── packet hub ──┐
                                              replay ring (RAM or disk)  hybrid-MP4 writer
                                                        │                │
                                                  clip.mp4          recording.mp4
```

Frames never leave the GPU until they are compressed. FFmpeg is not part of the
recording path at all; it is used for imports, thumbnails, and exports.

### Decisions

| Decision | Why |
| --- | --- |
| Windows Graphics Capture first, Desktop Duplication as fallback | WGC can capture one window, so the desktop, notifications, and other apps stay out of clips. It needs no DLL injection, so anti-cheat has nothing to object to. |
| Media Foundation hardware MFTs, not three vendor SDKs | One code path reaches NVENC, AMF, and Quick Sync, with D3D11 textures as input. |
| Ring of *encoded* packets | 60 s at 20 Mbps is about 150 MB. Saving is a mux, not an encode. Packets share 1 MB blocks, so nothing is lost to fragmentation. On PCs short on RAM the ring lives on disk. |
| A floor for the quantizer (QP 17 to 22) | Encoders told to average 28 Mbps spend it on a blank menu too. The floor leaves hard scenes alone and makes easy ones 2 to 3 times smaller, in RAM and on disk. A bitrate typed in by hand is used in full. |
| A keyframe at every save | Clips can only start on keyframes, and the next clip should start where this one ended. Asking for one at the key press makes the seam exact to the frame, without re-encoding. If a driver ignores that, up to a second is shown twice rather than lost. Saved footage is released at once. |
| A real-time thread for one program's sound | Windows keeps only about 30 ms of process loopback, whatever buffer is asked for. Versions before 0.7.0 came by every 40 ms and lost a quarter of it. |
| Our own sounds left out | On real devices everything but this process is recorded. Virtual mixers (SteelSeries Sonar, Voicemeeter) play everything twice, so there the device is recorded and our sounds are played on the real one beside it. |
| Start-up memory handed back | Starting the encoder touches 35 MB that is never used again. Eight seconds in, the process returns it. |
| Certain games and guesses | Known programs and game folders are captured at once. Anything else that fills the screen has to stay there first. |
| Own MP4 writer | Replay saves are one sequential write with the index first. Manual recordings are written as fragmented MP4 and finalized in place, so a crash costs about the last two seconds. |
| WebView destroyed when hidden | The UI costs nothing while gaming. Only the native process stays. While it is open behind a game, it is asked to use as little memory as it can. |
| RegisterHotKey on its own thread | No keyboard hook, so no input latency. Windows matches exactly, so in a captured game the combinations with Ctrl, Alt, or Shift on top are registered too. There, and for combinations another program holds, the keys are also looked at directly. |
| Deletes through `IFileOperation` with a veto | Files that Windows would erase for good (no Recycle Bin on that drive, too big for it) are kept instead. The location in the bin is remembered, which makes Undo possible. |
| Text overlays drawn once, by the UI | The export reuses the exact images the preview shows. |
| Exports freeze while a captured game has focus | The encoder belongs to the game. FFmpeg is suspended, not restarted. |
| No network code | The app links no networking library. WebView2 runs with background networking, crash reports, and SmartScreen lookups switched off, and the page may only load local content. |

## Data

* `%APPDATA%\Hindsight\library.db` – clips, collections, projects, settings (SQLite, WAL).
* `%LOCALAPPDATA%\Hindsight\cache` – thumbnails, filmstrips, waveforms, proxies. Safe to delete.
* `Videos\Hindsight` – clips, recordings, and exports, as ordinary MP4 files.

Projects store references to source files plus edit parameters. Source footage is never modified.
