# 1. Rust engine, thin platform frontends

**Context.** Rabisco should run on Linux desktops first, with web and mobile in reach. Search must be fast and light on a 15 W laptop.

**Decision.** All logic lives in Rust crates. `rabisco-core` has no I/O, threads (except optional rayon) or model runtime, so it compiles to `wasm32` and Android unchanged. Frontends (GTK app, CLI, GNOME Files extension) only translate events into engine calls.

**Consequences.** One tested implementation of descriptors, index and ranking everywhere. Platform code stays small. Encoders are injected, so a browser can use ONNX Runtime Web and Android NNAPI without touching the core.
