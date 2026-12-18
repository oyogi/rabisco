<div align="center">

# <img src="data/icons/hicolor/scalable/apps/io.github.oyogi.Rabisco.svg" alt="" width="52" align="middle">Rabisco

**Find photos with a sketch.**

Draw what you remember, type a description or drop in a photo. Rabisco searches your folders offline.

[**Download for Linux**](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak) · [What's new](https://github.com/oyogi/rabisco/releases/latest)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/main-dark.png">
  <img src="data/screenshots/main.png" width="720" alt="A rough sketch of a laptop on the left and matching photos of laptops on wooden desks on the right.">
</picture>

<sub><em>Figure 1. From sketch to photos. Source: Yogi Nam (2026).</em></sub>

</div>

## Install

Open `rabisco.flatpak` in **GNOME Software** and select **Install**.
You'll need Flatpak on x86-64 Linux. [Installation help](docs/guide.md#install-and-update)

## Use

Rabisco starts with your **Pictures** folder. Add others in **Preferences → Folders**.

- **Draw** the outline of a laptop. Paint the desk brown. Leave the rest blank.
- **Type** “laptop on a wooden desk” to search by words alone or refine your sketch.
- **Drop in a photo** or paste a screenshot to find similar pictures.

Results update as you draw or type. Click a picture to open it.

[User guide](docs/guide.md) · [Formats](docs/guide.md#picture-formats) · [GNOME Files](docs/guide.md#gnome-files) · [Privacy](docs/guide.md#privacy)

## How it works

<p align="center">
  <img src="docs/diagrams/matching.drawio.svg" width="720" alt="Rabisco combines the subject, outlines and painted colours of a sketch to rank photos."><br>
  <sub><em>Figure 2. Three clues from one sketch. Source: Codex (2026).</em></sub>
</p>

Rabisco stores about 2 KB per photo in a local index. SigLIP 2 matches words
and pictures by subject. For sketches and photos, the Rust engine also
compares outlines and the position of colours.

In a [test with 1,250 sketches and 2,501 photos](docs/benchmarks.md#protocol),
the original photo appeared in the **first ten results 59% of the time**.

[Architecture and diagrams](docs/architecture.md) · [Benchmarks](docs/benchmarks.md) · [Contributing](CONTRIBUTING.md) · [MIT licence](LICENSE) · [Credits](docs/guide.md#credits)
