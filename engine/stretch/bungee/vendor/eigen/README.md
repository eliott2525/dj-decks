# Eigen (Core subset)

- Upstream: https://gitlab.com/libeigen/eigen (via Bungee `v2.4.43` submodule `https://github.com/eigenteam/eigen-git-mirror`)
- Version: `3.4.90` (commit `c29c800126982c561e8d0b9255dc65474cd98de3`)
- Files kept: `Eigen/Core`, `Eigen/src/Core` (with architectures `Default`, `SSE`, `AVX`, `AVX512`, `NEON`, and `SVE`), `Eigen/src/plugins`, and `COPYING.*`, all unchanged. Bungee only includes `<Eigen/Core>`.
- Licences: primarily Mozilla Public License 2.0 (`COPYING.MPL2`). A few headers in this subset include Apache-2.0 (`Eigen/src/Core/arch/Default/BFloat16.h`, `COPYING.APACHE`) or BSD (`COPYING.BSD`) notices. No GPL or LGPL files are included.

## What the licences ask of us

- MPL-2.0: keep `COPYING.MPL2` and file headers intact, keep the files unchanged (or share any edits under MPL-2.0), and make the source available (it lives in this folder). Combining into our MIT project is allowed (section 3.3).
- Apache-2.0: keep `COPYING.APACHE` and copyright notices intact; mark any changes (none are made here).
- BSD: keep `COPYING.BSD` and copyright notices in source and binary distributions.
