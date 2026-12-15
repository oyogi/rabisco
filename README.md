<div align="center">

<img src="data/icons/hicolor/scalable/apps/io.github.oyogi.Rabisco.svg" width="112" alt="">

# Rabisco

**Find any picture by sketching what you remember.**

[![CI](https://github.com/oyogi/rabisco/actions/workflows/ci.yml/badge.svg)](https://github.com/oyogi/rabisco/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/oyogi/rabisco?sort=semver)](https://github.com/oyogi/rabisco/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/main-dark.png">
  <img src="data/screenshots/main.png" alt="Rabisco: a sketch of a laptop on a wooden desk, and the photos it found">
</picture>

<sub><em>Figure 1. Finding photos of a laptop from a sketch. Source: Yogi Nam (2026); photos from Unsplash.</em></sub>

</div>

Forgot the file name but remember the picture? Draw it: outlines where they
were, colours where they were and, if you like, a few words in any language. Or
start from a picture you have and get the ones like it, with how similar each
is. Rabisco ranks the pictures in your folders while you draw. Nothing leaves
your computer.

## Install

<a href="https://flathub.org/apps/io.github.oyogi.Rabisco"><img width="180" alt="Get it on Flathub" src="https://flathub.org/api/badge?locale=en"></a>

```sh
flatpak install flathub io.github.oyogi.Rabisco
```

**Without Flathub:** download `rabisco.flatpak` from the
[latest release](https://github.com/oyogi/rabisco/releases/latest), then

```sh
flatpak install --user ./rabisco.flatpak
```

**From source** (GNOME 51 SDK; ONNX Runtime is built on the first run):

```sh
flatpak run org.flatpak.Builder --user --install build build-aux/flatpak/io.github.oyogi.Rabisco.yml
```

## Use

- **Draw.** Pen (<kbd>P</kbd>) for outlines, brush (<kbd>B</kbd>) for colours,
  eraser (<kbd>E</kbd>) removes whole strokes. Results follow every stroke.
- **Start from a picture.** Open (<kbd>Ctrl</kbd>+<kbd>O</kbd>), drop or paste
  (<kbd>Ctrl</kbd>+<kbd>V</kbd>) one; each result shows how similar it is.
- **GNOME Files.** Add the menu items from the tour or *Preferences → GNOME
  Files* (needs `nautilus-python`). Then right-click a picture → *Find Similar
  Pictures*, or a folder → *Search by Sketch…*
- **Activities.** Type a description, in any language.
- **Terminal.**

  ```sh
  alias rabisco-cli='flatpak run --command=rabisco-cli io.github.oyogi.Rabisco'
  rabisco-cli search --sketch drawing.png --text "at the beach"
  rabisco-cli search --like ~/Pictures/photo.jpg
  ```
- **AI agents.** `rabisco-cli mcp` is a [Model Context Protocol](https://modelcontextprotocol.io)
  server with one read-only tool, `search_pictures`: a description, an example
  picture, or both; optionally a folder and how many results.

  ```sh
  claude mcp add rabisco -- flatpak run --command=rabisco-cli io.github.oyogi.Rabisco mcp
  ```

  Other agents take the same command and arguments in their `mcpServers`
  setting. Example pictures must be in Pictures.

## More

### Features

|  | Rabisco | digiKam | rclip | Immich |
|--|:-------:|:-------:|:-----:|:------:|
| Search by outlines | ✓ | – | – | – |
| Search by colour layout | ✓ | ✓ | – | – |
| Text in any language | ✓ | – | English | ✓ |
| Inside the file manager and desktop search | ✓ | – | – | – |
| Runs on a laptop, no server | ✓ | ✓ | ✓ | – |

*Table 1. Rabisco and similar tools. Source: Yogi Nam (2026), from each project's documentation.*

- **Three cues, one ranking.** A SigLIP 2 embedding says *what* is drawn, an
  oriented-edge map says *where the outlines are*, a colour grid says *where
  the colours are*. Scores are standardised and fused, so any mix works.
- **Built for memory, measured on memory.** Tuned and evaluated on sketches
  people drew from memory ([Sketchy](docs/benchmarks.md)): top-1 accuracy
  **2.6×** a plain CLIP-style search.
- **Native on GNOME.** GTK 4 and libadwaita, adaptive layout, dark mode,
  GNOME Files menu items, Activities search, a first-run tour, screen reader
  labels, eleven languages.
- **Light.** 2 KB per picture, 130 ms per query on a 15 W laptop CPU, no
  daemon: zero memory when you are not searching.

### Accuracy

| Cues | Top-1 | Top-10 | Median rank |
|------|------:|-------:|------------:|
| Semantic only (CLIP-style) | 6.7 % | 37.3 % | 22 |
| + modality gap closed | 13.2 % | 55.4 % | 9 |
| **+ shape (Rabisco)** | **17.2 %** | **59.0 %** | **8** |

*Table 2. Finding the exact photo among 2,501 from a sketch drawn from memory. Source: Yogi Nam (2026), on the Sketchy database.*

Text works across languages: of the first 10 pictures found for a typed
category name, 98.9 % belong to it in English and 94.8 % in Portuguese.

Protocol, text in five languages, model selection and costs:
[benchmarks](docs/benchmarks.md).

### Architecture

![A sketch becomes three cues that rank the memory-mapped index](docs/diagrams/pipeline.drawio.svg)

*Figure 2. How a search runs. Source: Yogi Nam (2026).*

A Rust engine with a platform-neutral core and thin frontends: the GTK app, the
command line and MCP server, the GNOME Files extension. Components, classes,
sequences and deployment: [architecture](docs/architecture.md); what it must
do: [requirements](docs/requirements.md).

### Tests

| Level | Covers | Command |
|-------|--------|---------|
| Unit, property, integration | descriptors, index, ranking, tokenizer, kernels, decoding, MCP | `cargo test --workspace --exclude rabisco-gnome` |
| Desktop data | `.desktop`, AppStream, GSettings | `meson setup build && meson test -C build` |
| Parity, runtime | Rust encoders equal PyTorch; ONNX Runtime loads | `cargo test -p rabisco-model -- --ignored` |
| Accuracy | Sketchy memory recall, text in five languages | `rabisco-cli bench --split test` |

*Table 3. Test levels. Source: Yogi Nam (2026).*

Details and the test pyramid: [testing](docs/testing.md).

### Decisions

| Decision | Why |
|----------|-----|
| SigLIP 2 ViT-B/32 with 8-bit weights | Most accurate of five encoders on memory recall; multilingual; 0.9997 cosine to the float model |
| Queries centred on their modality's mean | Sketches embed far from photos; top-1 doubles |
| One memory-mapped, immutable index | 2 KB per picture, instant opening, atomic updates, no database |
| No daemon | Zero memory when unused; D-Bus starts it on demand |
| Flatpak only, extension written by the app | One build for every distribution; GNOME Files items with one click, no root |

*Table 4. Main decisions. Source: Yogi Nam (2026).*

All decisions, with their consequences: [architecture](docs/architecture.md#decisions).

## Credits

Code under the [MIT licence](LICENSE). Encoder: [SigLIP 2](https://huggingface.co/timm/ViT-B-32-SigLIP2-256)
(Google, Apache-2.0). Evaluation: [Sketchy](https://doi.org/10.1145/2897824.2925954)
(Sangkloy et al., 2016). Sketch statistics: [Quick, Draw!](https://quickdraw.withgoogle.com/data)
(Google, CC BY 4.0). Screenshot photos: [Unsplash](https://unsplash.com/license) via Lorem Picsum.
