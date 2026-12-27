<div align="center">

# <img src="data/icons/hicolor/scalable/apps/io.github.oyogi.Rabisco.svg" alt="" width="52" align="middle"> Rabisco

**Find a photo with a sketch, a few words or another picture.**

![Flatpak · x86_64](https://img.shields.io/badge/Flatpak-x86__64-4a86cf?logo=flatpak&logoColor=white)
[![Release](https://img.shields.io/github/v/release/oyogi/rabisco?color=1a5fb4)](https://github.com/oyogi/rabisco/releases/latest)
[![CI](https://github.com/oyogi/rabisco/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/oyogi/rabisco/actions/workflows/ci.yml)
[![License MIT](https://img.shields.io/badge/license-MIT-1a5fb4)](LICENSE)

[**Download for Linux**](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak) · [Installation](#install) · [User guide](docs/guide.md) · [Português](README.pt-BR.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/main-dark.png">
  <img src="data/screenshots/main.png" width="720" alt="A rough sketch of a laptop on the left and matching photos of laptops on wooden desks on the right.">
</picture>

<sub><em>Figure 1. From sketch to photos. Source: Yogi Nam (2026).</em></sub>

</div>

## Install

On x86-64 Linux, open `rabisco.flatpak` in **GNOME Software** and select
**Install**. Or run this in the download folder.

```sh
flatpak install --user ./rabisco.flatpak
```

[Flatpak setup and updates](docs/guide.md#install-and-update) · [Release notes and checksum](https://github.com/oyogi/rabisco/releases/latest)

## Use

Rabisco indexes your **Pictures** folder on the first run. Add another folder
in **Preferences → Folders**. The Flatpak searches offline and has no network access.

Remember a laptop on a wooden desk? Start with any of these.

- **Sketch** the screen and keyboard, then paint the desk brown. Leave the rest blank.
- **Type** “laptop on a wooden desk” to search by words alone or refine the sketch.
- **Drop in a photo** or paste a screenshot to [find similar pictures](docs/guide.md#find-a-picture).

Results change as you draw. Click a picture to open it or right-click it
and choose **Show in Files** to find its folder.

[Shortcuts](docs/guide.md#shortcuts) · [Formats](docs/guide.md#picture-formats) · [GNOME Files](docs/guide.md#gnome-files) · [Privacy](docs/guide.md#privacy)

## How it works

Rabisco keeps about 2 KB per photo in a local index. SigLIP 2 matches words
and pictures by subject. The Rust engine also compares outlines and the
position of colours in sketches and photos.

In a [test with 1,250 sketches and 2,501 photos](docs/benchmarks.md#protocol),
the original photo appeared in the **first ten results 59% of the time**.

<details>
<summary>See how the three matching signals work together</summary>

<p align="center">
  <img src="docs/diagrams/matching.drawio.svg" width="720" alt="Rabisco combines the subject, outlines and painted colours of a sketch to rank photos."><br>
  <sub><em>Figure 2. Three clues from one sketch. Source: Codex (2026).</em></sub>
</p>

</details>

[Architecture](docs/architecture.md) · [Command line](docs/architecture.md#command-line) · [Benchmarks](docs/benchmarks.md) · [Credits](docs/guide.md#credits)

[Contributing](CONTRIBUTING.md) · [Report a bug](https://github.com/oyogi/rabisco/issues/new?template=bug.yml) · [Security](SECURITY.md) · [MIT licence](LICENSE)
