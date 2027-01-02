"""Bundle only this revision's views, guide and parts. Never include machine tool paths."""

import json
from hashlib import sha256
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

out = Path("dist")
items = json.loads((out / "parts.json").read_text())
files = [
    out / name for name in ("J1.html", "J1-achats.html", "J1.glb", "J1-pieces.csv", "J1-budget.csv")
]
files += [Path("GUIDE.md"), out / "TEST-fit.stl"]
files += [out / p["file"] for p in items if p.get("file")]
manifest = "".join(f"{sha256(f.read_bytes()).hexdigest()}  {f.name}\n" for f in files)
bundle = out / "J1.zip"
with ZipFile(bundle, "w", compression=ZIP_DEFLATED) as z:
    for f in files:
        z.write(f, f.name)
    z.writestr("SHA256SUMS", manifest)
with ZipFile(bundle) as z:
    assert z.testzip() is None
    assert all(f.read_bytes() == z.read(f.name) for f in files)
print("Bundle verified", bundle, sha256(bundle.read_bytes()).hexdigest())
