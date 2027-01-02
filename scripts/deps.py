#!/usr/bin/env python3
"""Put what Breener stands on in deps/, at the commits that deps.toml names.

  scripts/deps.py                    for macOS
  scripts/deps.py --breenix PATH     for Breenix: PATH is a checkout of it, whose libraries BreenGL's
                                     side of Breenix needs

A repository comes from a clone beside this one if there is one, and else from the network.
deps/libs then has a link for each of BreenGL's libraries, as libs/ of Breenix will have, and deps/userland
leads to Wonderland's crates. Cargo takes `..` off a path without looking at links, so the same
manifests serve both systems.

It removes only what it made: links, and only in a folder that has its mark, a file named .breener-deps.
"""
import argparse
from pathlib import Path
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]
DEPS = ROOT / 'deps'
MARK = '.breener-deps'


def git(folder, *arguments):
    return subprocess.run(['git', '-C', folder, *arguments], check=True, stdout=subprocess.PIPE, text=True).stdout.strip()


def own(folder):
    """Make a folder for links, or take one that this script made. Any other is somebody's, and stays as it is."""
    mark = folder / MARK
    if folder.exists() and not mark.is_file() and (not folder.is_dir() or folder != DEPS and any(folder.iterdir())):
        sys.exit(f'deps: {folder} was not made by this script, as it has no {MARK}. Name a folder that is empty or new')
    libs = folder / 'libs'
    there = list(libs.iterdir()) if libs.is_dir() and not libs.is_symlink() else []
    if others := [str(f) for f in there if not f.is_symlink()] or [str(libs)] * (libs.is_symlink() or libs.is_file()):
        sys.exit(f'deps: {others[0]} is none of the links that this script makes. Move it away first')
    folder.mkdir(parents=True, exist_ok=True)
    mark.write_text('scripts/deps.py of Breener made this folder, and removes and makes again the links in it.\n')
    for link in there:
        link.unlink()
    libs.mkdir(exist_ok=True)
    return libs


def clear(folder, part):
    """Take the files of a commit in a part of a clone away, and say so if there are others."""
    for name in git(folder, 'ls-files', '-z', '--', part).split('\0'):
        if name:
            (folder / name).unlink(missing_ok=True)
    for place in sorted((p for p in (folder / part).rglob('*') if p.is_dir()), reverse=True):
        if not any(place.iterdir()):
            place.rmdir()
    if left := next((folder / part).iterdir(), None):
        sys.exit(f'deps: {left} is not a part of what was fetched. Move it away first')
    (folder / part).rmdir()


def fetch(name, pin):
    folder, beside = DEPS / name, ROOT.parent / name
    sources = [str(beside), pin['url']] if beside.is_dir() else [pin['url']]
    if not folder.exists():
        subprocess.run(['git', 'clone', '--quiet', '--no-checkout', sources[0], folder], check=True)
    known = ['git', '-C', folder, 'cat-file', '-e', pin['commit'] + '^{commit}']
    for source in sources:
        if subprocess.run(known, stderr=subprocess.DEVNULL).returncode == 0:
            break
        subprocess.run(['git', '-C', folder, 'fetch', '--quiet', source, pin['commit']])
    try:
        stand_in = folder / 'libs/libbreenix'
        if stand_in.is_symlink():
            stand_in.unlink()
            git(folder, 'checkout-index', '--all', '--quiet')
            git(folder, 'update-index', '-q', '--refresh')
        # A tree that was never checked out has nothing to lose, and looks as if all of it was deleted.
        new = not any(f.name != '.git' for f in folder.iterdir())
        if not new and git(folder, 'status', '--porcelain', '--untracked-files=no'):
            sys.exit(f'deps: {folder} has changes of its own. Commit them where they belong first')
        if git(folder, 'rev-parse', 'HEAD') != pin['commit'] or new:
            git(folder, *(['checkout', '--force'] if new else ['switch']), '--quiet', '--detach', pin['commit'])
    except subprocess.CalledProcessError:
        sys.exit(f"deps: {name} cannot be put at {pin['commit']}, for the reason above")
    return folder


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument('--breenix', type=Path, metavar='PATH')
    parser.add_argument('--into', type=Path, metavar='FOLDER', help='where the links go (deps/)')
    options = parser.parse_args()
    DEPS.mkdir(exist_ok=True)
    pins = tomllib.loads((ROOT / 'deps.toml').read_text())
    breengel, wonderland = (fetch(name, pins[name]) for name in ('breengel', 'wonderland'))
    into = (options.into or DEPS).resolve()
    libs = own(into)
    links = {crate.name: crate for crate in (breengel / 'crates').iterdir() if (crate / 'Cargo.toml').exists()}
    if options.breenix:
        for crate in (options.breenix.resolve() / 'libs').iterdir():
            links.setdefault(crate.name, crate)
        links['system'] = breengel / 'breenix/system'
        # Wonderland reads a file of that library by its path, so its stand-in makes way for the real one.
        clear(wonderland, 'libs/libbreenix')
        stand_in = wonderland / 'libs/libbreenix'
        stand_in.symlink_to(links['libbreenix'])
    # Wonderland has a stand-in for the library of Breenix, for every other system.
    for crate in (wonderland / 'libs').iterdir():
        links.setdefault(crate.name, crate)
    for name, crate in links.items():
        (libs / name).symlink_to(crate)
    for link, target in (('userland', wonderland / 'userland'), ('breengel', breengel)):
        place = into / link
        if place.is_symlink() or not place.exists():
            place.unlink(missing_ok=True)
            place.symlink_to(target)
    print(f'deps: {len(links)} libraries for {"Breenix" if options.breenix else "macOS"}')


if __name__ == '__main__':
    main()
