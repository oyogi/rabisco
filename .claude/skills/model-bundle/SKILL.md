---
name: model-bundle
description: Rebuild, verify and publish Rabisco's SigLIP 2 model bundle. Use when changing the encoder, its quantisation, preprocessing, tokenizer tables or the modality means.
---

# Model bundle

1. Export: `uv --directory ml run python -m rabisco_ml.export ~/.local/share/rabisco/models/siglip2-b32-256-w8-t6`
   (needs the Quick, Draw! slice in `~/.cache/rabisco-dev/datasets/quickdraw`).
2. Copy `reference.json` and `reference-doodle.png` from the bundle to
   `crates/rabisco-model/tests/data/`, then run the parity tests:
   `RABISCO_MODEL_DIR=… cargo test -p rabisco-model -- --ignored`.
   Image cosine ≥ 0.995, text ≥ 0.99, tokens identical.
3. Accuracy: run the `benchmark` skill. The bundle must not regress test numbers.
4. If the content changed, give the bundle a new `ID` in `export.py`, and a new
   `INDEX` only if the image tower changed (old indexes then rebuild). Publish a
   `model-<id>` release with `model.json image.onnx text.onnx tokens.bin tokenizer.bin NOTICE`,
   then update `id` and `spec_sha256` in `build-aux/fetch-model.sh`,
   `DEFAULT_MODEL` in `rabisco-library`, and the model sources, `license-files`
   and `-Dmodel` in the Flatpak manifest.

The export loads the float model and the Quick, Draw! slice. Run it alone, capped
with `systemd-run --user --scope -p MemoryMax=6G`.

Activation quantisation breaks SigLIP (outliers), so quantise *weights* only.
4-bit weights cost too much of either tower ([Table 5](../../../docs/benchmarks.md#making-the-model-smaller)).
