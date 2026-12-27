#!/bin/sh
# Komplett-Build: Recompile -> HLE-Patch -> native Binary (arm64)
set -e
cd "$(dirname "$0")/.."
R=./tools/gcrecomp/build/gcrecomp_recompiler
rm -rf recompiled
$R dol/main.dol --output recompiled --project ThirdAge --namespace ta >/dev/null
if [ -f extra_funcs.txt ]; then
  rm -rf recompiled
  $R dol/main.dol --output recompiled --project ThirdAge --namespace ta --extra-funcs extra_funcs.txt | grep -E "Done|Phase 2"
fi
python3 -I scripts/hle_patch.py symbols.csv recompiled
[ -n "$TRACE_RANGE" ] && python3 -I scripts/trace_patch.py $TRACE_RANGE

cmake -S launcher -B launcher/build -DCMAKE_BUILD_TYPE=Release >/dev/null
cmake --build launcher/build -j10 2>&1 | grep -E "error|Linking CXX executable" || true
