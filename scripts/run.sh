#!/bin/sh
# Startet das Spiel mit der deutschen Disc 1 (Standard). Weitere Argumente werden durchgereicht.
cd "$(dirname "$0")/.."
exec launcher/build/third_age dol/main.dol "${ISO:-Das dritte Zeitalter (Germany) (Disc 1).iso}" --run
