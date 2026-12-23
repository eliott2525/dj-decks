"""Makes the test set of real sound again from the public addresses:

    python3 -I make.py WORK              all sets
    python3 -I make.py WORK groove rwc   only these
    python3 -I make.py WORK --sums       writes sources.tsv from the notes of all sets

WORK is a folder outside git. It gets raw/ (what was downloaded), SET-tuning/, SET-held/ and notes/ (what was
measured, and what was thrown out)."""

import sys
from pathlib import Path

sys.dont_write_bytecode = True  # A cache would hold the paths of this computer.
# `-I` keeps Python from loading code out of the folder with the downloads. So we name our own folder here.
sys.path.insert(0, str(Path(__file__).resolve().parent))

import loops  # noqa: E402
import sets  # noqa: E402
from fetch import HERE, SOURCES, Store  # noqa: E402
from output import Output  # noqa: E402

MAKE = {
    "groove": sets.groove,
    "slakh": sets.slakh,
    "mshoxx": sets.mshoxx,
    "rwc": sets.rwc,
    "candombe": sets.candombe,
    "giantsteps": loops.giantsteps,
    "machines": loops.machines,
    "loops": loops.freesound,
}


def main():
    if sys.argv[2:] == ["--sums"]:
        notes = Path(sys.argv[1]).expanduser() / "notes"
        lines = "".join((notes / f"{name}.sources.tsv").read_text() for name in MAKE)
        # The set of first_beats.py has no notes, so its two lines stay.
        lines += "".join(line for line in SOURCES.read_text().splitlines(True) if line.startswith("gtzan\t"))
        SOURCES.write_text("set\tfile\tsha256\tfrom\tcredit\n" + lines)
        return
    if len(sys.argv) < 2 or any(name not in MAKE for name in sys.argv[2:]):
        raise SystemExit(__doc__ + "\nSets: " + ", ".join(MAKE))
    work = Path(sys.argv[1]).expanduser().resolve()
    if HERE.parents[2] in [work, *work.parents]:
        raise SystemExit("The sound must stay outside git. Choose another folder.")
    for name in sys.argv[2:] or MAKE:
        store, out = Store(work, name), Output(work, name)
        MAKE[name](store, out)
        out.finish(store)
    if not SOURCES.exists():
        print("There is no sources.tsv yet, so nothing was compared with a known sum.")


main()
