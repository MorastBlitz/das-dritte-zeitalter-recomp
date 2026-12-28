**Deutsch:** `gcrecomp-third-age.patch` enthält die Änderungen an https://github.com/sp00nznet/gcrecomp (Basis: 67491ae, MIT-Lizenz, © 2026 sp00nznet).
Lokal liegen sie in `tools/gcrecomp` auf dem Branch `third-age`. Nach Änderungen dort neu erzeugen:

**English:** `gcrecomp-third-age.patch` contains the changes to https://github.com/sp00nznet/gcrecomp (base: 67491ae, MIT License, © 2026 sp00nznet).
Locally they live in `tools/gcrecomp` on the branch `third-age`. Regenerate after changing anything there:

    git -C tools/gcrecomp diff main third-age > patches/gcrecomp-third-age.patch
