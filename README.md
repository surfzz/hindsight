# Hindsight

A Windows desktop app for gamers: keeps the last moments of your game in memory, saves them
with a hotkey, and lets you trim, combine, and export them without another program.

[![Downloads](https://img.shields.io/github/downloads/surfzz/hindsight/total?label=Downloads&color=4C7DFF&style=for-the-badge)](../../releases/latest)
[![Support me on Ko-fi](https://img.shields.io/badge/Support%20me%20on-Ko--fi-FF5E5B?logo=ko-fi&logoColor=white&style=for-the-badge)](https://ko-fi.com/srfzz)

![Hindsight](docs/images/app.png)

## Download

Get `Hindsight-Setup-1.2.43.exe` from [Releases](../../releases/latest), run it, and click
Install. It needs no administrator rights. The installer is not code-signed, so Windows may say
"Windows protected your PC": click **More info**, then **Run anyway**.

![The Hindsight installer](docs/images/installer.png)

To check that your download is the real one, run this in PowerShell and compare the result with
the SHA-256 on the release page:

```powershell
Get-FileHash .\Hindsight-Setup-1.2.43.exe
```

## Is it safe?

The source is here so anyone can check. In short:

* **No network code.** The app includes no networking library, so it cannot send or receive
  anything. Open Resource Monitor, Network tab, while it runs: Hindsight has no connections.
* **No keylogging.** It looks at the keys of your own hotkeys and, if you turn on the input
  overlay, the keys you put on it and your mouse. With **Strict keybinds** on (the default), the
  moment a hotkey is pressed it also checks once whether any other key is held, and forgets the
  answer. Nothing you press is stored, logged, or sent.
* **Nothing injected into games.** It records with Windows Graphics Capture, the interface
  Snipping Tool and Teams use. See [docs/ANTI-CHEAT.md](docs/ANTI-CHEAT.md).
* **Your clips stay on your PC.** There is no account and no cloud.

* **Instant replay**: the last 15, 30, 60, 90, or 120 seconds, or any length from 5 seconds to
  10 minutes, saved in about 0.2 s without re-encoding.
* **No repeated footage**: save 30 seconds, press again 5 seconds later, and the second clip is the
  5 seconds since. Can be turned off in Settings.
* **Manual recording** with pause and crash-safe files.
* **Audio tracks** as you like them: a mix plus desktop and microphone, just those two, or one. The
  editor rebalances two- and three-track files, from other recorders too.
* **Volume per program**: make Discord or Spotify quieter or silent in your clips, and if you
  like in your ears too. Needs Windows 10 version 2004 or newer for the recording part.
* **Read text** from a clip: pause, press T, drag over a username or ID, copy it. Uses Windows' own
  OCR, on your PC.
* **Capture that heals itself**: if pictures stop coming, turn black, or the display changes, the
  capture is reopened without losing the replay, and the log says why.
* **Make clips smaller**: one click, or automatically after a few days, re-encodes clips with AV1
  (HEVC on older cards) on the graphics card at about half the size, looking the same.
* **Colors per game**: give each game its own brightness, contrast, saturation, and LUT. It is
  applied on the graphics card while recording, so clips are saved that way.
* **LUTs**: import color looks as .cube, .3dl and other 3D LUT files, set how strong they are, and
  use them per game while recording or per clip in the editor. Hindsight keeps its own copy.
* **Gradient theme**: pick two colors and an angle, and the whole app takes them on.
* **Drag clips out**: drag a clip from the library straight into Discord, a folder, or any app
  that takes files.
* **Now playing**: the song from Spotify, Apple Music, TIDAL and other players, as a notch, a
  glass card, or an island, on your screen, in your clips, or both. Hover the island on your screen
  and it opens with previous, play/pause and next buttons. Drag it wherever you want it. It
  is an ordinary window, so it shows in screen shares and is never hidden from capture.
  Shown when the song changes or the whole time, colored from the cover art or your own color, with
  an equalizer that follows the music. Read from Windows' media controls and the player's own
  sound, on your PC.
* **Input overlay**: show the keys you press and your mouse in your clips and recordings, so
  viewers can follow along. Keys, M1 and M2 with clicks per second, and a mouse pad with a short
  trail and roughly how far the mouse moved. Pick a layout or your own keys, and the colors keys
  and the trail light up in. It is drawn into the video, not onto your screen, and is off until
  you turn it on. Only the keys on the overlay and your mouse are read, with no hooks and nothing
  injected into games, and nothing you press is saved or logged. Anyone who watches a clip sees
  the keys you pressed, so leave it off when you type something private.
* **Proof mode**: one switch (and an optional hotkey) that puts every gameplay key, M1 and M2
  with clicks per second, mouse movement and the date and time (to a tenth of a second, with the
  UTC offset) into clips and recordings, as supporting evidence of what your hands were doing.
  Keys only count while the captured game is in front, and they are hidden while you type in chat
  (from / or Enter, or 4 different text keys outside the block each within 1.2 s in a chat opened
  by clicking, until Enter, Esc or a click). The left-hand gameplay block is always drawn; every
  other key and button pops up beside it as a small chip with its real name (letters and
  punctuation as the keyboard layout in use types them, plus Backspace, F keys, arrows, the number
  pad, right Shift/Ctrl/Alt, M4/M5) and fades after release. Nothing is saved or logged, and no list of apps is recorded. A video can still
  be edited, so it is not tamper-proof.
* **Zoom while watching**: scroll over a clip to zoom in where the cursor is, drag to look around,
  0 to go back.
* **Library** with search, filters, favorites, collections, hover previews, and import.
* **Timeline editor**: trim, split, reorder, transitions, fades, speed, crop, color (brightness,
  contrast, saturation, looks, LUTs), motion blur from blended frames, text, music, undo,
  in 16:9, 9:16, and 1:1.
* **Export** to MP4 (H.264, HEVC) or WebM up to 4K, on the graphics card where possible.
* **Trash button on every clip**: one click moves it to the Recycle Bin, with Undo.
* **Offline**: no account, no internet. Hindsight never connects to the network, and your clips
  never leave your PC.
* **No administrator rights**: it installs for your Windows account only.

How it is built: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
What it costs while gaming, measured: [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
What it does and does not do around games: [docs/ANTI-CHEAT.md](docs/ANTI-CHEAT.md).

## Using it

1. Run the installer and click Install.
2. Start a game. With **Active game** selected (the default), capture begins by itself.
3. Press **Alt+F8** after a good moment. The clip is in My Clips.

| Default hotkey | Action |
| --- | --- |
| Alt+F8 | Save replay |
| Alt+F7 | Start or stop recording |
| Alt+F6 | Pause or resume recording |
| Alt+F11 | Mute or unmute microphone |
| Alt+F12 | Open Hindsight |

Caps Lock works as a hotkey too. Windows still turns capitals on and off when you press it.

**Strict keybinds** (Settings > Hotkeys, on by default): a hotkey only works when exactly its keys
are held. Crouching on Ctrl while walking on W and pressing E does not set off a Ctrl+E hotkey.
Mouse buttons and a controller's own buttons never stop one, but keyboard keys that controller or
remapping software sends in their place do. A game that uses exactly the same combination with
nothing else held cannot be told apart from the hotkey, so pick a combination the game does not use.

Closing the window keeps capture running in the tray. Quit from the tray icon. To have it ready
after every restart, turn on **Start with Windows** in Settings, in the tray menu, or in the
menu at the top left.

In the editor: Space plays, S splits, T adds text, M mutes, Del deletes, ←/→ steps frames
(Shift for ten), Ctrl+Z/Y undoes and redoes, Ctrl+wheel zooms the timeline, Ctrl+E exports.
In the player: I and O set the trim points, comma and period step frames.

## Requirements

Windows 10 1903 or newer (Windows 11 recommended: no capture border, lower capture overhead),
and WebView2, which Windows 11 includes. For hardware encoding: an NVIDIA GTX 600, AMD GCN, or
Intel 6th generation GPU or newer, with a current driver. Without one, the CPU is used.

## Building

Install once:

| Dependency | Why | Get it |
| --- | --- | --- |
| Node.js 22+ | Builds the interface | `winget install OpenJS.NodeJS` |
| Rust (GNU toolchain) | Builds everything else | rustup, host `x86_64-pc-windows-gnu` |
| WinLibs GCC | Linker and C compiler | `winget install BrechtSanders.WinLibs.POSIX.UCRT` |
| FFmpeg 9.1 | Bundled for import and export | `.\scripts\fetch-ffmpeg.ps1` |

The Microsoft toolchain (Visual Studio C++ workload, host `x86_64-pc-windows-msvc`) works too.

```powershell
npm install
.\scripts\fetch-ffmpeg.ps1
. .\scripts\env.ps1          # PATH, and a build folder without spaces (windres needs that)
npm run app                  # development
npm run package              # release\Hindsight-Setup-<version>.exe
```

The license allows building only to check that the source matches the official release.

Tests and checks:

```powershell
cargo test --workspace
npm run typecheck
cargo run --release -p hindsight-media --example export_smoke -- a.mp4 b.mp4 outdir
python scripts\verify_capture.py <ffmpeg.exe> <recording of bench-game.mp4>
python scripts\verify_audio.py <ffmpeg.exe> <recording of a steady tone.mp4>
python scripts\benchmark.py <dir with bench-game and engine-cli> result.json
```

`HINDSIGHT_HOME` points the app at another data folder. Building with `--features e2e` and
setting `HINDSIGHT_DEBUG_PORT` lets tests drive the window; installers never include it.

## Layout

```
crates/engine        capture, encoding, audio, replay buffer, MP4 writing. No UI, no FFmpeg.
crates/media         everything that runs FFmpeg
crates/store         SQLite library, projects, settings
crates/setup         the installer and uninstaller
src-tauri            the app: commands, capture control, tray, hotkeys, overlays, exports
src                  React interface, one folder per feature
scripts              toolchain, installer build, benchmark, verification
```

## Known limits

* **Exclusive fullscreen**: borderless and Windows 11 "optimized" fullscreen work. A few old
  games with true exclusive fullscreen cannot be captured as a window; use Monitor mode.
* **No game hooking, on purpose**: it would be a little cheaper, but injecting code into games
  risks anti-cheat bans. See [docs/ANTI-CHEAT.md](docs/ANTI-CHEAT.md).
* **Unknown fullscreen programs** count as games after four seconds, or twenty while another game
  is being captured, so that screenshot tools do not throw the replay away.
* **HDR** games are captured in SDR.
* **Imported files with two audio tracks** are taken to be desktop and microphone, as NVIDIA records
  them. If the first is already a mix, turn the second down in the editor.
* **The clip sound** stays out of recordings. The exceptions: an output device chosen by hand, and
  Windows versions before 2004.
* **Desktop Duplication** (the fallback method) does not include the hardware cursor.
* **Programs that start playing** while some programs have their own volume are picked up within
  half a second; that first half second is not in the clip. Windows' own sounds are left out then.
* **Motion blur** blends the frames that were recorded; it does not invent new ones in between, as
  tools with AI interpolation do. 120 FPS clips blend 2 frames at 60 FPS and 4 at 30; 60 FPS clips
  need a 30 FPS export. The preview while playing is an approximation, the export is exact.
* **Read text** reports how well three reads agree as its confidence, because Windows' OCR gives
  none. Without an OCR language installed in Windows it cannot read; there is no Tesseract fallback.
* **Games running as administrator** may swallow hotkeys unless Hindsight runs as administrator.
* **AMD and Intel encoders** use the same code path as NVIDIA's but have not been tested on real
  hardware yet.
* **GPL**: the bundled FFmpeg is a separate program under the GPL, and its license file is
  installed next to it.

## License

Source available, all rights reserved. You may read the code and install and use the official
release. You may not copy, modify, or redistribute the code or the program. The full terms are in
[LICENSE](LICENSE).

The export-done wave is drawn by [distortion-waves](https://www.npmjs.com/package/distortion-waves)
by Jakub Antalik, under the MIT license. Its license is in
[third-party/distortion-waves/LICENSE](third-party/distortion-waves/LICENSE) and is installed as
`licenses\distortion-waves.txt`.
