# ml

Offline tooling: builds the model bundle and compares encoders. Not needed to
build or run Rabisco.

```sh
uv sync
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

The embedding cache tracks file order, size and modification time. Run
`uv run python -m unittest discover -s tests` from `ml/` for cache tests
with a stand-in encoder. They do not download model weights.
