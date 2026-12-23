"""Reader for BakeMuzzleData TextAssets: FlatBufferUniversalSerializer envelope + BakedSpineData table.

The field order is that of the generated FlatLookupConverter unpackers.
Floats stay raw binary32 bit patterns (8 lower hex digits); absent FlatBuffer fields stay None.
"""
import struct

SIGNATURE = 'c02f39'  # FlatLookupConverter.GetMD5(typeof(BakedSpineData)); every pinned bake file carries it


class Reader:
    def __init__(self, data):
        self.b = data

    def u(self, fmt, p):
        if p < 0 or p + struct.calcsize(fmt) > len(self.b):
            raise ValueError(f'bake: read {fmt} at {p} outside 0..{len(self.b)}')
        return struct.unpack_from('<' + fmt, self.b, p)[0]

    def ind(self, p):
        return p + self.u('I', p)

    def field(self, t, k):
        """Absolute position of field k of the table at t, or None when absent."""
        vt = t - self.u('i', t)
        vlen = self.u('H', vt)
        o = self.u('H', vt + 4 + 2 * k) if 4 + 2 * k < vlen else 0
        return t + o if o else None

    def vector(self, p):
        q = self.ind(p)
        n = self.u('I', q)
        if q + 4 + 4 * n > len(self.b):
            raise ValueError(f'bake: vector of {n} at {q} overruns {len(self.b)} bytes')
        return [q + 4 + 4 * i for i in range(n)]

    def string(self, p):
        q = self.ind(p)
        n = self.u('I', q)
        if q + 4 + n > len(self.b):
            raise ValueError(f'bake: string of {n} bytes at {q} overruns {len(self.b)} bytes')
        return self.b[q + 4:q + 4 + n].decode('utf-8')

    def opt(self, read, t, k):
        p = self.field(t, k)
        return None if p is None else read(p)

    def floats(self, p):
        return [f'{self.u("I", e):08x}' for e in self.vector(p)]

    def strings(self, p):
        return [self.string(e) for e in self.vector(p)]

    def entries(self, p, key, value):
        """Dictionary at field position p (None when absent): vector of Entry{key: vo 4, value: vo 6}, sorted by key.

        key(entry table) reads its own field so that a scalar key may take its default; value gets field 1."""
        if p is None:
            return None
        out = {}
        for e in self.vector(p):
            et = self.ind(e)
            vp = self.field(et, 1)
            if vp is None:
                raise ValueError(f'bake: dictionary entry at {et} has no value')
            kk = key(et)
            if kk in out:
                raise ValueError(f'bake: duplicate dictionary key {kk!r}')  # native Add-vs-indexer is not decoded
            out[kk] = value(vp)
        return dict(sorted(out.items()))

    def string_key(self, et):
        p = self.field(et, 0)
        if p is None:
            raise ValueError(f'bake: dictionary entry at {et} has no string key')
        return self.string(p)

    def i32(self, p):
        return self.u('i', p)

    def int_key(self, et):
        return self.opt(self.i32, et, 0) or 0


def parse(data):
    """-> {'signature', 'faces': {face: {'md5', 'skipZeroFrameUpdate', 'mountPoints', 'events'}}}"""
    if len(data) < 4:
        raise ValueError(f'bake: {len(data)} bytes, expected at least 4')
    r = Reader(data)
    n = r.u('i', 0)
    if not 0 <= n <= len(data) - 4:
        raise ValueError(f'bake: signature length {n} outside 0..{len(data) - 4}')
    signature = data[4:4 + n].decode('utf-8')
    if signature != SIGNATURE:
        raise ValueError(f'bake: signature {signature!r}, expected {SIGNATURE!r}')
    root = r.ind(4 + n)

    def mount(p):
        t = r.ind(p)
        return {'bakedStepInterval': r.opt(r.i32, t, 0) or 0, 'frameCount': r.opt(r.i32, t, 1) or 0,
                'trsData': r.opt(r.floats, t, 2)}

    def timeline(p):
        t = r.ind(p)
        times, names = r.opt(r.floats, t, 0), r.opt(r.strings, t, 1)
        # _CheckBakedEvent indexes eventTime[i] for every i < events.Length.
        if names is not None and (times is None or len(times) < len(names)):
            raise ValueError('bake: eventTime shorter than events')
        return {'eventTime': times, 'events': names}

    def anim(p):
        t = r.ind(p)
        skip = r.opt(lambda q: r.u('B', q), t, 1)
        if skip not in (None, 0, 1):
            raise ValueError(f'bake: skipZeroFrameUpdate byte {skip}, expected 0 or 1')
        return {'md5': r.opt(r.string, t, 0), 'skipZeroFrameUpdate': bool(skip),
                # Entry<string, Dictionary<int, BakedMountPointData>>: the inner vector sits directly in vo 6.
                'mountPoints': r.entries(r.field(t, 2), r.string_key, lambda q: r.entries(q, r.int_key, mount)),
                'events': r.entries(r.field(t, 3), r.string_key, timeline)}

    return {'signature': signature, 'faces': r.entries(r.field(root, 0), r.string_key, anim)}
