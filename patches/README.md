`gcrecomp-third-age.patch` enthält die Änderungen an https://github.com/sp00nznet/gcrecomp (Basis: 67491ae).
Lokal liegen sie in `tools/gcrecomp` auf dem Branch `third-age`. Nach Änderungen dort neu erzeugen:

    git -C tools/gcrecomp diff main third-age > patches/gcrecomp-third-age.patch
