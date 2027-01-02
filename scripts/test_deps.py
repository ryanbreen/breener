#!/usr/bin/env python3
"""The rule of deps.py: it removes only what it made. Run it with python3 scripts/test_deps.py."""
import contextlib
import io
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import deps


class Removes(unittest.TestCase):
    def setUp(self):
        self.folder = tempfile.TemporaryDirectory()
        self.addCleanup(self.folder.cleanup)
        self.here = Path(self.folder.name).resolve()
        for crate in ('breengel/crates/libgfx', 'wonderland/libs/libvt'):
            (self.here / crate).mkdir(parents=True)
            (self.here / crate / 'Cargo.toml').touch()
        was = deps.fetch
        deps.fetch = lambda name, _: self.here / name
        self.addCleanup(setattr, deps, 'fetch', was)

    def into(self, folder):
        """Run it as from the command line, and give back what it said at the end, if it refused."""
        was, sys.argv = sys.argv, ['deps.py', '--into', str(folder)]
        try:
            with contextlib.redirect_stdout(io.StringIO()):
                deps.main()
        except SystemExit as e:
            return str(e.code)
        finally:
            sys.argv = was

    def test_a_folder_of_somebody_else_stays(self):
        other = self.here / 'project'
        (other / 'libs/work').mkdir(parents=True)
        (other / 'libs/work/only-copy.txt').write_text('mine')
        self.assertIn('was not made by this script', self.into(other) or 'it went on')
        self.assertEqual((other / 'libs/work/only-copy.txt').read_text(), 'mine')
        self.assertEqual([f.name for f in other.iterdir()], ['libs'])

    def test_its_own_folder_is_made_again(self):
        own = self.here / 'new/place'
        self.assertIsNone(self.into(own))
        (own / 'libs/old').symlink_to(self.here)
        self.assertIsNone(self.into(own))
        self.assertEqual(sorted(f.name for f in (own / 'libs').iterdir()), ['libgfx', 'libvt'])

    def test_a_file_among_the_links_stays(self):
        own = self.here / 'own'
        self.assertIsNone(self.into(own))
        (own / 'libs/notes.txt').write_text('mine')
        self.assertIn('notes.txt', self.into(own) or 'it went on')
        self.assertTrue((own / 'libs/libvt').is_symlink() and (own / 'libs/notes.txt').exists())

    def test_only_files_of_the_commit_make_way(self):
        clone = self.here / 'clone'
        (clone / 'libs/stand/src').mkdir(parents=True)
        (clone / 'libs/stand/src/a.rs').touch()
        for command in (['init', '-q'], ['add', '.']):
            subprocess.run(['git', '-C', clone, *command], check=True)
        (clone / 'libs/stand/mine.txt').touch()
        with self.assertRaises(SystemExit):
            deps.clear(clone, 'libs/stand')
        self.assertTrue((clone / 'libs/stand/mine.txt').exists())
        (clone / 'libs/stand/mine.txt').unlink()
        deps.clear(clone, 'libs/stand')
        self.assertFalse((clone / 'libs/stand').exists())


if __name__ == '__main__':
    unittest.main()
