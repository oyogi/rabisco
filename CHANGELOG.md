# Changelog

## [0.6.0](https://github.com/oyogi/rabisco/releases/tag/v0.6.0) (2026-12-15)

### Features

* **gnome:** add the GNOME Files menu items from Preferences or the tour, and see whether they work
* **nautilus:** the extension is now Python (nautilus-python), written to the user's data folder by the app
* **data:** found by "image search", "find images" and similar words, in eleven languages
* **build:** releases attach a Flatpak bundle; RPMs are no longer published

### Documentation

* diagrams in black and white with straight lines; README ordered as install, use, then details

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
* **gnome:** every control has a screen reader name; result menus open from the keyboard and by touch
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
