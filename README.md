# The Third Age

[![MIT license](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

English · [Deutsch](README.de.md)

A native Mac version of the 2004 GameCube game "The Lord of the Rings: The Third Age", made by static recompilation: the game's
own code is translated ahead of time and runs directly on Apple silicon, without an emulator. You supply your own two discs.

<img src="docs/images/battle-hd.jpg" width="100%" alt="Screenshot of a battle in the forest of Eregion: Berethor with sword and shield and Idrial in a red robe face an orc, with the German battle menu at the bottom left">

<sub>A battle in Eregion at 3x resolution with 4x HD textures. HD textures are off by default. All screenshots use the brightness setting 140 %.</sub>

**Unofficial fan project**, not affiliated with or endorsed by Nintendo, Electronic Arts or any other rights holder. **No game data is included.**

## What you need

| | |
| --- | --- |
| **Mac** | Apple silicon (M1 or later) with macOS 14 or later. Developed and tested on an M4 only. |
| **The game** | Your own copy of both discs of the **German** release (G3AD69) as ISO files, about 1.5 GB each. Other language versions do not work; the app checks this and says so. RVZ files must be converted first: in Dolphin, right-click the game, Convert File, format ISO. |
| **Tools for building** | Xcode command line tools, CMake and Rust, all free. See below. |
| **Disk space** | About 600 MB for building, plus the ISOs. HD textures take extra space as you play, and setting them up needs about another 600 MB. |
| **Controls** | Keyboard or a game controller; every button can be remapped. |

There is **no finished app to download**: it would contain the translated game code, which belongs to its rights holders. So
everyone builds it from their own disc. That takes a few commands and about a minute on an M4.

## Building and playing

1. Install the tools ([Homebrew](https://brew.sh) is the easiest way):

   ```sh
   xcode-select --install
   brew install cmake rust
   ```

2. Get the source code and the translator:

   ```sh
   git clone https://github.com/MorastBlitz/das-dritte-zeitalter-recomp && cd das-dritte-zeitalter-recomp
   git clone https://github.com/sp00nznet/gcrecomp tools/gcrecomp
   git -C tools/gcrecomp checkout -b third-age 67491ae
   git -C tools/gcrecomp apply ../../patches/gcrecomp-third-age.patch
   cmake -S tools/gcrecomp -B tools/gcrecomp/build -DCMAKE_BUILD_TYPE=Release
   cmake --build tools/gcrecomp/build --target gcrecomp_recompiler
   ```

3. Translate the game and create the app. Replace `disc1.iso` with the path to your first disc and keep the quotes:

   ```sh
   mkdir -p dol && python3 -I scripts/extract_dol.py "disc1.iso" dol/main.dol
   sh scripts/build.sh
   sh scripts/make_app.sh
   ```

4. Open `Das dritte Zeitalter.app` (the app keeps the German name, like the game version it needs). On the first start it asks
   for the two ISO files and remembers them. You can move the app anywhere you like.

Memory card, settings and log are kept in `~/Library/Application Support/Das dritte Zeitalter/`.

| Key | In the game |
| --- | --- |
| F1 (Select on a controller) | Settings, key and controller mapping, memory card, console reset |
| F2 | Performance display |
| F3 | Full screen |

### Optional: game case and boot animation

The app can show the game case in the F1 menu and play a video before the game, like the console's boot animation. Both are
copyrighted, so the repository contains neither. Put your own files into the project folder and run `sh scripts/make_app.sh` again:

| File | Effect |
| --- | --- |
| `cover/front.png`, `cover/back.png` | Front and back of the game case, with zoom, in the F1 menu |
| `startup/<any name>.mp4` | Plays before the game; skip it with Enter, Esc or any game button; can be turned off in the F1 menu |

Without these files the game runs just the same.

## What it adds

- Internal resolution from 1x to 4x (up to 2560×1920)
- HD textures, upscaled on your own Mac (more on that below)
- Save anywhere from the F1 menu, outside battles, cutscenes and dialogue
- Three slots to back up and restore the memory card
- Free mapping for keyboard and controller, with adjustable sticks
- Picture filters, among them a CRT tube
- Three TV cabinets around the picture, with or without the CRT filter
- Brightness control and a switch to skip the intro

The menus of the port are in German, like the game itself.

| Settings | Controller mapping |
| --- | --- |
| <img src="docs/images/settings.jpg" width="400" alt="Screenshot of the settings page for picture, sound and start, with entries for resolution, HD textures, brightness and filters"> | <img src="docs/images/controller.jpg" width="400" alt="Screenshot of the controller page: a list of buttons next to a drawing of a purple GameCube controller"> |

### CRT filter and TV cabinets

| Wood (1970s) | Silver (around 2000) | Elven |
| --- | --- | --- |
| <img src="docs/images/tv-wood.jpg" width="270" alt="The game on a curved tube in a wooden TV cabinet with knobs"> | <img src="docs/images/tv-silver.jpg" width="270" alt="The game in a silver TV with speakers at the sides and yellow, white and red AV plugs"> | <img src="docs/images/tv-elven.jpg" width="270" alt="The game in a cabinet with leaf ornaments and glowing blue gems"> |

## Higher resolution and HD textures

The GameCube drew the game at 640×480. The port can draw it at up to four times that, and it can upscale the game's textures 4x
with [HDcube](https://github.com/Venomalia/HDcube), an AI model by Venomalia trained on GameCube and Wii textures.

| Original 640×480 | 3x resolution, 4x HD textures |
| --- | --- |
| <img src="docs/images/forest-original.jpg" width="400" alt="Berethor in the forest in the original resolution, with coarse foliage"> | <img src="docs/images/forest-hd.jpg" width="400" alt="The same scene in high resolution, with clean edges and finer foliage"> |
| <img src="docs/images/fighters-original.jpg" width="400" alt="Close-up of Berethor in the original: armor and shield look blurred"> | <img src="docs/images/fighters-hd.jpg" width="400" alt="The same close-up in high resolution: rivets, armor plates and wood grain are clear"> |

<details>
<summary>Two more comparisons: ground and foliage</summary>

| Original 640×480 | 3x resolution, 4x HD textures |
| --- | --- |
| <img src="docs/images/ground-original.jpg" width="400" alt="Blurred forest floor in the original"> | <img src="docs/images/ground-hd.jpg" width="400" alt="The same forest floor with visible roots and leaves"> |
| <img src="docs/images/foliage-original.jpg" width="400" alt="Coarse grass and ferns in the original"> | <img src="docs/images/foliage-hd.jpg" width="400" alt="The same plants with fine blades and leaves"> |

</details>

The upscaling runs on your Mac's Neural Engine while you play. A new area first shows the original textures, which then turn sharp
one after another; about 90 textures took 15 seconds on an M4. Results are stored in `HD-Texturen/` next to the memory card, so
they are only made once. You can quit at any time and delete the folder at any time.

HD textures need one extra step before `make_app.sh`, with [uv](https://docs.astral.sh/uv/) (`brew install uv`):

```sh
uv venv --python 3.12 hdmodel/venv
uv pip install --python hdmodel/venv/bin/python torch==2.7.0 torchvision==0.22.0 'numpy<2.4' spandrel coremltools
hdmodel/venv/bin/python -I scripts/hd_model.py
sh scripts/make_app.sh
```

Then switch them on under F1 > „Bild, Ton und Start“ > „HD-Texturen“. HDcube's license only allows passing on the unmodified
file, so an app containing the converted model is for your own use. Text and movies stay original, chain mail can turn a little
stripy, and the CRT filter hides much of the added detail.

## Status

The game starts, loads and saves, and plays with battles, movies and sound at 60 frames per second on an M4. Testing so far has
concentrated on the first area, Eregion. Later areas and the change to disc 2 have hardly been tested, and nobody has reported
finishing the game yet. Please report problems as an [issue](../../issues), with the place in the game and the file `gc.log`
from the folder with the memory card.

## How it works

[gcrecomp](https://github.com/sp00nznet/gcrecomp) translates the game's PowerPC code into about 14,400 C++ functions, which are
compiled natively. Everything the console did around that code is rebuilt here:

| Folder | Contents |
| --- | --- |
| `launcher/` | C++: operating system, disc drive, memory card, sound processor, controllers |
| `gcsched/` | Rust: graphics (wgpu/Metal), audio, window, menu, HD textures |
| `patches/` | Changes to gcrecomp |
| `conform/` | Checks the translated instructions against an emulated processor (needs `capstone` and `unicorn`) |
| `scripts/` | Building, packaging and tools |

The reusable parts for other GameCube games are in
[gamecube-static-recompile](https://github.com/MorastBlitz/gamecube-static-recompile). Code comments are in German.

## Credits

- "The Lord of the Rings: The Third Age" was published by Electronic Arts in 2004.
- [gcrecomp](https://github.com/sp00nznet/gcrecomp) by sp00nznet (MIT) translates the code; `patches/` modifies it.
- [HDcube](https://github.com/Venomalia/HDcube) by Venomalia is the model behind the HD textures.
- [bioforge-reforged](https://github.com/kcin1107/bioforge-reforged) by Nick Ringelmann (MIT) gave the idea for the HD textures and the way the model is converted.

## License and legal

The code in this repository is under the [MIT License](LICENSE). The license does not cover the game: its code, graphics, audio,
names and trademarks belong to their respective owners. This includes the generated `recompiled/` folder and the finished app,
because both contain the translated game code. Do not redistribute them. The game art in the screenshots also belongs to its
rights holders and is not under the MIT License.
