#!/usr/bin/env python3
"""The one way in which pulsar writes a file where others can write too (pulsar_core/files.py)."""
import os
import sys
import tempfile
import unittest
from pathlib import Path

import away  # noqa: F401  (first: it moves the tests away from this computer)

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from pulsar_core import files  # noqa: E402


class Files(unittest.TestCase):
    def setUp(self):
        holder = tempfile.TemporaryDirectory()
        self.addCleanup(holder.cleanup)
        self.here, self.outside = Path(holder.name) / "repo", Path(holder.name) / "outside"
        self.here.mkdir()
        self.outside.write_text("mine")

    def test_a_link_is_replaced_and_not_followed(self):
        (self.here / "a").symlink_to(self.outside)
        files.write_whole(self.here / "a", "new")
        self.assertEqual((self.outside.read_text(), (self.here / "a").read_text(), (self.here / "a").is_symlink()), ("mine", "new", False))

    def test_in_a_checkout_a_link_on_the_way_is_an_error(self):
        (self.here / "a").symlink_to(self.outside)
        (self.here / "up").symlink_to(self.here.parent)
        for name in ("a", "up/outside", "up/new"):
            with self.subTest(name), self.assertRaises(files.Linked):
                files.write_whole(self.here / name, "new", inside=self.here)
        self.assertEqual((self.outside.read_text(), (self.here.parent / "new").exists()), ("mine", False))

    def test_the_mode(self):
        path, before = self.here / "deep/a", os.umask(0o022)
        self.addCleanup(os.umask, before)
        for given, there in ((None, 0o644), (0o755, 0o755), (None, 0o755), (0o600, 0o600)):  # none given: as it was
            files.write_whole(path, b"x", given)
            self.assertEqual(path.stat().st_mode & 0o777, there)

    def test_a_write_that_fails_leaves_the_old_file_and_nothing_else(self):
        (self.here / "a").write_text("old")
        with self.assertRaises(UnicodeEncodeError):
            files.write_whole(self.here / "a", "\ud800")
        self.assertEqual([(p.name, p.read_text()) for p in self.here.iterdir()], [("a", "old")])

    def test_a_new_folder_takes_the_place_of_a_link_and_leaves_what_it_led_to(self):
        there = self.here.parent / "there"
        there.mkdir()
        (there / "x").write_text("mine")
        (self.here / "notes").symlink_to(there)
        files.new_folder(self.here / "notes")
        self.assertEqual((list((self.here / "notes").iterdir()), (there / "x").read_text()), ([], "mine"))


if __name__ == "__main__":
    unittest.main()
