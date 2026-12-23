"""The resource bundles of one game version: the index that says what each holds, and where to read them.

`hot_update_list.json` names the index and gives the size and MD5 of every bundle; a bundle is read from the APK or, if
the APK has none or another version of it, from the directory of pulled files.
"""
import hashlib
import json
import re
import struct
import zipfile
from contextlib import contextmanager

import UnityPy
import lz4.block
from UnityPy.helpers import CompressionHelper

APK_ROOT = 'assets/AB/Android/'
SCRIPTS = 'assets/bin/Data/globalgamemanagers.assets'
IL2CPP = 'lib/arm64-v8a/libil2cpp.so'
INDEX_HEADER = 128


@contextmanager
def context(where):
    try:
        yield
    except KeyError as exc:
        raise ValueError(f'{where}: missing {exc}') from exc
    except Exception as exc:
        raise ValueError(f'{where}: {exc}') from exc


def lz4ak(data, size):
    """UnityFS codec 4 of this game: LZ4 with swapped token nibbles and big-endian match distances."""
    b = bytearray(data)
    i = 0
    while i < len(b):
        match, literal = divmod(b[i], 16)
        b[i] = literal * 16 + match
        i += 1
        if literal == 15:
            while b[i] == 255:
                literal += 255
                i += 1
            literal += b[i]
            i += 1
        i += literal
        if i == len(b):
            break
        b[i], b[i + 1] = b[i + 1], b[i]
        i += 2
        if match == 15:
            while b[i] == 255:
                i += 1
            i += 1
    result = lz4.block.decompress(b, size)
    if len(result) != size:
        raise ValueError(f'codec 4: expected {size} bytes, got {len(result)}')
    return result


CompressionHelper.DECOMPRESSION_MAP[4] = lz4ak


def md4(msg):
    """The hash of Unity's script IDs, which OpenSSL no longer provides by default."""
    rol = lambda x, n: ((x << n) | (x >> (32 - n))) & 0xFFFFFFFF
    ml = len(msg) * 8
    msg = msg + b'\x80' + b'\0' * ((55 - len(msg)) % 64) + struct.pack('<Q', ml)
    h = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476]
    rounds = (
        (lambda x, y, z: (x & y) | (~x & z), 0, range(16), (3, 7, 11, 19)),
        (lambda x, y, z: (x & y) | (x & z) | (y & z), 0x5A827999, (0, 4, 8, 12, 1, 5, 9, 13, 2, 6, 10, 14, 3, 7, 11, 15), (3, 5, 9, 13)),
        (lambda x, y, z: x ^ y ^ z, 0x6ED9EBA1, (0, 8, 4, 12, 2, 10, 6, 14, 1, 9, 5, 13, 3, 11, 7, 15), (3, 9, 11, 15)),
    )
    for i in range(0, len(msg), 64):
        X = struct.unpack('<16I', msg[i:i + 64])
        v = list(h)
        for f, k, order, shifts in rounds:
            for j, idx in enumerate(order):
                a, b, c, d = (-j) % 4, (1 - j) % 4, (2 - j) % 4, (3 - j) % 4
                v[a] = rol((v[a] + f(v[b], v[c], v[d]) + X[idx] + k) & 0xFFFFFFFF, shifts[j % 4])
        h = [(x + y) & 0xFFFFFFFF for x, y in zip(h, v)]
    return struct.pack('<4I', *h)


class Index:
    """The FlatBuffer behind a 128-byte header: bundles [name, _, _, dependencies], assets [_, bundle, _, path]."""

    def __init__(self, data):
        self.d = data
        root = INDEX_HEADER + self.u32(INDEX_HEADER)
        bundles = list(self.tables(root, 1))
        self.names = [self.string(t, 0) for t in bundles]
        self.dependencies = {}
        for name, table in zip(self.names, bundles):
            at = self.field(table, 3)
            items = [] if at is None else self.vector(at)
            self.dependencies[name] = {self.names[self.u32(i)] for i in items}
        self.holder = {}
        for table in self.tables(root, 2):
            path, at = self.string(table, 3), self.field(table, 1)
            if path is None:
                continue
            if path in self.holder:
                raise ValueError(f'index: {path} is in two bundles')
            self.holder[path] = self.names[0 if at is None else self.u32(at)]

    def u32(self, p):
        return struct.unpack_from('<I', self.d, p)[0]

    def field(self, table, k):
        """The position of field k, or None when absent."""
        vt = table - struct.unpack_from('<i', self.d, table)[0]
        if 4 + 2 * k >= struct.unpack_from('<H', self.d, vt)[0]:
            return None
        offset = struct.unpack_from('<H', self.d, vt + 4 + 2 * k)[0]
        return table + offset if offset else None

    def vector(self, p):
        v = p + self.u32(p)
        return range(v + 4, v + 4 + 4 * self.u32(v), 4)

    def tables(self, table, k):
        return (e + self.u32(e) for e in self.vector(self.field(table, k)))

    def string(self, table, k):
        p = self.field(table, k)
        if p is None:
            return None
        s = p + self.u32(p)
        return self.d[s + 4:s + 4 + self.u32(s)].decode()

    def under(self, prefix):
        """The bundles that hold the assets below a container prefix."""
        found = {name for path, name in self.holder.items() if path.startswith(prefix)}
        if not found:
            raise ValueError(f'index: no asset below {prefix}')
        return found


class Bundles:
    def __init__(self, apk, pulled):
        self.apk = zipfile.ZipFile(apk)
        self.pulled = pulled
        self.members = set(self.apk.namelist())
        self.pins = {}  # name -> (bytes, SHA-256) of every bundle that was read
        self.missing = {}  # name -> why it could not be read
        listing = json.loads((pulled / 'hot_update_list.json').read_bytes())
        self.resource = listing['versionId']
        self.listed = {entry['name']: entry for entry in listing['abInfos']}
        name = listing['manifestName']
        data = self.read(name)
        if data is None:
            raise ValueError(f'{name}: the resource index is required: {self.missing[name]}')
        self.index = Index(data)

    def candidates(self, name):
        if APK_ROOT + name in self.members:
            yield 'the APK', self.apk.read(APK_ROOT + name)
        # The device stores some bundles without the hash in their name.
        for file in dict.fromkeys((name, re.sub(r'\.[0-9a-f]{6}\.ab$', '.ab', name))):
            if (self.pulled / file).is_file():
                yield file, (self.pulled / file).read_bytes()

    def read(self, name):
        """The bytes that the listing describes, or None, which `missing` explains."""
        entry = self.listed[name]
        others = []
        for source, data in self.candidates(name):
            # An entry with `meta` has a placeholder of four digits, which leaves the size to compare.
            same = len(entry['md5']) != 32 or hashlib.md5(data).hexdigest() == entry['md5']
            if same and len(data) == entry['abSize']:
                self.pins[name] = len(data), hashlib.sha256(data).hexdigest()
                return data
            others.append(source)
        self.missing[name] = f'{entry["abSize"]} bytes' + ''.join(f'; {s} has another version' for s in others)
        return None

    def scripts(self):
        """script ID -> (assembly, type key) of every MonoScript in the player data."""
        parts = {}
        for member in self.members:
            stem, _, part = member.partition('.split')
            if stem == SCRIPTS:
                parts[int(part or 0)] = self.apk.read(member)
        out = {}
        for obj in UnityPy.load(b''.join(parts[i] for i in sorted(parts))).objects:
            if obj.type.name == 'MonoScript':
                tree = obj.read_typetree()
                assembly, space, name = tree['m_AssemblyName'], tree['m_Namespace'], tree['m_ClassName']
                out[md4((name + space + assembly).encode()).hex()] = assembly, f'{space}.{name}' if space else name
        if not out:
            raise ValueError(f'{SCRIPTS}: expected the MonoScripts of the player')
        return out

    def library(self):
        return hashlib.sha256(self.apk.read(IL2CPP)).hexdigest()
