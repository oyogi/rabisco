"""The Rust engine and the Python comparison must evaluate the same IDs."""

import json
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

from rabisco_ml import sketchy


class SketchyTest(unittest.TestCase):
    def setUp(self) -> None:
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for category in ("zebra", "cat"):
            folder = Path("tx_000000000000") / category
            photos = self.root / "photo" / folder
            drawings = self.root / "sketch" / folder
            for directory_path in (photos, drawings):
                directory_path.mkdir(parents=True)
            for i in range(13):
                (photos / f"{i:02}.jpg").touch()
                for n in (2, 1):
                    (drawings / f"{i:02}-{n}.png").touch()
            (photos / ".hidden.jpg").touch()
            (photos / "00.txt").touch()
            (photos / "00-dir.jpg").mkdir()
            (photos / "00-link.jpg").symlink_to("00.jpg")
            (drawings / "00-0.json").touch()
            (drawings / "00-0.png").mkdir()
            (drawings / "01-0.png").symlink_to("01-1.png")

            # A prefix match for 01 must not claim the sketch of 01-detail.
            (photos / "00.jpg").rename(photos / "01-detail.jpg")
            for n in (1, 2):
                (drawings / f"00-{n}.png").rename(drawings / f"01-detail-{n}.png")
            for name in ("01-note.png", "01-٢.png", "01-.png"):
                (drawings / name).touch()

    def test_hyphens_in_photo_ids_do_not_mix_splits(self) -> None:
        parts = [sketchy.load(self.root, split) for split in ("test", "val", "calibration")]
        for sample in parts:
            for drawing, target in zip(sample.sketches, sample.sketch_photo, strict=True):
                stem, _, number = drawing.stem.rpartition("-")
                self.assertTrue(number.isascii() and number.isdigit())
                self.assertEqual(stem, sample.photos[target].stem)
        all_drawings = [drawing for part in parts for drawing in part.sketches]
        self.assertEqual(len(all_drawings), len(set(all_drawings)))

    def test_disjoint_splits(self) -> None:
        test, val, calibration = [
            sketchy.load(self.root, split, 1) for split in ("test", "val", "calibration")
        ]
        self.assertEqual(test.gallery, [0, 1, 10, 11, 13, 14, 23, 24])
        self.assertEqual(test.sketch_photo, [0, 10, 13, 23])
        self.assertEqual(val.sketch_photo, [1, 11, 14, 24])
        self.assertEqual(calibration.sketch_photo, [2, 12, 15, 25])
        self.assertTrue(all(s.name.endswith("-1.png") for s in test.sketches + val.sketches))
        with self.assertRaises(ValueError):
            sketchy.load(self.root, per_photo=0)

    @unittest.skipUnless(os.getenv("RABISCO_CLI"), "set RABISCO_CLI to the built engine")
    def test_rust_manifests(self) -> None:
        for split in ("test", "val"):
            sample = sketchy.load(self.root, split, 2)
            output = subprocess.check_output(
                [
                    os.environ["RABISCO_CLI"],
                    "bench",
                    "--root",
                    self.root,
                    "--split",
                    split,
                    "--per-photo",
                    "2",
                    "--manifest",
                ]
            )
            manifest = json.loads(output)
            self.assertEqual(manifest["gallery"], [str(sample.photos[i]) for i in sample.gallery])
            pairs = zip(sample.sketches, sample.sketch_photo, strict=True)
            self.assertEqual(
                manifest["queries"], [[str(s), str(sample.photos[i])] for s, i in pairs]
            )
