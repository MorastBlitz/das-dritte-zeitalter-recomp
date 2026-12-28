#!/usr/bin/env python3
"""Lädt das Modell HDcube (4xHDcubeDigital-A von Venomalia) und wandelt es für Core ML um: Ergebnis hdmodel/HDCube.mlmodelc für make_app.sh.

    uv venv --python 3.12 hdmodel/venv && uv pip install --python hdmodel/venv/bin/python torch==2.7.0 torchvision==0.22.0 'numpy<2.4' spandrel coremltools
    hdmodel/venv/bin/python -I scripts/hd_model.py

Das Modell darf laut Lizenz nur unverändert weitergegeben werden. hdmodel/ steht deshalb in .gitignore, und eine App mit dem umgewandelten Modell
ist nur für den eigenen Gebrauch. Die Umwandlung mit festen Eingabegrößen (nur so rechnet die Neural Engine) stammt aus bioforge-reforged
(MIT, © 2026 Nick Ringelmann, https://github.com/kcin1107/bioforge-reforged).
"""
import hashlib, os, shutil, tempfile, urllib.request

BASE = 'https://raw.githubusercontent.com/Venomalia/HDcube/3c54c279db572a22c80f341aeedf6639c39ad238/'
SHA = 'f3a0279812ffca9995bbce77a994231dc0144963e59b1e324b84f569e246142e'
SIZES = (96, 160, 288)          # wie SIZES in gcsched/src/hd.rs


def main():
    out = os.path.join(os.path.dirname(os.path.abspath(__file__)), '..', 'hdmodel'); os.makedirs(out, exist_ok=True)
    pth = os.path.join(out, '4xHDcubeDigital-A.pth')
    ok = lambda: os.path.exists(pth) and hashlib.sha256(open(pth, 'rb').read()).hexdigest() == SHA
    if not ok():
        print('Lade HDcube (67 MB) …'); urllib.request.urlretrieve(BASE + 'v4Digital/4xHDcubeDigital-A.pth', pth)
        if not ok(): os.remove(pth); raise SystemExit('Prüfsumme falsch, Datei gelöscht')
    urllib.request.urlretrieve(BASE + 'LICENSE', os.path.join(out, 'HDcube-LICENSE.txt'))

    import coremltools as ct, torch
    from spandrel import ModelLoader                     # liest .pth, ohne darin enthaltenen Code auszuführen
    net = ModelLoader().load_from_file(pth).model.eval().float()
    traced = torch.jit.trace(net, torch.rand(1, 3, 64, 64))
    shape = ct.EnumeratedShapes(shapes=[(1, 3, h, w) for h in SIZES for w in SIZES], default=(1, 3, SIZES[0], SIZES[0]))
    ml = ct.convert(traced, inputs=[ct.TensorType(name='image', shape=shape)], outputs=[ct.TensorType(name='upscaled')], convert_to='mlprogram',
                    compute_precision=ct.precision.FLOAT16, minimum_deployment_target=ct.target.macOS14, skip_model_load=True)
    dest = os.path.join(out, 'HDCube.mlmodelc')
    with tempfile.TemporaryDirectory() as tmp:
        pkg = os.path.join(tmp, 'HDCube.mlpackage'); ml.save(pkg)
        shutil.rmtree(dest, ignore_errors=True); ct.models.utils.compile_model(pkg, dest)     # braucht kein Xcode
    print('Fertig:', os.path.normpath(dest))


if __name__ == '__main__':
    main()
