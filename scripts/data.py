#!/usr/bin/env python3
"""Make the tables that come from standards: scripts/data.py FOLDER, which holds the files that docs/origin.md names."""
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]


def ranges(path, default=None):
    """(first, last, value) of each line of a file of the Unicode Character Database."""
    out = []
    for line in path.read_text(encoding='utf-8').splitlines():
        fields = [f.strip() for f in line.split('#')[0].split(';')]
        if len(fields) >= 2 and fields[0]:
            first, _, last = fields[0].partition('..')
            out.append((int(first, 16), int(last or first, 16), fields[1]))
    return out


def merged(rows):
    out = []
    for first, last, value in sorted(rows):
        if out and out[-1][1] + 1 == first and out[-1][2] == value:
            out[-1][1] = last
        else:
            out.append([first, last, value])
    return out


def entities(data):
    table = json.loads((data / 'entities.json').read_text())
    lines = [f"{name[1:]} {' '.join(f'{c:x}' for c in entry['codepoints'])}" for name, entry in sorted(table.items())]
    (ROOT / 'crates/html/src/entities.txt').write_text('\n'.join(lines) + '\n')


def encodings(data):
    labels, wanted = [], {}
    for group in json.loads((data / 'encodings.json').read_text()):
        for encoding in group['encodings']:
            for label in encoding['labels']:
                labels.append(f"{label}\t{encoding['name']}")
    (ROOT / 'crates/html/src/labels.txt').write_text('\n'.join(labels) + '\n')
    indexes = json.loads((data / 'indexes.json').read_text())
    lines = []
    for name, index in indexes.items():
        if name == 'gb18030-ranges':
            lines.append(name + '\t' + ' '.join(f'{pointer:x}:{point:x}' for pointer, point in index))
        elif name != 'iso-2022-jp-katakana':
            lines.append(name + '\t' + ''.join('\uffff' if c is None else chr(c) for c in index))
    (ROOT / 'crates/html/src/indexes.txt').write_text('\n'.join(line.replace('\n', '') for line in lines) + '\n', encoding='utf-8')


def colors(data):
    """The names of CSS Color 4, each with its number."""
    found = {}
    for name, number in re.findall(r'id="valdef-color-(\w+)".{0,600}?#([0-9a-fA-F]{6})', (data / 'color4.html').read_text(), re.S):
        found.setdefault(name.lower(), number.lower())
    (ROOT / 'crates/css/src/colors.txt').write_text(''.join(f'{n} {v}\n' for n, v in sorted(found.items())))


def table(name, kind, rows):
    body = ', '.join(f"(0x{first:x}, 0x{last:x}, {value})" for first, last, value in rows)
    return f'#[rustfmt::skip]\npub static {name}: &[(u32, u32, {kind})] = &[{body}];\n'


def text(data):
    out = ['//! Made by scripts/data.py from the Unicode Character Database 18.0. Do not edit.\n'
           'use crate::bidi::Class as B;\nuse crate::breaks::Class as L;\nuse crate::arabic::Joining as J;\n']
    general = {}
    first_of = None
    marks, letters, points = [], [], []
    for line in (data / 'UnicodeData.txt').read_text().splitlines():
        fields = line.split(';')
        code, name, kind = int(fields[0], 16), fields[1], fields[2]
        if name.endswith(', First>'):
            first_of = code
            continue
        start, first_of = (first_of if name.endswith(', Last>') else code), None
        if kind in ('Mn', 'Me', 'Mc'):
            marks.append((start, code, 'true' if kind != 'Mc' else 'false'))
        if kind[0] in 'LN':
            letters.append((start, code, '()'))
        if kind in ('Ps', 'Pe', 'Pi', 'Pf', 'Po'):
            points.append((start, code, '()'))
        general[code] = (kind, fields)
    out.append('/// Marks, and whether they take no room.\n' + table('MARKS', 'bool', merged(marks)))
    out.append('/// Letters and numbers.\n' + table('WORDS', '()', merged(letters)))
    out.append('/// Brackets, quotes, and what else stands beside a first letter.\n' + table('POINTS', '()', merged(points)))
    bidi = [(a, b, 'B::' + v) for a, b, v in ranges(data / 'DerivedBidiClass.txt')]
    out.append(table('BIDI', 'B', merged(bidi)))
    lb = [(a, b, 'L::' + v) for a, b, v in ranges(data / 'LineBreak.txt')]
    out.append(table('BREAKS', 'L', merged(lb)))
    wide = [(a, b, '()') for a, b, v in ranges(data / 'EastAsianWidth.txt') if v in 'FWH']
    out.append(table('EAST_ASIAN', '()', merged(wide)))
    pictures = [(a, b, '()') for a, b, v in ranges(data / 'emoji-data.txt') if v == 'Extended_Pictographic']
    unassigned = []
    for a, b, _ in merged(pictures):
        for c in range(a, b + 1):
            if c not in general:
                unassigned.append((c, c, '()'))
    out.append('/// Pictures that are not assigned yet.\n' + table('FUTURE_PICTURES', '()', merged(unassigned)))
    mirrored = [(int(f[0], 16), int(f[1], 16)) for line in (data / 'BidiMirroring.txt').read_text().splitlines()
                if (f := [x.strip() for x in line.split('#')[0].split(';')]) and len(f) == 2]
    out.append('#[rustfmt::skip]\npub static MIRRORED: &[(u32, u32)] = &[' + ', '.join(f'(0x{a:x}, 0x{b:x})' for a, b in mirrored) + '];\n')
    brackets = [(int(f[0], 16), int(f[1], 16), f[2]) for line in (data / 'BidiBrackets.txt').read_text().splitlines()
                if (f := [x.strip() for x in line.split('#')[0].split(';')]) and len(f) == 3]
    out.append('/// A bracket, its other half, and whether it opens.\n#[rustfmt::skip]\npub static BRACKETS: &[(u32, u32, bool)] = &['
               + ', '.join(f"(0x{a:x}, 0x{b:x}, {'true' if k == 'o' else 'false'})" for a, b, k in sorted(brackets)) + '];\n')
    joining = []
    for line in (data / 'ArabicShaping.txt').read_text().splitlines():
        fields = [x.strip() for x in line.split('#')[0].split(';')]
        if len(fields) == 4:
            code = int(fields[0], 16)
            joining.append((code, code, 'J::' + fields[2]))
    out.append(table('JOINING', 'J', merged(joining)))
    # The letters of Arabic that have forms of their own: base, then isolated, final, initial, and medial.
    forms, ligatures = {}, {}
    for code, (_, fields) in general.items():
        parts = fields[5].split()
        if parts and parts[0] in ('<isolated>', '<final>', '<initial>', '<medial>') and (0xFB50 <= code <= 0xFEFF):
            place = ('<isolated>', '<final>', '<initial>', '<medial>').index(parts[0])
            base = tuple(int(x, 16) for x in parts[1:])
            if len(base) == 1:
                forms.setdefault(base[0], [0] * 4)[place] = code
            elif len(base) == 2 and base[0] == 0x644 and base[1] in (0x622, 0x623, 0x625, 0x627) and place < 2:
                ligatures.setdefault(base[1], [0, 0])[place] = code
    out.append('/// A letter with its isolated, final, initial, and medial forms.\n#[rustfmt::skip]\npub static FORMS: &[(u32, [u32; 4])] = &['
               + ', '.join(f"(0x{k:x}, [{', '.join(f'0x{x:x}' for x in v)}])" for k, v in sorted(forms.items())) + '];\n')
    out.append('/// What lam becomes with each kind of alef: alone, and joined to a letter before.\n#[rustfmt::skip]\n'
               'pub static LAM_ALEF: &[(u32, [u32; 2])] = &['
               + ', '.join(f"(0x{k:x}, [{', '.join(f'0x{x:x}' for x in v)}])" for k, v in sorted(ligatures.items())) + '];\n')
    # A letter and a mark that together are one letter, for fonts that lack the mark.
    pairs = []
    for code, (_, fields) in general.items():
        parts = fields[5].split()
        if len(parts) == 2 and parts[0][0] != '<':
            pairs.append((int(parts[0], 16), int(parts[1], 16), code))
    out.append('/// Two characters and the one that they are together.\n#[rustfmt::skip]\npub static COMPOSED: &[(u32, u32, u32)] = &['
               + ', '.join(f'(0x{a:x}, 0x{b:x}, 0x{c:x})' for a, b, c in sorted(pairs)) + '];\n')
    folder = ROOT / 'crates/text/src'
    folder.mkdir(parents=True, exist_ok=True)
    (folder / 'tables.rs').write_text('\n'.join(out))


def main():
    data = Path(sys.argv[1])
    entities(data)
    encodings(data)
    colors(data)
    text(data)


if __name__ == '__main__':
    main()
