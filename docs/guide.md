# Using Rabisco

[Install](#install-and-update) · [Search](#find-a-picture) · [GNOME Files](#gnome-files) · [Formats](#picture-formats) · [Privacy](#privacy)

## Install and update

[Download the latest Flatpak for x86-64 Linux](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak).
Open it in GNOME Software and select **Install**. If your computer doesn't
recognise the file, follow the [Flatpak setup instructions](https://flathub.org/setup)
for your distribution.

For a terminal installation, run this in the download folder.

```sh
flatpak install --user ./rabisco.flatpak
```

For updates, open the new bundle from [Releases](https://github.com/oyogi/rabisco/releases).
Each release includes a [SHA-256 checksum](https://github.com/oyogi/rabisco/releases/latest/download/rabisco.flatpak.sha256).

## Find a picture

Rabisco first scans **Pictures**. For another collection, open **Preferences → Folders**
and select **+**. A large folder can take a while on the first scan. To look
in just one folder, use **Where to Search** in the top left.

- **Sketch.** Use the pen for outlines and the brush for colours. The eraser
  removes whole strokes. Leave the parts you can't remember blank.
- **Describe.** Type a few words in your language. Try “a dog on the beach”.
  You can add words to a drawing or photo, too. A description holds up to 500
  characters.
- **Start with a picture.** Drop it into the window, paste a screenshot or
  press <kbd>Ctrl</kbd>+<kbd>O</kbd>. The percentages compare each result with
  the original. Adding text switches to a combined ranking without percentages.

![A laptop photo alongside pictures of similar desks, each with a similarity percentage.](../data/screenshots/similar.png)

*Figure 1. Searching with a photo. Source: Yogi Nam (2026).*

Click a result to open it. Right-click for **Show in Files**, **Copy** or
**Find Similar**. You can also drag a result into another app.

Missing a recent photo? Check the selected folder and choose
**Preferences → Index → Update Now**. Rabisco skips hidden files and folders,
camera RAW and SVG.

## Shortcuts

| Action | Shortcut |
|---|---|
| Pen, brush, eraser | <kbd>P</kbd>, <kbd>B</kbd>, <kbd>E</kbd> |
| Type a description | <kbd>Ctrl</kbd>+<kbd>F</kbd> |
| Open or paste a picture | <kbd>Ctrl</kbd>+<kbd>O</kbd> or <kbd>Ctrl</kbd>+<kbd>V</kbd> |
| Undo or redo | <kbd>Ctrl</kbd>+<kbd>Z</kbd> or <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Z</kbd> |
| Clear the paper | <kbd>Ctrl</kbd>+<kbd>Delete</kbd> |
| All shortcuts | <kbd>Ctrl</kbd>+<kbd>?</kbd> |

*Table 1. Keyboard shortcuts. Source: Codex (2026).*

## Activities

Press <kbd>Super</kbd> and type at least three characters. If Rabisco's
results are missing, enable it or move it up in **Settings → Search**.

## GNOME Files

| Distribution | Install the optional Python extension support |
|---|---|
| Fedora | `sudo dnf install nautilus-python` |
| Ubuntu or Debian | `sudo apt install python3-nautilus` |
| Arch | `sudo pacman -S python-nautilus` |

*Table 2. Installing nautilus-python. Source: Yogi Nam (2026).*

1. Install the package for your system. **Preferences → GNOME Files** also
   shows the command on supported distributions.
2. Enable **Right-Click Menu Items**, then log out and back in once.
3. Right-click a picture in Files and choose **Find Similar Pictures**, or
   right-click a folder and choose **Search by Sketch…**.

The switch appears only when Rabisco can write to the Files extensions
folder. Turn it off before uninstalling Rabisco to remove the extension from
`~/.local/share/nautilus-python/extensions`.

## Picture formats

| Format | Extensions |
|---|---|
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

*Table 3. Picture formats Rabisco reads. Source: Yogi Nam (2026).*

Animated pictures are indexed as still images. The Flatpak uses GNOME's image
loaders for HEIF, AVIF, JPEG XL, OpenEXR, QOI and XPM. The standalone Rust
command-line tool needs desktop thumbnails for those formats.

Rabisco skips pictures above 200 megapixels, pictures that need more than
600 MB of memory to open and rare variants such as G3 fax TIFF.

## Privacy

The Flatpak has no network access. It reads Pictures and the desktop thumbnail
cache. It can also read folders you grant it access to.

The window and Activities search your selected folders by default. A folder
opened for a single search can stay in the index, and so do the pictures of an
unplugged drive until you remove its folder. The [command line](architecture.md#command-line)
and [MCP](architecture.md#agents) search the entire index by default. An agent
you connect receives file paths and scores. Check its privacy settings first.

The index contains file paths, inode numbers, sizes, modification and change
times, dimensions and visual descriptors. The first refresh after upgrading
from 0.9.1 processes the pictures again. If you run both versions, use
separate cache directories. To rebuild the index, close Rabisco, delete
`~/.var/app/io.github.oyogi.Rabisco/cache/rabisco/index.rbx` and reopen the app.

## Credits

Rabisco's code uses the [MIT licence](../LICENSE). The [SigLIP 2 model](https://huggingface.co/timm/ViT-B-32-SigLIP2-256)
comes from Google under [Apache 2.0](../LICENSES/Apache-2.0.txt). Evaluation uses
[Sketchy](https://faculty.cc.gatech.edu/~hays/tmp/sketchy-database.pdf) (Sangkloy et al., 2016).
Sketch statistics come from Google's [Quick, Draw!](https://quickdraw.withgoogle.com/data)
(CC BY 4.0). Screenshot photos come from [Unsplash](https://unsplash.com/license)
via Lorem Picsum.

[Back to Rabisco](../README.md) · [Command line](architecture.md#command-line) · [Technical overview](architecture.md)
