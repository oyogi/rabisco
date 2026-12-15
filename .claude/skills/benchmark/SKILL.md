---
name: benchmark
description: Measure Rabisco's retrieval accuracy and cost on the Sketchy memory-recall benchmark. Use after changing descriptors, ranking, weights, preprocessing or the model, and before updating any accuracy number in the docs.
---

# Benchmark

1. Build: `cargo build --release -p rabisco-cli`.
2. Dataset: `SKETCHY_ROOT` must point at a folder with `photo/tx_000000000000`
   and `sketch/tx_000000000000` (default `~/.cache/rabisco-dev/datasets/sketchy/sketchy`).
3. Tune only on validation: `target/release/rabisco-cli bench --split val --sweep`
   (sketches) and `--queries paintings` (colour). Pick weights there.
4. Report once on test: `bench --split test`, plus `--queries paintings`.
5. Update the tables in `docs/benchmarks.md` and the measured values in
   `docs/requirements.md`, redraw the charts with `build-aux/charts.py`, update
   the README's sentence on the sketch benchmark and, if a default changed,
   `Weights::default()` in `rabisco-library`.

The first run indexes 2,501 photos (minutes), and later runs reuse
`~/.cache/rabisco-bench`. Never choose a weight by looking at test numbers.
