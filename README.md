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

## Why Rabisco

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
  labels, Brazilian Portuguese.
- **Light.** 2 KB per picture, 130 ms per query on a 15 W laptop CPU, no
  daemon: zero memory when you are not searching.

## Accuracy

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

## Install

**Fedora:** download the RPMs from the [latest release](https://github.com/oyogi/rabisco/releases/latest), then

```sh
sudo dnf install ./rabisco-*.rpm
```

With the Flatpak, `rabisco-nautilus` alone adds the GNOME Files menu items.

**From source** (Rust ≥ 1.92, Meson, GTK 4, libadwaita, ONNX Runtime, `nautilus-devel`; `-Dapp=false` builds only the GNOME Files extension):

```sh
build-aux/fetch-model.sh models
meson setup build -Dmodel=models/siglip2-b32-256-w8
meson compile -C build && sudo meson install -C build
```

**Flatpak** (GNOME 51 SDK): `flatpak run org.flatpak.Builder --user --install build build-aux/flatpak/io.github.oyogi.Rabisco.yml`

## Use

- **Draw.** Pen (<kbd>P</kbd>) for outlines, brush (<kbd>B</kbd>) for colours,
  eraser (<kbd>E</kbd>) removes whole strokes. Results follow every stroke.
- **Start from a picture.** Open (<kbd>Ctrl</kbd>+<kbd>O</kbd>), drop or paste
  (<kbd>Ctrl</kbd>+<kbd>V</kbd>) one; each result shows how similar it is.
- **GNOME Files.** Right-click a picture → *Find Similar Pictures*; right-click
  a folder → *Search by Sketch…*
- **Activities.** Type a description, in any language.
- **Terminal.**

  ```sh
  rabisco-cli index ~/Pictures
  rabisco-cli search --sketch drawing.png --text "at the beach"
  rabisco-cli search --like photo.jpg
  ```
- **AI agents.** `rabisco-cli mcp` is a [Model Context Protocol](https://modelcontextprotocol.io)
  server with one read-only tool, `search_pictures`: a description, an example
  picture, or both; optionally a folder and how many results. Register it with
  your agent:

  ```json
  { "mcpServers": { "rabisco": { "command": "rabisco-cli", "args": ["mcp"] } } }
  ```

  With the Flatpak, the command is `flatpak` and the arguments are
  `["run", "--command=rabisco-cli", "io.github.oyogi.Rabisco", "mcp"]`; it
  searches the app's index, and example pictures must be in Pictures. In
  Claude Code: `claude mcp add rabisco -- rabisco-cli mcp`.

## How it works

![A sketch becomes three cues that rank the memory-mapped index](docs/diagrams/pipeline.drawio.svg)

*Figure 2. How a search runs. Source: Yogi Nam (2026).*

Rust engine, platform-neutral core, thin frontends.
[Architecture](docs/architecture.md) ·
[requirements](docs/requirements.md) ·
[testing](docs/testing.md) ·
[decisions](docs/architecture.md#decisions) ·
[contributing](CONTRIBUTING.md)

## Credits

Code under the [MIT licence](LICENSE). Encoder: [SigLIP 2](https://huggingface.co/timm/ViT-B-32-SigLIP2-256)
(Google, Apache-2.0). Evaluation: [Sketchy](https://doi.org/10.1145/2897824.2925954)
(Sangkloy et al., 2016). Sketch statistics: [Quick, Draw!](https://quickdraw.withgoogle.com/data)
(Google, CC BY 4.0). Screenshot photos: [Unsplash](https://unsplash.com/license) via Lorem Picsum.
