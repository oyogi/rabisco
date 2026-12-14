# Testing

| Level | What it proves | Where | Runs |
|-------|----------------|-------|------|
| Unit | Descriptors, index format, ranking, tokenizer, decoding, XDG paths | `#[cfg(test)]` in every crate | every push |
| Property | SIMD kernels equal naive code; int8 cosine error < 0.02 | `proptest` in `kernels`, `semantic` | every push |
| Robustness | Truncated, foreign or future-version indexes are rejected | `index::tests` | every push |
| Integration | Real JPEG/PNG decoding, thumbnails, folder scans | `rabisco-library` tests (temp dirs) | every push |
| Parity | Rust encoders match PyTorch (cos ≥ 0.995 image, ≥ 0.99 text); tokenizer matches token for token | `rabisco-model/tests/parity.rs` | CI with the model bundle |
| Runtime | ONNX Runtime loads as distributions install it (`libonnxruntime.so.1` only), whichever encoder runs first | `rabisco-model/tests/runtime.rs` | CI with the model bundle |
| Desktop data | `.desktop`, AppStream and GSettings files are valid | `meson test` | every push |
| Accessibility | every visible control has a screen-reader name | `build-aux/a11y-check.py` (AT-SPI, running app) | before releases |
| Accuracy | Sketchy memory recall; colour paintings | `rabisco-cli bench` | before changing descriptors or weights |

```text
                ▲ fewer, slower, broader
   benchmark    │  Sketchy recall, colour paintings
   parity       │  Rust ≡ PyTorch
   integration  │  decoding, thumbnails, scans, Meson validation
   unit + prop  │  descriptors, index, ranking, tokenizer, kernels
                ▼ many, fast, focused
```

## Run

```sh
cargo test --workspace --exclude rabisco-gnome           # unit, property, integration
meson setup build && meson test -C build                 # desktop data (needs GTK headers)
RABISCO_MODEL_DIR=~/.local/share/rabisco/models/siglip2-b32-256-w8 \
  cargo test -p rabisco-model -- --ignored               # parity, runtime (need the model)
rabisco-cli bench --split val --sweep                    # tune on validation
rabisco-cli bench --split test                           # report on test
```

Weights and thresholds are chosen on the validation split only; the test split
is used once, for the numbers in [benchmarks](benchmarks.md).
