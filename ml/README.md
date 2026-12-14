# ml

Offline tooling: builds the model bundle and compares encoders. Not needed to
build or run Rabisco.

```sh
uv sync
uv run python -m rabisco_ml.sweep          # encoder comparison (docs/benchmarks.md)
uv run python -m rabisco_ml.export OUT     # model bundle (see .claude/skills/model-bundle)
```

Datasets are read from `~/.cache/rabisco-dev/datasets` (`SKETCHY_ROOT` overrides).
