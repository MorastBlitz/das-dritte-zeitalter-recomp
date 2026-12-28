#!/bin/sh
# Startet das Spiel wie die App. Mit ISO=<Disc1.iso> gelten Speicherkarte und Einstellungen im Projektordner statt der eigenen (für Tests).
cd "$(dirname "$0")/.."
exec launcher/build/das_dritte_zeitalter ${ISO:+"$ISO" --run}
