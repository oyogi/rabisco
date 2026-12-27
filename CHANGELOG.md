# Changelog

## [0.9.1](https://github.com/oyogi/rabisco/releases/tag/v0.9.1) (2026-12-27)

### Fixes

* Keep results whose file names are not UTF-8 (`cli`)
* Store screenshots use GNOME's defaults and follow each release (`data`)
* Translate the 0.9.0 notes into Brazilian Portuguese (`data`)
* Read only the start of a very long description (`model`)
* Limit the memory of a picture and read CMYK photos in colour (`library`)
* Keep the pictures of an unplugged drive and write the index less (`library`)
* Search linked folders, survive closed pipes and rest when idle (`cli`)
* Keep progress, results and finished work while indexing (`gnome`)
* Detect subsecond edits and retain version 1 indexes (`library`)
* Reject overlapping index sections and unordered picture IDs (`core`)
* Validate embedding shapes and batch counts before using encoder output (`model`)
* Preserve unscanned rows and follow index replacements (`library`)
* Revalidate Activities results after renames and external refreshes (`gnome`)
* Validate missing MCP arguments and lock stdin in the reader thread (`cli`)
* Verify benchmark samples and time the interactive query path (`cli`)
* Separate encoder selection from test queries and verify split parity (`ml`)
* Keep the previous index during encoder changes and reject stale matches (`library`)
* Preserve folder names that cannot be stored as UTF-8 (`gnome`)
* Invalidate edited images and publish complete embedding caches (`ml`)
* Exclude unavailable pictures before normalising search scores (`library`)
* Verify cached images and preserve readable originals during migration (`library`)
* Retain folder bytes in the scope menu and validate Shell icons (`gnome`)
* Ignore empty descriptions and disable zero-weight search cues (`cli`)
* Match each numbered drawing to one complete photo id (`ml`)
* Distinguish legacy timestamp upgrades from photo edits (`library`)
* Skip disabled pictures and sketches before opening files (`cli`)
* Accept exact local file URIs from MCP results in follow-up searches (`cli`)
* Show 100% for the indexed example even in a one-photo folder (`library`)

### Performance

* Shrink large pictures row by row (`core`)

### Documentation

* Simplify the README and illustrate how Rabisco finds photos
* Describe accessibility and its limits
* Describe the new limits and measure indexing again
* Keep one AGENTS.md for every AI tool
* Clarify index refresh rules and retire the old latency comparison
* Explain candidate checks and exact Sketchy pairing

## [0.9.0](https://github.com/oyogi/rabisco/releases/tag/v0.9.0) (2026-12-18)

### Features

* Read APNG, ICO, TGA, DDS, Netpbm, HDR, OpenEXR, QOI and XPM (`library`)

### Fixes

* Keep searches within selected folders and queue changes during indexing (`gnome`)
* Offer local supported files and respect extension permissions (`nautilus`)
* Ship translations and the model licence in verified standalone bundles (`build`)
* Fit the search controls in a 360 × 560 window (`gnome`)

### Performance

* Trim 45.6 MB of unreachable token rows from the installed model (`model`)
* Reuse the last picture and text while refining a search (`model`)
* Skip unchanged index writes and coordinate concurrent updates (`library`)
* Keep drawing responsive and search only the latest input (`gnome`)

### Documentation

* Explain search privacy and testing standalone downloads

## [0.8.1](https://github.com/oyogi/rabisco/releases/tag/v0.8.1) (2026-12-15)

### Features

* **gnome:** offer to add a folder when there are no pictures
* **library:** forget the pictures of a folder taken off the list

### Fixes

* **gnome:** a folder taken off the list leaves the results
* **gnome:** the palette opens over the paper and closes once a colour is picked
* **gnome:** undo, redo and Ctrl+Delete edit the description while typing it
* **gnome:** one dialog at a time
* **gnome:** About shows what was changed in the model
* **data:** the store page lists the picture formats, and GNOME Files offers Rabisco for JPEG XL

### Documentation

* the picture formats Rabisco reads, with their extensions
* charts anyone can read, in the benchmarks and the requirements
* the comparison with other apps is dated and recommends trying them
* install from the release bundle
* the reference set behind the quantisation table, and diagram labels without semicolons

## [0.8.0](https://github.com/oyogi/rabisco/releases/tag/v0.8.0) (2026-12-15)

### Features

* **gnome:** more colours in a popover instead of the colour dialog
* **gnome:** switches for the GNOME Files menu items

### Performance

* **model:** a 6-bit token table, 38 MB smaller, with the same text search

### Fixes

* **data:** follow Flathub's metainfo guidelines

### Documentation

* a comparison with five other apps, and plainer wording

### Other

* **build:** one Flatpak manifest that installs every module's licence
* **build:** ruff and type annotations for all Python tooling

## [0.7.0](https://github.com/oyogi/rabisco/releases/tag/v0.7.0) (2026-12-15)

### Features

* **gnome:** any brush colour, through GNOME's colour chooser
* **gnome:** the GNOME Files items show their state with an icon, and the command that installs nautilus-python, ready to copy
* **gnome:** returning to the window after five minutes picks up new pictures
* **library:** HEIC, AVIF and JPEG XL are read through GNOME's image loaders when there is no thumbnail yet
* one `rabisco` binary for the window and the command line: `rabisco search`, `rabisco index`, `rabisco mcp`

### Performance

* large pictures are decoded on a shared memory budget: 2.8 GB down to 674 MB peak on 48 pictures of 12 to 24 MP
* indexing runs at low priority, and the runtime's idle threads sleep instead of spinning

### Other

* **i18n:** only translations by native speakers ship: English and Brazilian Portuguese
* **build:** compile-only tools leave the Flatpak (−13 MB)
* **ci:** least-privilege workflow permissions

## [0.6.0](https://github.com/oyogi/rabisco/releases/tag/v0.6.0) (2026-12-15)

### Features

* **gnome:** add the GNOME Files menu items from Preferences or the tour, and see whether they work
* **nautilus:** the extension is now Python (nautilus-python), written to the user's data folder by the app
* **data:** found by "image search", "find images" and similar words, in eleven languages
* **build:** releases attach a Flatpak bundle, and RPMs are no longer published

### Documentation

* diagrams in black and white with straight lines, and a README ordered as install, use, then details

## [0.5.1](https://github.com/oyogi/rabisco/releases/tag/v0.5.1) (2026-12-14)

### Fixes

* **library:** an indexed picture is its own 100%, even after the desktop makes a newer thumbnail

## [0.5.0](https://github.com/oyogi/rabisco/releases/tag/v0.5.0) (2026-12-14)

### Features

* **i18n:** translate into ten more languages: Spanish, French, German, Italian, Chinese, Japanese, Russian, Korean, Polish and Turkish
* **cli:** let AI agents search pictures over the Model Context Protocol (`rabisco-cli mcp`)
* **cli:** benchmark text queries in five languages

### Fixes

* **model:** split words at punctuation instead of gluing them, so "água-viva" finds jellyfish

## [0.4.0](https://github.com/oyogi/rabisco/releases/tag/v0.4.0) (2026-12-14)

### Features

* **nautilus:** lend folders to a Flatpak'ed app through the document portal
* **gnome:** show where folders shared by the document portal really are
* **build:** ship the GNOME Files extension as `rabisco-nautilus`, for the RPM or the Flatpak

## [0.3.0](https://github.com/oyogi/rabisco/releases/tag/v0.3.0) (2026-12-14)

### Features

* **gnome:** choose the paper: follow the style (dark paper in dark mode), light or dark
* **gnome:** searches from a picture leave out pictures no closer to it than an average one
* **build:** Flatpak manifest for Flathub, with ONNX Runtime built from source

### Fixes

* **gnome:** no blinking caret on the About dialog's legal page
* **library:** find desktop thumbnails and the Pictures folder from inside a Flatpak sandbox

### Documentation

* diagrams drawn in draw.io, captions on every table and figure, decisions folded into the architecture

## [0.2.0](https://github.com/oyogi/rabisco/releases/tag/v0.2.0) (2026-12-14)

### Features

* **core:** score results against a reference picture
* **library:** report how similar each result is to the example picture
* **gnome:** search with a picture from the app (open, drop or paste it) and show how similar each result is
* **gnome:** getting started tour
* **data:** new icon
* **i18n:** Brazilian Portuguese for the new screens

### Fixes

* **model:** bind ONNX Runtime before the first tensor, so the runtime package alone is enough
* **gnome:** the paper stays paper in dark mode, white strokes show, and the toolbar fits narrow paper
* **gnome:** every control has a screen reader name, and result menus open from the keyboard and by touch
* **nautilus:** bring an open window to the front, one picture at a time

## [0.1.0](https://github.com/oyogi/rabisco/releases/tag/v0.1.0) (2026-12-14)

### Features

* **core:** shape, colour and semantic descriptors with z-score fusion
* **core:** single-file, memory-mapped, versioned index
* **model:** SigLIP 2 encoders on ONNX Runtime with 8-bit weights and a memory-mapped Gemma tokenizer
* **library:** incremental indexing that reuses desktop thumbnails and decodes JPEGs in the IDCT
* **cli:** `index`, `search` and the Sketchy `bench`
* **gnome:** sketch canvas with live results, folder scope, find similar, Activities search provider
* **nautilus:** *Find Similar Pictures* and *Search by Sketch…* in GNOME Files
* **i18n:** Brazilian Portuguese translation
