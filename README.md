# Das dritte Zeitalter

English · [Deutsch](README.de.md)

Static recompilation of the GameCube game "The Lord of the Rings: The Third Age" (German release, G3AD69) for Apple Silicon.
The game's PowerPC code is translated to C++ with [gcrecomp](https://github.com/sp00nznet/gcrecomp) and built natively;
`launcher/` (C++) and `gcsched/` (Rust, wgpu/Metal) stand in for the operating system, disc drive, memory card, audio and graphics.

**Unofficial fan project**, not affiliated with or endorsed by Nintendo, Electronic Arts or any other rights holder.

**No game data is included.** You need your own images of both discs as ISO files (`scripts/rvz2iso.py` converts RVZ).

## Building

Requirements: Xcode command line tools, CMake, Rust, Python 3 (`scripts/dolimg.py` and `conform/` also need `capstone` and
`unicorn` in `venv/`).

    git clone https://github.com/MorastBlitz/das-dritte-zeitalter-recomp && cd das-dritte-zeitalter-recomp
    git clone https://github.com/sp00nznet/gcrecomp tools/gcrecomp
    git -C tools/gcrecomp checkout -b third-age 67491ae
    git -C tools/gcrecomp apply ../../patches/gcrecomp-third-age.patch
    cmake -S tools/gcrecomp -B tools/gcrecomp/build -DCMAKE_BUILD_TYPE=Release && cmake --build tools/gcrecomp/build --target gcrecomp_recompiler
    mkdir -p dol && python3 -I scripts/extract_dol.py <disc1.iso> dol/main.dol
    sh scripts/build.sh          # translate the DOL and build everything
    sh scripts/make_app.sh       # create "Das dritte Zeitalter.app"

`dol/main.dol` is only needed for building. The finished app can be placed anywhere, reads the game directly from the ISOs and asks
for them on first launch. Memory card, settings and log are kept in `~/Library/Application Support/Das dritte Zeitalter/`.

In the game, F1 (Select on a controller) opens the settings (including a console reset), F2 the performance display, and F3 toggles full screen. Menus and code comments are in German.

If `startup/` holds a video (`*.mp4`) when the app is built, it plays as a boot animation before the game. Any game button skips it, and it can be
turned off in the settings. The repository does not include such a video.

The reusable parts for other GameCube games are in [gamecube-static-recompile](https://github.com/MorastBlitz/gamecube-static-recompile).

## License

The code in this repository is available under the [MIT License](LICENSE). `patches/` modifies gcrecomp (MIT, © 2026 sp00nznet).
The license does not cover the game: its code, graphics, audio, names and trademarks belong to their respective owners. This
includes the generated `recompiled/` folder and the finished program, because both contain the translated game code. Do not
redistribute them.
