# hype-recomp

A static recompilation of the PC game *Hype: The Time Quest* (Ubi Soft, 1999) for current Windows. The game's machine code is translated to C and compiled as a new program. A new part written in Rust draws the picture with Direct3D 11 and adds high frame rates, any screen shape, gamepad support and a free camera.

**This repository and the launcher contain no game files.** You need your own disc or disc image, and the launcher builds the game program on your PC from your own copy.

![Ultrawide picture with the health and weapon displays in the corners](docs/images/ultrawide.jpg)

| | |
|---|---|
| ![Camera turned to the front with the right stick](docs/images/free-camera.jpg) | ![German dialogue in widescreen](docs/images/german-dialogue.jpg) |
| ![Fight in the fortress](docs/images/fortress.jpg) | ![Flying the dragon](docs/images/dragon.jpg) |

## Status

All 37 levels start and run, and saving, loading, the menus and the movies work. In automated tests every level ran for about 40 seconds with random key presses and none of them crashed.

**Nobody has played it from start to finish yet**, so expect the odd problem. See [Known gaps](#known-gaps).

## Features

- Frame rates up to your screen's refresh rate. The game's logic runs at a fixed 60 steps per second, and the extra pictures show positions in between.
- Any resolution and aspect ratio, with health, weapon and items in the corners of the screen. Menus and the inventory stay 4:3.
- Gamepad (XInput) with buttons you can reassign, and rumble.
- Free camera on the right stick.
- Several language versions side by side, each with its own saved games. English and German have been tried.
- Logo, intro and ending movies in the game window.
- Antialiasing, anisotropic filtering, render scale, window or full screen.

## Install

| | |
|---|---|
| ![The launcher while it rebuilds the game](docs/images/launcher-install.jpg) | ![The launcher with two versions installed](docs/images/launcher-play.jpg) |

You need 64-bit Windows 10 or 11, about 2.7 GB of free space while it installs, an internet connection, and your own disc of the game or an image of it (`.iso`, `.img`, `.bin` or a `.zip` with one of them).

1. Download `HypeLauncher.exe` from the [releases page](https://github.com/pipotoufikxyz-lgtm/hype-recomp/releases) and start it.
2. Choose your disc image, drop it on the window, or put the disc into a drive.
3. Press **Install the game**. This downloads 323 MB and took about 4 minutes on the PC it was tested on, mostly for the movies.
4. Press **Play**.

The launcher downloads a compiler, Python and ffmpeg, rebuilds the game program from your copy on your PC, copies the files from the disc and converts the movies. Every download is checked against a known SHA-256, and the tools are deleted at the end. The installed game takes about 1.3 GB, half of which is the disc image that is kept for playing.

You can stop at any time and go on later. The other pages change the settings, list the controls and add further language versions.

- **Windows may warn you** that the publisher is unknown, because the program is not signed. "More info" and then "Run anyway" starts it.
- **If the window stays away** with a message about WebView2, install [Microsoft Edge WebView2](https://developer.microsoft.com/microsoft-edge/webview2/). Windows 11 already has it.
- **If the game patch cannot be downloaded,** the launcher asks for `hype_patch.zip`. See [the game patch](#the-game-patch).
- **To uninstall,** delete the folder (`C:\Games\Hype` unless you chose another one) and the shortcut on the desktop. Your saved games are in that folder too. The launcher's own small files are in `%LOCALAPPDATA%\hype-recomp` and `%APPDATA%\hype-recomp`.

## The game patch

The program on the disc is copy-protected and does not work here. The launcher uses `MaiDFXvr_bleu.exe` from the patch for newer 3D cards of January 2000 instead. It is in [hype_patch.zip](https://www.zeus-software.com/files/nglide/hype_patch.zip), which the [nGlide compatibility list](https://www.zeus-software.com/downloads/nglide/compatibility) links to. If that site does not answer, the [Internet Archive has the same file](https://web.archive.org/web/20191010194906id_/https://www.zeus-software.com/files/nglide/hype_patch.zip). It has to be exactly this one:

```
MaiDFXvr_bleu.exe, 2,299,437 bytes
SHA-256  ed105a423f6e1bcf0460aa8f7357e2bae3783ca8aadfff8ef8a13b93d967d97d
```

## Build it by hand

For working on the code. You need:

- [Python 3](https://www.python.org/downloads/), then `python -m pip install -r requirements.txt`
- [LLVM](https://github.com/llvm/llvm-project/releases) (`clang-cl` and `lld-link`) and [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with "Desktop development with C++". Alternatively set `LLVM_MINGW` to the folder of an unpacked [llvm-mingw](https://github.com/mstorsjo/llvm-mingw/releases), which is what the launcher does.
- [Rust](https://rustup.rs), then `rustup target add i686-pc-windows-msvc`
- Optional: [ffmpeg](https://ffmpeg.org) on your PATH, to convert the movies

Then:

1. Put `hype_patch.zip` or `MaiDFXvr_bleu.exe` into `original\`.
2. Run `powershell -ExecutionPolicy Bypass -File build.ps1`.
3. Double-click `game\Add language.cmd` and give it your disc image or drive. For another language, run it again with that disc and set `Language=` in `game\Hype_recomp.ini` to its name.
4. Double-click `game\Play Hype.cmd`. It mounts the disc image, starts the game and ejects the image when you quit.

`build.ps1 -Launcher` builds `launcher\HypeLauncher.exe`. That needs only Rust, not the game. `node launcher\preview.mjs` shows its pages in a browser with made-up states.

If the game stops with a message, the reason is in `game\recomp.log`.

## Controls

| Keyboard | Gamepad | What it does |
|---|---|---|
| Arrows | Left stick | Move |
| Left Shift | Push the left stick far | Run (Caps Lock switches running on and off) |
| Space | X | Act or attack |
| Ctrl | A | Jump; A also confirms in menus |
| X | RT | Draw the sword; RT switches between sword and crossbow |
| Z (the key next to left Shift on a US keyboard) | RT | Draw the crossbow |
| P | LB | Shield |
| Alt | LT | Strafe |
| Enter | B | Use magic |
| Delete | RB | Next magic |
| Tab | Y | Inventory |
| End | Control pad up | Map |
| 1, 2, 3 | Control pad left, right, down | Life potion, magic potion, both |
| 0 on the number pad | Press the left stick | Look around in first person |
| Backspace | Back | Skip a cinema scene |
| Esc | Start | Menu |
| | Right stick | Turn the camera |
| | Press the right stick | Camera back behind Hype |

- Gamepad buttons press the keys you chose in the game's own options, so changing a key there does not break the gamepad.
- You save at a lectern with the action key. With a gamepad, A stores the game under the date and time.
- When you die, the Game Over picture stays up for 9 seconds and no key skips it. The original does the same.
- Escape, Enter, Space, Backspace or a gamepad button skips a movie.

## Settings

The launcher has the common ones. Everything is in `game\Hype_recomp.ini`, with an explanation next to each line: language, movies, frame rate, resolution, aspect ratio, HUD position, gamepad buttons, dead zone, and camera speed and direction.

The free camera only changes what you see. It is off in cinema scenes, in first person, on the dragon and where the game uses a distant fixed camera.

## How it works

1. `recomp/discover.py` follows the program's jumps and calls to separate code from data.
2. `recomp/translate.py` turns every function into C, using `recomp/lifter.py` for the single instructions, and compiles it.
3. `recomp/link.py` links that with `recomp/runtime/runtime.c`, which connects the translated code to Windows.
4. At the functions listed in `recomp/hooks.txt`, the game calls into `hype_modern.dll`, the Rust part in `recomp/modern`.

At start-up the program reads the game's data from your `MaiDFXvr_bleu.exe`, so that file has to stay next to it. None of its original instructions are executed.

| Path | What it is |
|---|---|
| `recomp/modern/src/render.rs`, `glide.rs` | Direct3D 11 renderer behind the game's Glide calls |
| `recomp/modern/src/pace.rs`, `interp.rs` | Frame pacing and motion between two steps |
| `recomp/modern/src/hud.rs`, `camera.rs`, `pad.rs`, `movie.rs` | Interface, free camera, gamepad, movies |
| `recomp/functions.txt` | Start addresses of functions, to help `discover.py` |
| `launcher/src/install.rs`, `disc.rs`, `game.rs` | The installation, the disc reader, and settings, disc and start of the game |
| `launcher/ui/` | The launcher's window, a web page |
| `tests/` | Runs the game on a private desktop with scripted keys |
| `build/` | Generated C, object files and test pictures (not in the repository) |

After a change in the Rust part only, run `build.ps1 -RustOnly`.

To try every level for 40 seconds, four games at a time: `python tests\level_sweep.py 40 4`. The tests mute the game and do not touch your screen or keyboard.

## Known gaps

- The game has not been played from start to finish. The ending movie was tested by starting it directly.
- Gamepad support was tested with simulated input. No real gamepad was connected, and rumble is untested.
- The tests ran muted, so nobody has listened to the music and voices yet.
- With the camera turned around right at the start of some levels, you can see that the world ends behind the entrance door.
- The four sound plug-ins (`DLL` on the disc) are still the original 1999 files.
- The translated C works as a program, but it has no original names or comments and is hard to read. This is a recompilation, not a readable decompilation.
- Language versions other than English and German have not been tried.
- The launcher was tested with the English and German disc images, on one Windows 11 PC. A real disc in a drive, other versions and Windows 10 have not been tried.

## Related

[CPAGameFixes](https://github.com/lukek19/CPAGameFixes) by lukek19 adds widescreen and higher frame rates to the original program without rebuilding it.

## Legal

The scripts, `runtime.c`, the Rust part and the launcher are under the [MIT licence](LICENSE). The launcher's look follows the theme Squeeze of [Hallmark](https://github.com/nutlope/hallmark), and its fonts Gabarito and Manrope are under the [SIL Open Font License](launcher/ui/fonts). The game, its characters and the pictures of it in this repository and in the launcher belong to Ubisoft and Playmobil. This is a fan project with no connection to either.

Do not upload or share what the build produces. The generated C, `Hype_recomp.exe` and everything the installer puts into `game\` and `disc\` are the game in one form or another. `.gitignore` already keeps them out.
