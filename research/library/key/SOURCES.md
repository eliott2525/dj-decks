# Where the numbers in the key finder come from

The code in this folder is under the MIT licence of this repo.

The tables in [`src/profiles.rs`](src/profiles.rs) and the three numbers in [`src/sure.rs`](src/sure.rs) were calculated by [`profiles.py`](profiles.py). They come from:

- **The keys:** *Beatport EDM Key Dataset*, by Ángel Faraldo, with annotations by Eduard Mas Marín, 2017. <https://doi.org/10.5281/zenodo.1101082>. Licence: [Creative Commons Attribution-ShareAlike 4.0 International](https://creativecommons.org/licenses/by-sa/4.0/).
- **What we changed:** we used 1,155 of its 1,486 tracks, only the major or minor key, and the first one when a track has several. Together with how much of each note our own code counted in these tracks, they became 173 numbers. No music, no title and no key of a single track is in them.

If these 173 numbers count as an adapted version of that data set, they are under CC BY-SA 4.0 too. Whoever passes them on must then name the source and keep that licence for them. It doesn't change the licence of the rest.
