"""Estimate filament for printability review. Discard machine-specific tool paths."""

import json
import re
import subprocess
import tempfile
from hashlib import sha256
from pathlib import Path

total = 0
results = {}
with tempfile.TemporaryDirectory() as temp:
    files = [p["file"] for p in json.loads(Path("dist/parts.json").read_text()) if "file" in p]
    for name in files + ["TEST-fit.stl"]:
        stl = Path("dist") / name
        path = Path(temp) / "test.gcode"
        subprocess.run(
            [
                "prusa-slicer",
                "--export-gcode",
                "--output",
                str(path),
                "--bed-shape",
                "0x0,210x0,210x210,0x210",
                "--center",
                "105,105",
                "--nozzle-diameter",
                "0.4",
                "--layer-height",
                "0.2",
                "--first-layer-height",
                "0.2",
                "--filament-diameter",
                "1.75",
                "--filament-density",
                "1.27",
                "--top-solid-layers",
                "5",
                "--bottom-solid-layers",
                "5",
                "--fill-density",
                "30%",
                "--perimeters",
                "4",
                "--skirts",
                "0",
                str(stl),
            ],
            check=True,
        )
        text = path.read_text()
        mass = float(re.search(r"; filament used \[g\] = ([0-9.]+)", text)[1])
        layers = text.count(";LAYER_CHANGE")
        assert layers and mass > 0, stl
        results[stl.name] = {
            "layers": layers,
            "grams": mass,
            "sha256": sha256(stl.read_bytes()).hexdigest(),
        }
        print(stl.name, layers, "layers,", mass, "g")
        if stl.name.startswith("J1-"):
            total += mass
        path.unlink()
print("Total excluding coupon:", round(total, 2), "g")
Path("dist/slice.json").write_text(json.dumps(results))
