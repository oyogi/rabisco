# Benchmarks

The search tests use the shipped engine (`rabisco bench`). The [cost measurements](#cost)
come from a laptop running Fedora 45 with a 15 W Intel Core i5-1335U.
Model selection and quantisation tests use the [export tools](../ml/README.md).

## At a glance

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/sketches-dark.svg">
  <img src="charts/sketches.svg" alt="Rabisco finds the original photo among the first ten results for 59% of sketches, compared with 37.4% for the model alone.">
</picture>

*Figure 1. Finding the original photo in Sketchy (Table 1). Source: Yogi Nam (2026).*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/words-dark.svg">
  <img src="charts/words.svg" alt="In English, Portuguese, Spanish, French and German, at least 95% of the first ten results match the category on average.">
</picture>

*Figure 2. Share of the first 10 results matching each Sketchy category (Table 3). Source: Yogi Nam (2026).*

`build-aux/charts.py` draws the charts from the tables below.

## Protocol

[Sketchy](https://faculty.cc.gatech.edu/~hays/tmp/sketchy-database.pdf) asked people to draw a photo
from memory right after it was hidden.
Sort visible, regular `.jpg` files per category. Starting at position zero,
every 10th photo is *test*, the next one
*validation*. The gallery holds both splits (2,501 photos). Each query is the
first sketch of a photo. A top-10 hit means the exact photo appears among
the first ten results. Only regular `.png` drawings are eligible. Both tools
strip the final hyphen and ASCII drawing number, then match the entire photo
ID. For example, `cat-side-1.png` belongs only to `cat-side.jpg`. Use
`bench --split val --manifest` to inspect the gallery and query pairs
without a model. The benchmark rejects an empty sample, an incomplete
index or a missing target before reporting scores. A photo with no matching
sketch stays in the gallery and is reported on standard error.

## Sketches (test split, 1,250 queries)

| Cues | Top-1 | Top-10 | Top-50 | Median rank |
|------|------:|-------:|-------:|------------:|
| Semantic | 6.7 % | 37.4 % | 62.5 % | 22 |
| Semantic, modality gap closed | 13.2 % | 55.4 % | 86.7 % | 9 |
| **+ shape (default)** | **17.2 %** | **59.0 %** | **88.0 %** | **8** |

*Table 1. Sketchy test results for Rabisco 0.9.0. Source: Yogi Nam and Codex (2026).*

The validation sweep selected a shape weight of 0.3. Repeating the test
with four encoder threads gave the same results for 0.8.1 and 0.9.0.
The first row previously reported 37.3% for top-10. Both versions gave
37.4% in the repeat run. The default ranking was unchanged.

## Colour paintings (test split)

The benchmark turns each photo into a 4 × 4 grid of slightly misplaced
blobs using the app's nine colours. This simulates a rough memory of a
scene, such as “blue on top and brown below”.

| Cues | Top-10 | Median rank |
|------|-------:|------------:|
| Semantic + shape | 1.4 % | 1,086 |
| **+ colour, weight 1 (default)** | **6.0 %** | **502** |

*Table 2. Synthetic paintings from Sketchy test photos. Source: Yogi Nam (2026).*

Adding colour raised top-10 recall from 1.4% to 6.0%. These rough paintings
still find the original photo much less often than the hand-drawn sketches.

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

*Table 3. Sketchy categories as text queries. Top-10 share measures the fraction of matching results in the first ten. AP is mean average precision. Source: Yogi Nam (2026).*

SigLIP's text clean-up deletes punctuation, gluing *guarda-chuva* or *l'arbre*
into words the model never learnt. Rabisco splits words there instead, which
leaves English unchanged. Prompt templates (*a photo of a {}.*, in English or
in the query's language, alone or averaged with the bare words) gave no
consistent gain on validation and are not used.

## Choosing the encoder

This historical experiment compared the semantic cue alone after centring
test queries using the validation mean. The current Python sweep compares
encoders on validation sketches. It estimates the mean from separate photos
at positions 2, 12, 22 and so on in each category. The Rust benchmark
reserves weight and prompt sweeps for validation.

| Model | Licence | Top-1 | Top-10 |
|-------|---------|------:|-------:|
| TinyCLIP ViT-8M/16 | MIT | 1.8 % | 9.3 % |
| OpenAI CLIP ViT-B/32 | MIT | 5.9 % | 34.1 % |
| TinyCLIP ViT-40M/32 | MIT | 7.9 % | 38.6 % |
| DataComp CLIP ViT-B/32, 256 px | MIT | 12.2 % | 49.9 % |
| **SigLIP 2 ViT-B/32, 256 px** | **Apache-2.0** | **12.2 %** | **55.3 %** |

*Table 4. Candidate encoders on Sketchy, semantic cue only. Source: Yogi Nam (2026).*

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="charts/encoders-dark.svg">
  <img src="charts/encoders.svg" alt="SigLIP 2 led the five models with 55.3% top-10 recall, followed by DataComp CLIP at 49.9%.">
</picture>

*Figure 3. Top-10 sketch retrieval by encoder (Table 4). Source: Yogi Nam (2026).*

Measured in PyTorch (`ml/`) before export. The shipped 8-bit model keeps a
cosine of 0.9997 to it.

## Making the model smaller

The experiment compares each quantised component with its floating-point
equivalent. It uses 96 photos and 96 validation sketches for the image tower.
The 252 text queries include the 125 category names both alone and in the
phrase *a photo of a …*, plus two queries in Portuguese. The comparison
centres text vectors the same way as search.

| Part | Format | Size | Cosine to the float model | Decision |
|------|--------|-----:|---------------------------|----------|
| Image tower | 8-bit, blocks of 128 | 105 MB | 0.9998 photos, 0.9998 sketches | kept |
| Image tower | 4-bit, round to nearest, blocks of 32 | 68 MB | 0.968 photos, 0.943 sketches | rejected |
| Image tower | 4-bit, HQQ, blocks of 32 | 79 MB | 0.976 photos, 0.956 sketches | rejected |
| Text tower | 4-bit, round to nearest, blocks of 32 | 56 MB | 0.985, worst 0.931 | rejected |
| Token table | 8-bit rows | 198 MB | 0.9991, worst 0.990 | replaced |
| Token table | NF4, groups of 32 | 111 MB | 0.983, worst 0.803 | rejected |
| Token table | 6-bit, groups of 32 | 160 MB | 0.998, worst 0.984 | kept |

*Table 5. Quantising one part of the bundle at a time, with the rest at 8 bits. Source: Yogi Nam (2026).*

4-bit weights lose too much of both towers, so they stay at 8 bits. The token
table drops to 6 bits, 38 MB less, and text search on the test split keeps a
mean AP of 93.8 % across the five languages (Table 3).

The installed copy of that 160 MB table takes 114.2 MB. Packaging skips
unreachable rows and keeps the original 6-bit values. All five languages
gave the same test scores with the full and compact tables.

## Cost

| | Value |
|-|------:|
| Historical query benchmark, 2,501 pictures | 130 ms median, 176 ms p95 |
| Index | 2,106 bytes per picture |
| Peak memory, engine only (CLI) | 238 MB |
| Peak memory, GNOME app: sketch / sketch + text | 330 MB / 434 MB |
| GNOME app 90 s after the last search (encoders unloaded) | 149 MB |
| Indexing, cold (no desktop thumbnails) | 7 to 11 pictures/s |
| Indexing 12 MP PNG without / with desktop thumbnails | 6 / 10 pictures/s |
| Indexing 12 MP AVIF without / with desktop thumbnails | 4 / 8 pictures/s |
| Peak memory, GNOME app indexing 300 photos / 48 of 12 to 24 MP, mostly PNG | 415 MB / 562 MB |

*Table 6. Cost on an Intel Core i5-1335U (15 W). Source: Yogi Nam (2026).*

The old timer included a second image encoding for the raw comparison and
ranked 50 results. The current timer builds the window's query and ranks
121 results, excluding comparisons, file checks and display. It reports the
first query separately from the median and p95 of subsequent queries. A new
run on the reference laptop is needed to assess the latency target.

## Reproduce

```sh
build-aux/fetch-model.sh ~/.local/share/rabisco/models
cargo run --release -p rabisco-cli -- bench --split val --sweep
cargo run --release -p rabisco-cli -- bench --split val --queries paintings --sweep
cargo run --release -p rabisco-cli -- bench --split val --queries text --sweep
cargo run --release -p rabisco-cli -- --threads 4 bench --split test
cargo run --release -p rabisco-cli -- --threads 4 bench --split test --queries paintings
cargo run --release -p rabisco-cli -- --threads 4 bench --split test --queries text
```

Set `SKETCHY_ROOT` to the folder holding `photo/` and `sketch/` before running
the commands. The [engine](architecture.md#ranking) needs ONNX Runtime.
