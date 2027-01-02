#!/usr/bin/env python3
"""Lay Breener beside Safari and Chrome, and write a report: docs/compare.md.

  scripts/compare.py                     all pages, times, and memory, in the virtual machine
  scripts/compare.py PAGE...             only how these pages look, in some seconds
  scripts/compare.py --set-up            make the virtual machine ready again, after it was put back to its clean state
  scripts/compare.py --here              on this Mac. It opens windows, and wants Safari closed

  --saved DIR     saved pages, a folder for each (or BREENER_SAVED)
  --own DIR       other pages of our own
  --out DIR       where the report goes (target/compare)
  --keep          put the figures in docs/compare, for the runs to come
  --built DIR     take breener-compare and Breener.app from there, and build nothing
  --machine NAME  the command that leads the virtual machine (mac-vm)
  --chrome APP    the Chrome to take (/Applications/Google Chrome.app). Only the application is used, and never a profile

Everything else goes to breener-compare, whose --help says more. The command of the virtual machine has
`put FILE...`, which copies into the folder where its commands start, and `run [--root] [--limit SECONDS] -- COMMAND`.
"""
import datetime
import hashlib
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import sys
import tarfile

ROOT = Path(__file__).resolve().parents[1]
# Where it works in the virtual machine, as the one who has its screen.
BASE = '/Users/Shared/breener-compare'
LONGEST = 3 * 3600


def call(*command, **more):
    return subprocess.run([str(c) for c in command], check=True, **more)


def copy(source, to):
    """A copy that takes no room where the disk can do that."""
    call('/bin/cp', '-cR', source, to)


class Machine:
    def __init__(self, name):
        self.name = name

    def root(self, script, **more):
        return call(self.name, 'run', '--root', '--limit', LONGEST, '--', 'sh', '-c', script, **more)

    def put(self, files, stage):
        """Bring files to BASE, in the place of those of the same names."""
        folder = stage / 'breener-compare'
        shutil.rmtree(folder, ignore_errors=True)
        folder.mkdir(parents=True)
        for f in files:
            copy(f, folder)
        call(self.name, 'put', folder, stdout=subprocess.DEVNULL)
        names = ' '.join(shlex.quote(Path(f).name) for f in files)
        self.root(f'''set -e; U=$(stat -f %Su /dev/console); mkdir -p {BASE}; chown "$U" {BASE}
            for f in {names}; do rm -rf "{BASE}/$f"; cp -cR "breener-compare/$f" {BASE}/; chown -R "$U" "{BASE}/$f"; done
            rm -rf breener-compare''')
        shutil.rmtree(folder)

    def set_up(self, chrome, stage):
        """Chrome, Safari's remote automation, and the right to empty the system's memory of files."""
        print('compare: setting the virtual machine up')
        app = stage / 'Chrome.app'
        shutil.rmtree(app, ignore_errors=True)
        stage.mkdir(exist_ok=True)
        copy(chrome, app)
        # Updates leave older versions in the application.
        versions = app / 'Contents/Frameworks/Google Chrome Framework.framework/Versions'
        now = os.readlink(versions / 'Current')
        for v in versions.iterdir():
            if v.name not in ('Current', now):
                shutil.rmtree(v)
        self.root(f'rm -rf {BASE}/Chrome.app')
        self.put([app], stage)
        shutil.rmtree(app)
        self.root(f'''set -e; U=$(stat -f %Su /dev/console); xattr -dr com.apple.quarantine {BASE}/Chrome.app 2>/dev/null || true
            safaridriver --enable
            echo "$U ALL=(root) NOPASSWD: /usr/sbin/purge" > /etc/sudoers.d/breener-compare; chmod 440 /etc/sudoers.d/breener-compare
            touch {BASE}/ready''')

    def ready(self):
        return subprocess.run([self.name, 'run', '--root', '--', 'test', '-e', f'{BASE}/ready']).returncode == 0

    def run(self, command):
        """As the one who has the screen, in their session, for a window needs that."""
        inner = f'cd {BASE} && {shlex.join(command)}'
        return subprocess.run([self.name, 'run', '--root', '--limit', str(LONGEST), '--', 'sh', '-c',
                               f'N=$(stat -f %Su /dev/console); U=$(id -u "$N"); exec launchctl asuser "$U" sudo -u "$N" -H sh -c {shlex.quote(inner)}']).returncode

    def get(self, folder, to):
        with subprocess.Popen([self.name, 'run', '--root', '--', 'tar', 'cf', '-', '--exclude', './scratch', '-C', f'{BASE}/{folder}', '.'], stdout=subprocess.PIPE) as p:
            with tarfile.open(fileobj=p.stdout, mode='r|') as t:
                t.extractall(to, filter='data')


def build(built):
    call('python3', ROOT / 'scripts/deps.py')
    call('cargo', 'build', '--release', '-p', 'breener-compare', cwd=ROOT)
    call(ROOT / 'scripts/app.sh', built, stdout=subprocess.DEVNULL)
    tool = built / 'breener-compare'
    tool.unlink(missing_ok=True)
    shutil.copy2(ROOT / 'target/release/breener-compare', tool)
    call('strip', tool, stderr=subprocess.DEVNULL)
    call('codesign', '-s', '-', '-f', tool, stderr=subprocess.DEVNULL)


def commit():
    def git(*a):
        return subprocess.run(['git', '-C', ROOT, *a], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True).stdout.strip()
    return (git('rev-parse', '--short=10', 'HEAD') or 'unknown') + ('+' if git('status', '--porcelain', '--', 'crates', 'deps.toml') else '')


def stamp(folder):
    """What is in a folder, so that it is copied only when that changed."""
    h = hashlib.sha256()
    for f in sorted(folder.rglob('*')):
        s = f.stat()
        h.update(f'{f.relative_to(folder)} {s.st_size} {s.st_mtime_ns}\n'.encode())
    return h.hexdigest()[:16]


def main():
    own = {'--saved': os.environ.get('BREENER_SAVED'), '--out': None, '--built': None, '--machine': 'mac-vm', '--chrome': '/Applications/Google Chrome.app', '--last': None, '--own': None}
    here = keep = again = False
    rest, some, words = [], False, iter(sys.argv[1:])
    for w in words:
        if w in ('-h', '--help'):
            return print(__doc__)
        if w in own:
            own[w] = next(words, None)
        elif w == '--here':
            here = True
        elif w == '--keep':
            keep = True
        elif w == '--set-up':
            again = True
        elif w.startswith('-'):
            rest += [w] if w in ('--cold', '--list', '--raw') else [w, next(words, '')]
        else:
            some = True
            rest.append(w)
    whole = not some and '--parts' not in rest
    out = Path(own['--out'] or ROOT / 'target/compare').absolute()
    out.mkdir(parents=True, exist_ok=True)
    built = Path(own['--built'] or ROOT / 'target/compare-built').absolute()
    if not own['--built']:
        built.mkdir(parents=True, exist_ok=True)
        build(built)
    kept = ROOT / 'docs/compare'
    last = own['--last'] or next(iter(sorted(kept.glob('*.json'), reverse=True)), None)
    saved = Path(own['--saved']).absolute() if own['--saved'] else None
    pages = Path(own['--own']).absolute() if own['--own'] else ROOT / 'crates/compare/pages'
    name = commit()

    def options(base, chrome):
        o = ['--breener', f'{base}/Breener.app', '--chrome', chrome, '--commit', name]
        return o + rest

    if here:
        # Without a page or a part. Safari would start with its own windows and history, so the starts are left out.
        more = ['--parts', 'looks,times,tabs'] if whole else []
        more += ['--last', str(last)] if last else []
        more += ['--saved', str(saved)] if saved else []
        command = [str(built / 'breener-compare'), *options(built, own['--chrome']), '--own', str(pages), '--out', str(out), *more]
        code = subprocess.run(command).returncode
    else:
        m, stage = Machine(own['--machine']), out / 'stage'
        if again or not m.ready():
            m.set_up(own['--chrome'], stage)
        own_pages = stage / 'own'
        shutil.rmtree(own_pages, ignore_errors=True)
        stage.mkdir(exist_ok=True)
        copy(pages, own_pages)
        files, more = [built / 'breener-compare', built / 'Breener.app', own_pages], ['--own', 'own', '--out', 'out']
        if last:
            shutil.copy(last, stage / 'last.json')
            files.append(stage / 'last.json')
            more += ['--last', 'last.json']
        if saved:
            there = f'saved-{stamp(saved)}'
            more += ['--saved', there]
            if subprocess.run([m.name, 'run', '--root', '--', 'test', '-e', f'{BASE}/{there}']).returncode != 0:
                m.root(f'rm -rf {BASE}/saved-*')
                shutil.rmtree(stage / there, ignore_errors=True)
                copy(saved, stage / there)
                files.append(stage / there)
        m.put(files, stage)
        shutil.rmtree(stage)
        if whole:
            more.append('--cold')
        m.root(f'rm -rf {BASE}/out; mkdir {BASE}/out; chown "$(stat -f %Su /dev/console)" {BASE}/out')
        code = m.run(['./breener-compare', *options('.', 'Chrome.app'), *more])
        # What it wrote before it failed is there as well.
        m.get('out', out)
    if code != 0:
        sys.exit(code)
    if keep:
        kept.mkdir(exist_ok=True)
        shutil.copy(out / 'figures.json', kept / f'{datetime.date.today()}-{name}.json')
    print(f'compare: the report is {out / "report.html"}')


if __name__ == '__main__':
    main()
