#!/bin/sh
# Erzeugt "Das dritte Zeitalter.app" (Spielekategorie + Game-Mode-Flag, damit macOS den Spielmodus anbieten kann).
# Der Spielmodus wird von macOS nur im Vollbild aktiv: grünen Fensterknopf drücken (oder Ctrl+Cmd+F).
set -e
cd "$(dirname "$0")/.."
ROOT="$(pwd)"
DEST="$ROOT/Das dritte Zeitalter.app"
TMP="$(mktemp -d)"; trap 'rm -rf "$TMP"' EXIT
APP="$TMP/Das dritte Zeitalter.app"   # lokal bauen und signieren: auf Netzlaufwerken scheitert codesign gelegentlich
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp launcher/build/das_dritte_zeitalter "$APP/Contents/MacOS/das_dritte_zeitalter"
cp icon/AppIcon.icns "$APP/Contents/Resources/"   # gezeichnet von icon/make_icon.py
[ -d cover ] && cp cover/*.png "$APP/Contents/Resources/"   # Spielhülle für das F1-Menü, liegt nicht im Repo
for f in startup/*.mp4; do [ -f "$f" ] && cp "$f" "$APP/Contents/Resources/startup.mp4" && break; done   # Startanimation, liegt nicht im Repo
if [ -d hdmodel/HDCube.mlmodelc ]; then cp -R hdmodel/HDCube.mlmodelc hdmodel/HDcube-LICENSE.txt "$APP/Contents/Resources/"; fi   # HD-Texturen (scripts/hd_model.py), liegt nicht im Repo
cat > "$APP/Contents/Info.plist" <<PL
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleName</key><string>Das dritte Zeitalter</string>
  <key>CFBundleDisplayName</key><string>Das dritte Zeitalter</string>
  <key>CFBundleIdentifier</key><string>local.dasdrittezeitalter.recomp</string>
  <key>CFBundleExecutable</key><string>das_dritte_zeitalter</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleVersion</key><string>1</string>
  <key>CFBundleShortVersionString</key><string>0.1</string>
  <key>LSMinimumSystemVersion</key><string>14.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.games</string>
  <key>LSSupportsGameMode</key><true/>
  <key>GCSupportsGameMode</key><true/>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSPrincipalClass</key><string>NSApplication</string>
</dict></plist>
PL
codesign --force --sign - "$APP"
rm -rf "$DEST"
cp -R "$APP" "$DEST"
codesign --verify "$DEST"
echo "Fertig: $DEST  (Start: open \"$DEST\")"
