#!/usr/bin/env python3
"""Draw the application's icon: scripts/icon.py FILE. A page with lines to read, on a blue ground."""
import struct
import sys
import zlib

SIDE, FINE = 512, 3


def inside(x, y, box, r):
    x0, y0, x1, y1 = box
    if not (x0 <= x <= x1 and y0 <= y <= y1):
        return False
    dx, dy = max(x0 + r - x, x - x1 + r, 0), max(y0 + r - y, y - y1 + r, 0)
    return dx * dx + dy * dy <= r * r


LINES = [((166, 196, 300, 214), (38, 111, 205)), ((166, 240, 346, 254), (120, 130, 145)), ((166, 276, 346, 290), (120, 130, 145)),
         ((166, 312, 346, 326), (120, 130, 145)), ((166, 348, 270, 362), (120, 130, 145))]


def color(x, y):
    if not inside(x, y, (36, 36, 476, 476), 98):
        return (0, 0, 0, 0)
    if inside(x, y, (130, 104, 382, 408), 22) and not (x - 322 > y - 104 and x > 322 and y < 164):
        for box, ink in LINES:
            if inside(x, y, box, 6):
                return (*ink, 255)
        return (252, 252, 254, 255)
    if 322 < x < 382 and 104 < y < 164 and x - 322 <= y - 104:
        return (190, 206, 228, 255)
    t = (y - 36) / 440
    return (int(64 - 40 * t), int(150 - 62 * t), int(232 - 56 * t), 255)


rows = bytearray()
for y in range(SIDE):
    rows.append(0)
    for x in range(SIDE):
        total = [0, 0, 0, 0]
        for n in range(FINE * FINE):
            c = color(x + (n % FINE + 0.5) / FINE, y + (n // FINE + 0.5) / FINE)
            for i in range(3):
                total[i] += c[i] * c[3]
            total[3] += c[3]
        a = total[3]
        rows += bytes([total[0] // a, total[1] // a, total[2] // a, a // (FINE * FINE)]) if a else bytes(4)


def chunk(name, body):
    return struct.pack('>I', len(body)) + name + body + struct.pack('>I', zlib.crc32(name + body))


with open(sys.argv[1], 'wb') as out:
    out.write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', SIDE, SIDE, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(bytes(rows), 9)) + chunk(b'IEND', b''))
