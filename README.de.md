# Das dritte Zeitalter

[![MIT-Lizenz](https://img.shields.io/badge/Lizenz-MIT-blue)](LICENSE)

[English](README.md) · Deutsch

Eine native Mac-Fassung des GameCube-Spiels „Der Herr der Ringe: Das dritte Zeitalter“ von 2004, entstanden durch statisches
Recompiling: Der Code des Spiels wird vorab übersetzt und läuft direkt auf Apple Silicon, ohne Emulator. Die beiden Discs bringst du selbst mit.

<img src="docs/images/battle-hd.jpg" width="100%" alt="Bildschirmfoto eines Kampfes im Wald von Eregion: Berethor mit Schwert und Schild und Idrial im roten Gewand stehen einem Ork gegenüber, unten links das Kampfmenü">

<sub>Ein Kampf in Eregion mit 3-facher Auflösung und 4x-HD-Texturen. Die HD-Texturen sind ab Werk aus. Alle Bilder mit der Helligkeitseinstellung 140 %.</sub>

**Inoffizielles Fanprojekt**, ohne Verbindung zu Nintendo, Electronic Arts oder anderen Rechteinhabern. **Es sind keine Spieldaten enthalten.**

## Was du brauchst

| | |
| --- | --- |
| **Mac** | Apple Silicon (M1 oder neuer) mit macOS 14 oder neuer. Entwickelt und getestet nur auf einem M4. |
| **Das Spiel** | Deine eigene Kopie beider Discs der **deutschen** Fassung (G3AD69) als ISO-Dateien, je etwa 1,5 GB. Andere Sprachfassungen gehen nicht; die App prüft das und sagt es dir. RVZ-Dateien vorher umwandeln: in Dolphin Rechtsklick auf das Spiel, „Datei konvertieren“, Format ISO. |
| **Werkzeuge zum Bauen** | Xcode-Befehlszeilenwerkzeuge, CMake und Rust, alle kostenlos. Siehe unten. |
| **Speicherplatz** | Etwa 600 MB zum Bauen, dazu die ISOs. HD-Texturen brauchen beim Spielen zusätzlich Platz und beim Einrichten noch einmal etwa 600 MB. |
| **Steuerung** | Tastatur oder Controller; jede Taste lässt sich umbelegen. |

Eine **fertige App zum Herunterladen gibt es nicht**: Sie enthielte den übersetzten Spielcode, und der gehört den
Rechteinhabern. Jeder baut sie deshalb von der eigenen Disc. Das sind ein paar Befehle und auf einem M4 etwa eine Minute.

## Bauen und spielen

1. Werkzeuge installieren (am einfachsten mit [Homebrew](https://brew.sh/de/)):

   ```sh
   xcode-select --install
   brew install cmake rust
   ```

2. Quellcode und Übersetzer holen:

   ```sh
   git clone https://github.com/MorastBlitz/das-dritte-zeitalter-recomp && cd das-dritte-zeitalter-recomp
   git clone https://github.com/sp00nznet/gcrecomp tools/gcrecomp
   git -C tools/gcrecomp checkout -b third-age 67491ae
   git -C tools/gcrecomp apply ../../patches/gcrecomp-third-age.patch
   cmake -S tools/gcrecomp -B tools/gcrecomp/build -DCMAKE_BUILD_TYPE=Release
   cmake --build tools/gcrecomp/build --target gcrecomp_recompiler
   ```

3. Spiel übersetzen und App erzeugen. `disc1.iso` durch den Pfad zu deiner ersten Disc ersetzen, die Anführungszeichen bleiben:

   ```sh
   mkdir -p dol && python3 -I scripts/extract_dol.py "disc1.iso" dol/main.dol
   sh scripts/build.sh
   sh scripts/make_app.sh
   ```

4. `Das dritte Zeitalter.app` öffnen. Beim ersten Start fragt sie nach den beiden ISO-Dateien und merkt sie sich. Die App kann
   überall liegen.

Speicherkarte, Einstellungen und Protokoll liegen in `~/Library/Application Support/Das dritte Zeitalter/`.

| Taste | Im Spiel |
| --- | --- |
| F1 (am Controller Select) | Einstellungen, Tasten- und Controllerbelegung, Speicherkarte, Konsole zurücksetzen |
| F2 | Leistungsanzeige |
| F3 | Vollbild |

### Auf Wunsch: Spielhülle und Startanimation

Die App kann im F1-Menü die Spielhülle zeigen und vor dem Spiel ein Video abspielen, etwa die Startanimation der Konsole. Beides
ist urheberrechtlich geschützt und deshalb nicht im Repository. Eigene Dateien in den Projektordner legen und `sh scripts/make_app.sh` noch einmal ausführen:

| Datei | Wirkung |
| --- | --- |
| `cover/front.png`, `cover/back.png` | Vorder- und Rückseite der Spielhülle, mit Zoom, im F1-Menü |
| `startup/<beliebiger Name>.mp4` | Läuft vor dem Spiel; überspringen mit Enter, Esc oder jeder Spieltaste; abschaltbar im F1-Menü |

Ohne diese Dateien läuft das Spiel genauso.

## Was dazukommt

- Interne Auflösung von 1x bis 4x (bis 2560 × 1920)
- HD-Texturen, auf dem eigenen Mac hochgerechnet (mehr dazu unten)
- Speichern an jeder Stelle über das F1-Menü, außer in Kämpfen, Zwischensequenzen und Gesprächen
- Drei Plätze zum Sichern und Wiederherstellen der Speicherkarte
- Freie Belegung für Tastatur und Controller, einstellbare Sticks
- Bildfilter, darunter eine Bildröhre
- Drei Fernsehgehäuse um das Bild, mit oder ohne Röhrenfilter
- Helligkeitsregler und ein Schalter zum Überspringen des Intros

| Einstellungen | Controllerbelegung |
| --- | --- |
| <img src="docs/images/settings.jpg" width="400" alt="Einstellungsseite für Bild, Ton und Start mit Auflösung, HD-Texturen, Helligkeit und Filtern"> | <img src="docs/images/controller.jpg" width="400" alt="Controllerseite: Tastenliste neben einem gezeichneten violetten GameCube-Controller"> |

### Röhrenfilter und Fernsehgehäuse

| Holz (70er) | Silber (um 2000) | Elben |
| --- | --- | --- |
| <img src="docs/images/tv-wood.jpg" width="270" alt="Das Spiel auf einer gewölbten Röhre im Holzgehäuse mit Drehknöpfen"> | <img src="docs/images/tv-silver.jpg" width="270" alt="Das Spiel in einem silbernen Fernseher mit seitlichen Lautsprechern und gelb-weiß-roten AV-Steckern"> | <img src="docs/images/tv-elven.jpg" width="270" alt="Das Spiel in einem Gehäuse mit Blattornamenten und leuchtenden blauen Steinen"> |

## Höhere Auflösung und HD-Texturen

Der GameCube zeichnete das Spiel mit 640 × 480 Punkten. Hier geht bis zum Vierfachen, und die Texturen lassen sich 4-fach hochrechnen,
mit [HDcube](https://github.com/Venomalia/HDcube) von Venomalia, einem KI-Modell, das mit GameCube- und Wii-Texturen trainiert wurde.

| Original 640 × 480 | 3-fache Auflösung, 4x-HD-Texturen |
| --- | --- |
| <img src="docs/images/forest-original.jpg" width="400" alt="Berethor im Wald in Originalauflösung mit grobem Laub"> | <img src="docs/images/forest-hd.jpg" width="400" alt="Dieselbe Szene hochaufgelöst mit sauberen Kanten und feinerem Laub"> |
| <img src="docs/images/fighters-original.jpg" width="400" alt="Berethor aus der Nähe im Original: Rüstung und Schild wirken verwaschen"> | <img src="docs/images/fighters-hd.jpg" width="400" alt="Derselbe Ausschnitt hochaufgelöst: Nieten, Panzerplatten und Holzmaserung sind klar"> |

<details>
<summary>Zwei weitere Vergleiche: Boden und Laub</summary>

| Original 640 × 480 | 3-fache Auflösung, 4x-HD-Texturen |
| --- | --- |
| <img src="docs/images/ground-original.jpg" width="400" alt="Verwaschener Waldboden im Original"> | <img src="docs/images/ground-hd.jpg" width="400" alt="Derselbe Waldboden mit erkennbaren Wurzeln und Blättern"> |
| <img src="docs/images/foliage-original.jpg" width="400" alt="Grobes Gras und Farne im Original"> | <img src="docs/images/foliage-hd.jpg" width="400" alt="Dieselben Pflanzen mit feinen Halmen und Blättern"> |

</details>

Das Hochrechnen läuft beim Spielen auf der Neural Engine des Macs. Ein neues Gebiet zeigt zuerst die Originaltexturen, die dann
nach und nach scharf werden; rund 90 Texturen dauerten auf einem M4 15 Sekunden. Die Ergebnisse liegen in `HD-Texturen/` neben
der Speicherkarte und entstehen nur einmal. Beenden geht jederzeit, den Ordner löschen auch.

HD-Texturen brauchen vor `make_app.sh` einen zusätzlichen Schritt, mit [uv](https://docs.astral.sh/uv/) (`brew install uv`):

```sh
uv venv --python 3.12 hdmodel/venv
uv pip install --python hdmodel/venv/bin/python torch==2.7.0 torchvision==0.22.0 'numpy<2.4' spandrel coremltools
hdmodel/venv/bin/python -I scripts/hd_model.py
sh scripts/make_app.sh
```

Einschalten unter F1 > „Bild, Ton und Start“ > „HD-Texturen“. Die Lizenz von HDcube erlaubt nur die Weitergabe der unveränderten
Datei: Eine App mit dem umgewandelten Modell ist für den eigenen Gebrauch. Texte und Filme bleiben im Original, Kettenhemden
können etwas streifig werden, und der Röhrenfilter verdeckt viele der neuen Details.

## Stand

Das Spiel startet, lädt und speichert und läuft mit Kämpfen, Filmen und Ton auf einem M4 mit 60 Bildern pro Sekunde. Getestet
wurde bisher vor allem das erste Gebiet, Eregion. Spätere Gebiete und der Wechsel auf Disc 2 sind kaum getestet, und bisher hat
niemand gemeldet, das Spiel beendet zu haben. Probleme bitte als [Issue](../../issues) melden, mit der Stelle im Spiel und der
Datei `gc.log` aus dem Ordner mit der Speicherkarte.

## Wie es funktioniert

[gcrecomp](https://github.com/sp00nznet/gcrecomp) übersetzt den PowerPC-Code des Spiels in rund 14.400 C++-Funktionen, die nativ
gebaut werden. Alles, was die Konsole drumherum leistete, ist hier nachgebildet:

| Ordner | Inhalt |
| --- | --- |
| `launcher/` | C++: Betriebssystem, Laufwerk, Speicherkarte, Tonprozessor, Controller |
| `gcsched/` | Rust: Grafik (wgpu/Metal), Ton, Fenster, Menü, HD-Texturen |
| `patches/` | Änderungen an gcrecomp |
| `conform/` | Prüft die übersetzten Befehle gegen einen emulierten Prozessor (braucht `capstone` und `unicorn`) |
| `scripts/` | Bauen, Verpacken und Werkzeuge |

Die wiederverwendbaren Teile für andere GameCube-Spiele liegen in
[gamecube-static-recompile](https://github.com/MorastBlitz/gamecube-static-recompile).

## Dank

- „Der Herr der Ringe: Das dritte Zeitalter“ erschien 2004 bei Electronic Arts.
- [gcrecomp](https://github.com/sp00nznet/gcrecomp) von sp00nznet (MIT) übersetzt den Code; `patches/` ändert es.
- [HDcube](https://github.com/Venomalia/HDcube) von Venomalia ist das Modell hinter den HD-Texturen.
- [bioforge-reforged](https://github.com/kcin1107/bioforge-reforged) von Nick Ringelmann (MIT) lieferte die Idee für die HD-Texturen und den Weg der Modellumwandlung.

## Lizenz und Rechtliches

Der Code in diesem Repository steht unter der [MIT-Lizenz](LICENSE). Sie gilt nicht für das Spiel: Programmcode, Grafik, Ton,
Namen und Marken gehören ihren Rechteinhabern. Das betrifft auch den erzeugten Ordner `recompiled/` und die fertige App, denn
beide enthalten den übersetzten Spielcode. Sie dürfen nicht weitergegeben werden. Auch die Spielgrafik in den Bildschirmfotos
gehört ihren Rechteinhabern und steht nicht unter der MIT-Lizenz.
