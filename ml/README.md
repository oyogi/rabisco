# ml

Offline tooling: builds the model bundle and compares encoders. Not needed to
build or run Rabisco.

The ML tools and `build-aux/screenshot-frame.py` use the same verified
[Pillow fix](https://github.com/python-pillow/Pillow/pull/10641) for
[GHSA-rr9w-vmjp-9cg9](https://github.com/advisories/GHSA-rr9w-vmjp-9cg9).
Building it requires a C and C++ toolchain, Python headers, libjpeg and zlib
development files. On Debian, install `build-essential python3-dev libjpeg-dev zlib1g-dev`.
Switch both pins back to PyPI and refresh `uv.lock` when a stable release
includes the fix.

```sh
uv sync --locked
uv run python -m rabisco_ml.sweep          # compare encoders on validation sketches
uv run python -m rabisco_ml.export OUT     # model bundle (see .claude/skills/model-bundle)
```

Datasets are read from `~/.cache/rabisco-dev/datasets` (`SKETCHY_ROOT` overrides).

The sweep estimates the query mean on a separate calibration split. Use
the [Rust benchmark](../docs/benchmarks.md#reproduce) for final test results.
To compare the Rust and Python splits on a small generated fixture, run
from the repository root. The comparison runs without a model.

```sh
cargo build -p rabisco-cli
PYTHONPATH=ml RABISCO_CLI=target/debug/rabisco-cli python3 -m unittest discover -s ml/tests
```

The embedding cache tracks file order, identity, size and timestamps.
If the pictures change during encoding, rerun the comparison. Run
`uv run python -m unittest discover -s tests` from `ml/` for cache tests
with a stand-in encoder. They do not download model weights.
