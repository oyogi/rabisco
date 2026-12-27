"""Cache checks using a stand-in for the encoder. No weights are downloaded."""

import os
import tempfile
import unittest
from importlib.util import find_spec
from pathlib import Path
from unittest.mock import patch


@unittest.skipUnless(find_spec("torch"), "run in the ml environment")
class EmbeddingsTest(unittest.TestCase):
    def test_same_name_and_size_with_a_new_timestamp_requires_reencoding(self) -> None:
        import numpy as np

        from rabisco_ml import zoo

        with tempfile.TemporaryDirectory() as temp, patch.object(zoo, "load") as load:
            root = Path(temp)
            photo = root / "photo.jpg"
            photo.write_bytes(b"photo1")
            start = 1_700_000_000_000_000_000
            os.utime(photo, ns=(start, start))
            encode = load.return_value.embed
            encode.side_effect = [np.array([[1.0, 0.0]]), np.array([[0.0, 1.0]])]
            with patch.object(zoo, "CACHE", root):
                a = zoo.cached_embeddings("demo", [photo])
                np.testing.assert_array_equal(a, zoo.cached_embeddings("demo", [photo]))
                encode.assert_called_once()
                photo.write_bytes(b"photo2")
                os.utime(photo, ns=(start, start + 100_000_000))
                b = zoo.cached_embeddings("demo", [photo])
                self.assertEqual(encode.call_count, 2)
                self.assertFalse(np.array_equal(a, b))
                photo.unlink()
                with self.assertRaises(FileNotFoundError):
                    zoo.cached_embeddings("demo", [photo])

    def test_recovers_from_partial_or_inconsistent_cache_files(self) -> None:
        import numpy as np

        from rabisco_ml import zoo

        with tempfile.TemporaryDirectory() as temp, patch.object(zoo, "load") as load:
            root = Path(temp)
            photo = root / "photo.jpg"
            photo.touch()
            encode = load.return_value.embed
            encode.return_value = np.array([[1.0, 0.0]])
            with patch.object(zoo, "CACHE", root):
                expected = zoo.cached_embeddings("demo", [photo])
                cache = next(root.rglob("*.npy"))
                cache.write_bytes(b"incomplete")
                np.testing.assert_array_equal(zoo.cached_embeddings("demo", [photo]), expected)
                np.save(cache, np.zeros((2, 2)))
                np.testing.assert_array_equal(zoo.cached_embeddings("demo", [photo]), expected)
                self.assertEqual(encode.call_count, 3)
