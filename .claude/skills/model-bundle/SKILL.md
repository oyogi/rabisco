---
name: model-bundle
description: Rebuild, verify and publish Rabisco's SigLIP 2 model bundle. Use when changing the encoder, its quantisation, preprocessing, tokenizer tables or the modality means.
---

# Model bundle

1. Export: `uv --directory ml run python -m rabisco_ml.export ~/.local/share/rabisco/models/siglip2-b32-256-w8`
   (needs the Quick, Draw! slice in `~/.cache/rabisco-dev/datasets/quickdraw`).
2. Copy `reference.json` and `reference-doodle.png` from the bundle to
   `crates/rabisco-model/tests/data/`, then run the parity tests:
   `RABISCO_MODEL_DIR=… cargo test -p rabisco-model --test parity -- --ignored`.
   Image cosine ≥ 0.995, text ≥ 0.99, tokens identical.
3. Accuracy: run the `benchmark` skill; the bundle must not regress test numbers.
4. If the content changed, give the bundle a new id, publish a `model-<id>`
   release with `model.json image.onnx text.onnx tokens.bin tokenizer.bin NOTICE`,
   and update `id` and `spec_sha256` in `build-aux/fetch-model.sh`,
   `DEFAULT_MODEL` in `rabisco-library` and `model_id` in `build-aux/rabisco.spec`.

Activation quantisation breaks SigLIP (outliers); keep 8-bit *weights* only.
