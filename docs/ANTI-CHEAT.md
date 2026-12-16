# Hindsight and anti-cheat

Anti-cheats look for programs that reach into a game: code injected into it, its memory read or
changed, its input faked, windows hidden from screenshots. Hindsight does none of that. It is
built so that there is nothing to find, not so that something is harder to find.

## What it does

| To do this | Hindsight uses | Touches the game? |
| --- | --- | --- |
| Record the picture | Windows Graphics Capture, the interface behind Snipping Tool and Teams. Fallback: Desktop Duplication, which copies the monitor. | No. Windows hands over the finished picture. |
| Record sound | WASAPI loopback, and Windows' own per-program loopback | No |
| Volume per program | Windows' audio session list, and its volume mixer (`ISimpleAudioVolume`) when a setting should change what you hear | No |
| Recognise a game | The foreground window's title and its program's file name (`PROCESS_QUERY_LIMITED_INFORMATION`, what Task Manager uses; the handle is closed at once) | No memory access is asked for |
| Notice that a game started | `SetWinEventHook` with `WINEVENT_OUTOFCONTEXT`, which runs in Hindsight | No code enters other programs |
| Hotkeys | `RegisterHotKey`, and `GetAsyncKeyState` for the keys of your hotkeys, 40 times a second, as OBS does: while a captured game has the focus, or if another program holds the combination. While you set a new hotkey in Settings, all keys are read this way, so that combinations like Alt+Z that another program holds can be chosen. With Strict keybinds on (the default), the moment a hotkey is pressed the keyboard's keys are read once with `GetAsyncKeyState`, to check that no other key is held; the result is used for that press and not saved or logged. Only the names of the keys that made the last press be ignored stay in memory, to show in Settings, until Hindsight closes. | No keyboard hook |
| Input overlay (off unless you turn it on; read only while capturing with it on, or while its Settings tab is open) | `GetAsyncKeyState` for only the keys on the overlay and the mouse buttons, about 250 times a second, and Raw Input for mouse movement and the wheel, received by a hidden window of Hindsight's own. The keyboard is never registered for Raw Input. Nothing is saved or logged. | No hook, nothing injected |
| Notice display changes | A hidden window of its own that receives what Windows broadcasts: resolution changes, display on and off, lock and unlock, sleep | No |
| Read text | Windows' OCR, on a frame of a saved clip | No. It never looks at a running game. |
| Show "Clip saved" | An ordinary small window, created for two seconds and then destroyed | No. It is not drawn into the game. |

## What it does not do

* No DLL injection, no hooks in other programs, no driver, no administrator rights.
* No reading or writing of another program's memory. None of the functions for it
  (`ReadProcessMemory`, `WriteProcessMemory`, `VirtualAllocEx`, `CreateRemoteThread`,
  `SetWindowsHookEx`) is even linked into `hindsight.exe`.
* No fake input. The window library can press Alt to get the focus; Hindsight does not use
  that path.
* No raw keyboard input, and no raw mouse input unless the input overlay is on. The window
  library registers for both by default; Hindsight switches that off. The input overlay registers
  the mouse only, on a hidden window of its own, and stops when it is turned off.
* No hiding. The window that shows messages is named, visible to screen captures, and gone
  between messages. The program has its real name, icon, and version information.

## What cannot be promised

No program can guarantee what somebody else's anti-cheat will do, and nobody at Riot, Epic,
Easy Anti-Cheat, BattlEye, Roblox, or FACEIT has reviewed Hindsight. Capture by itself is what
the programs people already use do, and no anti-cheat we know of objects to it.

Three things to be aware of:

* **The installer and program are not signed.** Windows SmartScreen warns about that, and some
  antivirus programs are wary of it. A code signing certificate is the fix, and it is the most
  useful thing to buy before handing Hindsight to many people.
* **Tournaments** (FACEIT, ESEA, some Vanguard events) may forbid any recorder. Their rules decide.
* **Other programs on the PC** can be the problem. Tools that load themselves into every program,
  such as Windhawk, also end up in games, and in Hindsight.

If a game ever objects, turn off **Show a small message** in Settings, then try **Monitor** as
the capture mode, and report which game it was.

## Keeping it that way

Before a release, the list of functions the program links should still contain none of the above:

```powershell
. .\scripts\env.ps1
objdump -p "$env:CARGO_TARGET_DIR\release\hindsight.exe" | Select-String 'ReadProcessMemory|WriteProcessMemory|VirtualAllocEx|CreateRemoteThread|SetWindowsHookEx|SetThreadContext'
```

`SendInput` and `SetWindowDisplayAffinity` do show up in a full list: the window library contains
them, and Hindsight never calls that code. `GetRawInputData` shows up too; Hindsight calls it only
for the input overlay's mouse movement.
