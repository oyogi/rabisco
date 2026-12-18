# Benchmarks

All numbers come from the shipped engine (`rabisco bench`) on a 13th-gen
Intel Core i5-1335U (15 W, 10 cores), Fedora 45.

## At a glance

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sketches-dark.svg">
  <img src="charts/sketches.svg" alt="Bar chart: how often the photo drawn from memory comes first, in the first 10 and in the first 50 results, with Rabisco and with the AI model alone. Rabisco finds it more often in all three.">
</picture>

*Figure 1. How often Rabisco and the AI model on its own find the photo that was drawn (Table 1). Source: Yogi Nam (2026), on the Sketchy database.*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/words-dark.svg">
  <img src="charts/words.svg" alt="Bar chart: the share of the first 10 results that match a word typed in English, Portuguese, Spanish, French or German. All five are close to 100 %.">
</picture>

*Figure 2. How many of the first 10 results match a word typed in each language (Table 3). Source: Yogi Nam (2026), on the Sketchy database.*

`build-aux/charts.py` draws the charts from the tables below.

## Protocol

[Sketchy](https://doi.org/10.1145/2897824.2925954) asked people to draw a photo
from memory right after it was hidden, which is exactly how Rabisco is used.
Photos are sorted per category. Every 10th photo is *test*, the next one
*validation*. The gallery holds both splits (2,501 photos). Each query is the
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

Colour turns an uninformative query into a useful one, and weight 1 was the knee
of the validation sweep.

## Text (test split, 63 categories)

Each Sketchy category name, typed as a person would in five languages
([hand-written](../crates/rabisco-cli/src/bench/categories.tsv)), should bring
up that category's 20 photos. Even categories are *test*, odd ones
*validation*, so nothing is tuned on the words it is scored with.

| Language | Example | Top-1 | Top-10 share | AP | AP, punctuation deleted |
|----------|---------|------:|-------------:|---:|------------------------:|
| English | sword | 100 % | 99.0 % | 96.8 % | 96.8 % |
| Portuguese | espada | 98.4 % | 95.1 % | **91.4 %** | 91.1 % |
| Spanish | espada | 98.4 % | 96.3 % | 93.0 % | 93.0 % |
| French | épée | 100 % | 98.7 % | **95.2 %** | 93.6 % |
| German | Schwert | 96.8 % | 95.7 % | 92.7 % | 92.7 % |

*Table 3. Category names as text queries, test split. Top-10 share is the part of the first 10 results from the category, AP the mean average precision. Source: Yogi Nam (2026), on the Sketchy database.*

SigLIP's text clean-up deletes punctuation, gluing *guarda-chuva* or *l'arbre*
into words the model never learnt. Rabisco splits words there instead, which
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

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/encoders-dark.svg">
  <img src="charts/encoders.svg" alt="Bar chart: how often each of five AI models, on its own, puts the drawn photo in the first 10 results. SigLIP 2, which Rabisco uses, does it most often.">
</picture>

*Figure 3. How often each AI model on its own finds the drawn photo in its first 10 results (Table 4). Source: Yogi Nam (2026), on the Sketchy database.*

Measured in PyTorch (`ml/`) before export. The shipped 8-bit model keeps a
cosine of 0.9997 to it.

## Making the model smaller

Each part of the bundle was quantised further and compared with the float
model: on 96 photos and 96 validation sketches for the image tower, and on 252
text queries for text (the 125 category names, alone and as *a photo of a …*,
and two in Portuguese), centred as search uses them.

| Part | Format | Size | Cosine to the float model | Decision |
|------|--------|-----:|---------------------------|----------|
| Image tower | 8-bit, blocks of 128 | 105 MB | 0.9998 photos, 0.9998 sketches | kept |
| Image tower | 4-bit, round to nearest, blocks of 32 | 68 MB | 0.968 photos, 0.943 sketches | rejected |
| Image tower | 4-bit, HQQ, blocks of 32 | 79 MB | 0.976 photos, 0.956 sketches | rejected |
| Text tower | 4-bit, round to nearest, blocks of 32 | 56 MB | 0.985, worst 0.931 | rejected |
| Token table | 8-bit rows | 198 MB | 0.9991, worst 0.990 | replaced |
| Token table | NF4, groups of 32 | 111 MB | 0.983, worst 0.803 | rejected |
| Token table | 6-bit, groups of 32 | 160 MB | 0.998, worst 0.984 | kept |

*Table 5. Quantising the bundle further, one part at a time, the rest at 8 bits. Source: Yogi Nam (2026), on the Sketchy database.*

4-bit weights lose too much of both towers, so they stay at 8 bits. The token
table drops to 6 bits, 38 MB less, and text search on the test split keeps a
mean AP of 93.8 % across the five languages (Table 3).

The installed copy of that 160 MB table takes 114.2 MB. Packaging skips
unreachable rows and keeps the original 6-bit values. All five languages
gave the same test scores with the full and compact tables.

## Cost

| | Value |
|-|------:|
| Query, encode + rank 2,501 pictures | 130 ms median, 176 ms p95 |
| Index | 2,106 bytes per picture |
| Peak memory, engine only (CLI) | 238 MB |
| Peak memory, GNOME app: sketch / sketch + text | 330 MB / 434 MB |
| GNOME app 90 s after the last search (encoders unloaded) | 149 MB |
| Indexing, cold (no desktop thumbnails) | 7 to 11 pictures/s |
| Peak memory while indexing: 300 photos / 48 of 12 to 24 MP, mostly PNG | 365 MB / 674 MB |

*Table 6. Cost on an Intel Core i5-1335U (15 W). Source: Yogi Nam (2026).*

## Reproduce

```sh
uv --directory ml run python -m rabisco_ml.export ~/.local/share/rabisco/models/siglip2-b32-256-w8-t6
cargo run --release -p rabisco-cli -- bench --split val --sweep
cargo run --release -p rabisco-cli -- bench --split test --sweep
cargo run --release -p rabisco-cli -- bench --split test --queries paintings
cargo run --release -p rabisco-cli -- bench --split val --queries text --sweep
cargo run --release -p rabisco-cli -- bench --split test --queries text
```

Set `SKETCHY_ROOT` to the folder holding `photo/` and `sketch/`.
