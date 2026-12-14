# Changelog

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
