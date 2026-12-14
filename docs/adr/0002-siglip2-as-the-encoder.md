# 2. SigLIP 2 ViT-B/32 as the encoder

**Context.** The encoder decides quality. Candidates were measured on Sketchy memory recall (2,500 photos, 1,250 sketches, sketch-to-photo, gap-corrected; see [benchmarks](../benchmarks.md)):

| Model | Licence | Top-10 |
|-------|---------|-------:|
| TinyCLIP ViT-8M/16 | MIT | 9.3% |
| OpenAI CLIP ViT-B/32 | MIT | 34.1% |
| TinyCLIP ViT-40M/32 | MIT | 38.6% |
| DataComp ViT-B/32 (256 px) | MIT | 49.9% |
| **SigLIP 2 ViT-B/32 (256 px)** | **Apache-2.0** | **55.3%** |

**Decision.** Ship SigLIP 2 ViT-B/32 at 256 px. It is the most accurate at B/32 cost, uses no crop (`squash` resize keeps the whole picture, which is what people remember) and its text tower is multilingual.

**Consequences.** Text search works in Portuguese and other languages. The text tower's 256k-token vocabulary is large; [ADR 3](0003-weight-only-8-bit-quantisation.md) and [ADR 5](0005-one-memory-mapped-index-file.md) keep it cheap.
