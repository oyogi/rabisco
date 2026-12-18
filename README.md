<div align="center">

<img src="data/icons/hicolor/scalable/apps/io.github.oyogi.Rabisco.svg" width="112" alt="">

# Rabisco

**Find any picture by sketching what you remember.**

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="data/screenshots/main-dark.png">
  <img src="data/screenshots/main.png" alt="Rabisco: a sketch of a laptop on a wooden desk, and the photos it found">
</picture>

<sub><em>Figure 1. Finding photos of a laptop from a sketch. Source: Yogi Nam (2026), photos from Unsplash.</em></sub>

</div>

Forgot the file name but remember the picture? Draw it: the outlines where they
were, the colours where they were. Or describe it in a few words, in any
language. Rabisco looks through your photos while you draw.

You can also start from a picture you have and see how similar each result is.
Rabisco searches on your computer and works offline.

## Install

Download [rabisco.flatpak](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak)
for x86-64 Linux and open it in GNOME Software. You can also install it from
the download folder in a terminal.

```sh
flatpak install --user rabisco.flatpak
```

New to Flatpak? [Set it up](https://flathub.org/setup) first. For updates,
download the new bundle from the [releases page](https://github.com/oyogi/rabisco/releases)
and open it again.

**From source:** see [CONTRIBUTING](CONTRIBUTING.md).

## Use

- **Your pictures.** Rabisco searches your Pictures folder and the folders you
  add in *Preferences*. Use *Where to Search* to narrow a search or try
  another folder. Rabisco skips hidden files and folders, camera RAW and SVG.

  | Format | Extensions |
  |--------|------------|
  | JPEG | `.jpg` `.jpeg` `.jpe` `.jfif` |
  | PNG, animated PNG | `.png` `.apng` |
  | WebP | `.webp` |
  | HEIC, HEIF | `.heic` `.heif` `.hif` |
  | AVIF | `.avif` `.avifs` |
  | JPEG XL | `.jxl` |
  | GIF | `.gif` |
  | BMP | `.bmp` |
  | TIFF | `.tif` `.tiff` |
  | Windows icon | `.ico` |
  | Targa | `.tga` |
  | DirectDraw Surface (DXT) | `.dds` |
  | Netpbm | `.pnm` `.pbm` `.pgm` `.ppm` `.pam` |
  | Radiance HDR | `.hdr` `.rgbe` |
  | OpenEXR | `.exr` |
  | Quite OK Image | `.qoi` |
  | X PixMap | `.xpm` |

  *Table 1. Picture formats Rabisco reads. Source: Yogi Nam (2026).*

  The Flatpak uses GNOME's image loaders for HEIF, AVIF, JPEG XL, OpenEXR,
  QOI and XPM. The standalone Rust CLI needs desktop thumbnails for these.
  Animated pictures are indexed as still images.

- **Draw.** Pen (<kbd>P</kbd>) for outlines, brush (<kbd>B</kbd>) for colours,
  eraser (<kbd>E</kbd>) to remove whole strokes. Results follow every stroke.
- **Start from a picture.** Open (<kbd>Ctrl</kbd>+<kbd>O</kbd>), drop or paste
  (<kbd>Ctrl</kbd>+<kbd>V</kbd>) one, or a screenshot you just took.
- **Activities.** Press <kbd>Super</kbd> and type what you are looking for. If
  Rabisco's results do not show, turn it on or move it up in *Settings → Search*.
- **GNOME Files.** Turn on *Right-Click Menu Items* in the getting started tour
  or in *Preferences → GNOME Files*, then right-click a picture → *Find Similar
  Pictures*, or a folder → *Search by Sketch…* The menu items need nautilus-python:

  | System | Command |
  |--------|---------|
  | Fedora | `sudo dnf install nautilus-python` |
  | Ubuntu, Debian | `sudo apt install python3-nautilus` |
  | Arch | `sudo pacman -S python-nautilus` |

  *Table 2. Installing nautilus-python. Source: Yogi Nam (2026).*

  Log out and back in once for Files to load the extension. The switch only
  appears when the app can write to the Files extensions folder.

- **Terminal.** The app also runs from a terminal:

  ```sh
  flatpak run io.github.oyogi.Rabisco search --text "a dog on the beach"
  flatpak run io.github.oyogi.Rabisco search --like ~/Pictures/photo.jpg
  ```

  Add `--help` for everything else.
- **AI agents.** `rabisco mcp` lets agents search your pictures through the
  [Model Context Protocol](https://modelcontextprotocol.io). In Claude Code:

  ```sh
  claude mcp add rabisco -- flatpak run io.github.oyogi.Rabisco mcp
  ```

## Privacy

The Flatpak has no network access. It reads Pictures and the desktop thumbnail
cache. Rabisco saves file paths, sizes, modification times, dimensions and
visual descriptors in `~/.var/app/io.github.oyogi.Rabisco/cache/rabisco/index.rbx`.
You can delete this file with the app closed. Rabisco rebuilds it on next launch.

The window and Activities search the folders in *Preferences* by default.
A folder opened for a single search can stay in the index. The command line
and MCP search the entire index by default. An agent you connect can receive
file paths and scores, so check its privacy settings before connecting it.

The optional Files switch installs a Python extension in
`~/.local/share/nautilus-python/extensions`. Turn it off before uninstalling
Rabisco to remove the extension.

## Compared with other apps

|  | Rabisco | [digiKam](https://www.digikam.org) | [rclip](https://github.com/yurijmikhalevich/rclip) | [Immich](https://immich.app) | [PhotoPrism](https://www.photoprism.app) | [LibrePhotos](https://github.com/LibrePhotos/librephotos) |
|--|:--:|:--:|:--:|:--:|:--:|:--:|
| Draw the outlines you remember | ✓ | ✗ | ✗ | ✗ | ✗ | ✗ |
| Paint the colours where they were | ✓ | ✓ | ✗ | ✗ | One colour | ✗ |
| Describe it in your own words | Any language | Tags | English | Any language | Labels | ✓ |
| Built into the file manager and desktop search | ✓ | ✗ | ✗ | ✗ | ✗ | ✗ |
| Works without a server | ✓ | ✓ | ✓ | ✗ | ✗ | ✗ |
| Where you use it | Desktop | Desktop | Terminal | Browser, phone | Browser | Browser |

*Table 3. Rabisco and similar apps, checked on 15 December 2026. Source: Yogi Nam (2026), from each project's documentation.*

On a standard test where people draw a photo from memory, Rabisco puts the
right photo first 2.6 times as often as a search that only compares meanings
([benchmarks](docs/benchmarks.md)).

The other apps are good too, and each does things Rabisco does not, such as
editing photos or keeping a whole library on a home server for every device.
I recommend trying them yourself to see which suits you best.

## Learn more

- [How it works](docs/architecture.md): components, diagrams and decisions.
- [What it does](docs/requirements.md): requirements and priorities.
- [How well it works](docs/benchmarks.md): accuracy, speed and memory.
- [Contributing](CONTRIBUTING.md): building, tests and translations.

## Credits

Code under the [MIT licence](LICENSE). Encoder: [SigLIP 2](https://huggingface.co/timm/ViT-B-32-SigLIP2-256)
(Google, Apache-2.0). Evaluation: [Sketchy](https://doi.org/10.1145/2897824.2925954)
(Sangkloy et al., 2016). Sketch statistics: [Quick, Draw!](https://quickdraw.withgoogle.com/data)
(Google, CC BY 4.0). Screenshot photos: [Unsplash](https://unsplash.com/license) via Lorem Picsum.
