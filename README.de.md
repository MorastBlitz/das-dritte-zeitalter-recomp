# Das dritte Zeitalter

[English](README.md) · Deutsch

Statischer Recompile des GameCube-Spiels „Der Herr der Ringe: Das dritte Zeitalter“ (G3AD69) für Apple Silicon.
Der PowerPC-Code des Spiels wird mit [gcrecomp](https://github.com/sp00nznet/gcrecomp) nach C++ übersetzt und nativ gebaut;
Betriebssystem, Laufwerk, Speicherkarte, Ton und Grafik bilden `launcher/` (C++) und `gcsched/` (Rust, wgpu/Metal) nach.

**Inoffizielles Fanprojekt**, ohne Verbindung zu Nintendo, Electronic Arts oder anderen Rechteinhabern.

**Es sind keine Spieldaten enthalten.** Nötig sind eigene Abbilder beider Discs als ISO (RVZ wandelt `scripts/rvz2iso.py` um).

## Bauen

Benötigt: Xcode-Werkzeuge, CMake, Rust, Python 3 (für `scripts/dolimg.py` und `conform/` dazu `capstone` und `unicorn` in `venv/`).

    git clone https://github.com/MorastBlitz/das-dritte-zeitalter-recomp && cd das-dritte-zeitalter-recomp
    git clone https://github.com/sp00nznet/gcrecomp tools/gcrecomp
    git -C tools/gcrecomp checkout -b third-age 67491ae
    git -C tools/gcrecomp apply ../../patches/gcrecomp-third-age.patch
    cmake -S tools/gcrecomp -B tools/gcrecomp/build -DCMAKE_BUILD_TYPE=Release && cmake --build tools/gcrecomp/build --target gcrecomp_recompiler
    mkdir -p dol && python3 -I scripts/extract_dol.py <Disc1.iso> dol/main.dol
    sh scripts/build.sh          # DOL übersetzen und alles bauen
    sh scripts/make_app.sh       # „Das dritte Zeitalter.app“ erzeugen

`dol/main.dol` wird nur zum Bauen gebraucht. Die fertige App kann überall liegen, liest das Spiel direkt aus den ISOs und fragt beim
ersten Start nach ihnen. Speicherkarte, Einstellungen und Protokoll liegen in `~/Library/Application Support/Das dritte Zeitalter/`.

F1 (am Controller Select) öffnet im Spiel die Einstellungen (dort auch „Konsole zurücksetzen“), F2 die Leistungsanzeige, F3 schaltet das Vollbild um.

Liegt beim Bauen der App ein Video in `startup/` (`*.mp4`), läuft es als Startanimation vor dem Spiel. Jede Spieltaste überspringt es, abschalten
lässt es sich unter „Bild, Ton und Start“. Das Repository enthält kein solches Video.

Die wiederverwendbaren Teile für andere GameCube-Spiele liegen in [gamecube-static-recompile](https://github.com/MorastBlitz/gamecube-static-recompile).

## Lizenz

Der Code in diesem Repository steht unter der [MIT-Lizenz](LICENSE). `patches/` ändert gcrecomp (MIT, © 2026 sp00nznet).
Die Lizenz gilt nicht für das Spiel: Programmcode, Grafik, Ton, Namen und Marken gehören ihren Rechteinhabern. Das betrifft auch
den erzeugten Ordner `recompiled/` und das fertige Programm, denn beide enthalten den übersetzten Spielcode. Sie dürfen nicht
weitergegeben werden.
