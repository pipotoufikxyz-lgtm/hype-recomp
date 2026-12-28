# hype-recomp

A static recompilation of the PC game *Hype: The Time Quest* (Ubi Soft, 1999) for current Windows. The game's machine code is translated to C and compiled as a new program. A new part written in Rust draws the picture with Direct3D 11 and adds high frame rates, any screen shape, gamepad support and a free camera.

**This repository contains no game files.** You need your own disc or disc image, and you build the program yourself from your own copy.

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

## What you need

- Windows 10 or 11.
- Your own disc of the game, or an image of it (`.iso`, `.img`, `.bin` or a `.zip` with one of them).
- `MaiDFXvr_bleu.exe` from the patch for newer 3D cards of January 2000. The program on the disc is copy-protected and does not work here. The patch is in [hype_patch.zip](https://www.zeus-software.com/files/nglide/hype_patch.zip), which the [nGlide compatibility list](https://www.zeus-software.com/downloads/nglide/compatibility) links to. It has to be exactly this file:

  ```
  2,299,437 bytes
  SHA-256  ed105a423f6e1bcf0460aa8f7357e2bae3783ca8aadfff8ef8a13b93d967d97d
  ```
- To build:
  - [Python 3](https://www.python.org/downloads/), then `python -m pip install -r requirements.txt`
  - [LLVM](https://github.com/llvm/llvm-project/releases) (`clang-cl` and `lld-link`)
  - [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/) with "Desktop development with C++"
  - [Rust](https://rustup.rs), then `rustup target add i686-pc-windows-msvc`
- Optional: [ffmpeg](https://ffmpeg.org) on your PATH, to convert the movies. Without it the game works but shows no movies.

## Build and install

1. Put `hype_patch.zip` or `MaiDFXvr_bleu.exe` into `original\`.
2. Build:

   ```
   powershell -ExecutionPolicy Bypass -File build.ps1
   ```
3. Double-click `game\Add language.cmd` and give it your disc image or drive. It installs that version, converts its movies and keeps an image in `disc\` for the launcher.
4. Double-click `game\Play Hype.cmd`.

The launcher mounts the disc image, starts the game and ejects the image when you quit. If the game stops with a message, the reason is in `game\recomp.log`.

To add another language, run `game\Add language.cmd` with a disc of that version and set `Language=` in `game\Hype_recomp.ini` to its name.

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

Everything is in `game\Hype_recomp.ini`, with an explanation next to each line: language, movies, frame rate, resolution, aspect ratio, HUD position, gamepad buttons, dead zone, and camera speed and direction.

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

## Related

[CPAGameFixes](https://github.com/lukek19/CPAGameFixes) by lukek19 adds widescreen and higher frame rates to the original program without rebuilding it.

## Legal

The scripts, `runtime.c` and the Rust part are under the [MIT licence](LICENSE). The game, its characters and the pictures of it above belong to Ubisoft and Playmobil. This is a fan project with no connection to either.

Do not upload or share what the build produces. The generated C, `Hype_recomp.exe` and everything the installer puts into `game\` and `disc\` are the game in one form or another. `.gitignore` already keeps them out.
