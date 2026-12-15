# Benchmarks

All numbers come from the shipped engine (`rabisco bench`) on a 13th-gen
Intel Core i5-1335U (15 W, 10 cores), Fedora 45.

## Protocol

[Sketchy](https://doi.org/10.1145/2897824.2925954) asked people to draw a photo
from memory right after it was hidden, which is exactly how Rabisco is used.
Photos are sorted per category; every 10th photo is *test*, the next one
*validation*. The gallery holds both splits (2,501 photos); each query is the
first sketch of a photo, and success means ranking *that* photo, not just one
of its category.

## Sketches (test split, 1,250 queries)

| Cues | Top-1 | Top-10 | Top-50 | Median rank |
|------|------:|-------:|-------:|------------:|
| Semantic | 6.7 % | 37.3 % | 62.5 % | 22 |
| Semantic, modality gap closed | 13.2 % | 55.4 % | 86.7 % | 9 |
| **+ shape (default)** | **17.2 %** | **59.0 %** | **88.0 %** | **8** |

*Table 1. Sketch queries, test split. Source: Yogi Nam (2026), on the Sketchy database.*

Shape weight 0.3 was the best of `0, 0.1 … 1` on validation (Top-1 15.4 → 21.5 %).

## Colour paintings (test split)

Queries are 4 × 4 blobs painted from each photo in the app's nine colours,
slightly misplaced: a stand-in for "it was blue on top and brown below".

| Cues | Top-10 | Median rank |
|------|-------:|------------:|
| Semantic + shape | 1.4 % | 1,086 |
| **+ colour, weight 1 (default)** | **6.0 %** | **502** |

*Table 2. Colour paintings, test split. Source: Yogi Nam (2026), on the Sketchy database.*

Colour turns an uninformative query into a useful one; weight 1 was the knee
of the validation sweep.

## Text (test split, 63 categories)

Each Sketchy category name, typed as a person would in five languages
([hand-written](../crates/rabisco-cli/src/bench/categories.tsv)), should bring
up that category's 20 photos. Even categories are *test*, odd ones
*validation*, so nothing is tuned on the words it is scored with.

| Language | Example | Top-1 | Top-10 share | AP | AP, punctuation deleted |
|----------|---------|------:|-------------:|---:|------------------------:|
| English | sword | 100 % | 98.9 % | 96.8 % | 96.8 % |
| Portuguese | espada | 98.4 % | 94.8 % | **91.6 %** | 91.1 % |
| Spanish | espada | 100 % | 96.3 % | 93.1 % | 93.1 % |
| French | épée | 100 % | 98.4 % | **95.1 %** | 93.5 % |
| German | Schwert | 96.8 % | 95.6 % | 92.6 % | 92.6 % |

*Table 3. Category names as text queries, test split; top-10 share is the part of the first 10 results from the category, AP the mean average precision. Source: Yogi Nam (2026), on the Sketchy database.*

SigLIP's text clean-up deletes punctuation, gluing *guarda-chuva* or *l'arbre*
into words the model never learnt; Rabisco splits words there instead, which
leaves English unchanged. Prompt templates (*a photo of a {}.*, in English or
in the query's language, alone or averaged with the bare words) gave no
consistent gain on validation and are not used.

## Choosing the encoder

Semantic cue only, modality gap closed, same protocol:

| Model | Licence | Top-1 | Top-10 |
|-------|---------|------:|-------:|
| TinyCLIP ViT-8M/16 | MIT | 1.8 % | 9.3 % |
| OpenAI CLIP ViT-B/32 | MIT | 5.9 % | 34.1 % |
| TinyCLIP ViT-40M/32 | MIT | 7.9 % | 38.6 % |
| DataComp CLIP ViT-B/32, 256 px | MIT | 12.2 % | 49.9 % |
| **SigLIP 2 ViT-B/32, 256 px** | **Apache-2.0** | **12.2 %** | **55.3 %** |

*Table 4. Candidate encoders, semantic cue only. Source: Yogi Nam (2026), on the Sketchy database.*

Measured in PyTorch (`ml/`) before export; the shipped 8-bit model keeps a
cosine of 0.9997 to it.

## Cost

| | Value |
|-|------:|
| Query, encode + rank 2,501 pictures | 130 ms median, 176 ms p95 |
| Index | 2,106 bytes per picture |
| Peak memory, engine only (CLI) | 238 MB |
| Peak memory, GNOME app: sketch / sketch + text | 330 MB / 434 MB |
| GNOME app 90 s after the last search (encoders unloaded) | 149 MB |
| Indexing, cold (no desktop thumbnails) | 7–11 pictures/s |
| Peak memory while indexing: 300 photos / 48 of 12–24 MP, mostly PNG | 365 MB / 674 MB |

*Table 5. Cost on an Intel Core i5-1335U (15 W). Source: Yogi Nam (2026).*

## Reproduce

```sh
uv --directory ml run python -m rabisco_ml.export ~/.local/share/rabisco/models/siglip2-b32-256-w8
cargo run --release -p rabisco-cli -- bench --split val --sweep
cargo run --release -p rabisco-cli -- bench --split test --sweep
cargo run --release -p rabisco-cli -- bench --split test --queries paintings
cargo run --release -p rabisco-cli -- bench --split val --queries text --sweep
cargo run --release -p rabisco-cli -- bench --split test --queries text
```

Set `SKETCHY_ROOT` to the folder holding `photo/` and `sketch/`.
