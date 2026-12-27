"""Spine 3.8 binary skeleton reader: animation durations and event keyframes only.

Follows spine-csharp 3.8 SkeletonBinary.ReadSkeletonData/ReadAnimation. Everything else is
read only to advance the cursor; the parse must end exactly at the last byte. Floats stay raw big-endian binary32 bit
patterns (8 lower hex digits); duration is Math.Max over each timeline's last frame time, as ReadAnimation computes it.
"""
import json
import struct

# AttachmentType order of spine-csharp 3.8.
REGION, BOUNDINGBOX, MESH, LINKEDMESH, PATH, POINT, CLIPPING = range(7)
CURVE_BEZIER = 2


class Reader:
    def __init__(self, data):
        self.b = data
        self.p = 0
        self.strings = []

    def take(self, n):
        if self.p + n > len(self.b):
            raise ValueError(f'skel: read of {n} bytes at {self.p} overruns {len(self.b)} bytes')
        out = self.b[self.p:self.p + n]
        self.p += n
        return out

    def byte(self):
        return self.take(1)[0]

    def boolean(self):
        return self.byte() != 0

    def int32(self):
        return struct.unpack('>i', self.take(4))[0]

    def bits(self):
        return struct.unpack('>I', self.take(4))[0]

    def float(self):
        """Raw bits; NaN/inf are rejected so that Math.Max order cannot matter."""
        bits = self.bits()
        if bits & 0x7f800000 == 0x7f800000:
            raise ValueError(f'skel: non-finite float {bits:08x} at {self.p - 4}')
        return bits

    def varint(self, positive=True):
        result = 0
        for shift in (0, 7, 14, 21, 28):
            b = self.byte()
            result |= (b & 0x7f if shift < 28 else b) << shift
            if shift == 28 or not b & 0x80:
                break
        result &= 0xffffffff
        if positive:
            return result - (1 << 32) if result & 0x80000000 else result
        return (result >> 1) ^ -(result & 1)

    def count(self):
        n = self.varint()
        if n < 0:
            raise ValueError(f'skel: negative count {n} at {self.p}')
        return n

    def string(self):
        n = self.count()
        if n == 0:
            return None
        return self.take(n - 1).decode('utf-8')

    def string_ref(self):
        i = self.count()
        if i > len(self.strings):
            raise ValueError(f'skel: string reference {i} beyond {len(self.strings)} strings')
        return None if i == 0 else self.strings[i - 1]

    def skip(self, n_floats):
        self.take(4 * n_floats)

    def curve(self):
        if self.byte() == CURVE_BEZIER:
            self.skip(4)


def as_float(bits):
    return struct.unpack('>f', struct.pack('>I', bits))[0]


def vertices(r, vertex_count):
    if not r.boolean():
        r.skip(2 * vertex_count)
        return
    for _ in range(vertex_count):
        for _ in range(r.count()):
            r.count()
            r.skip(3)


def attachment(r, nonessential):
    r.string_ref()
    kind = r.byte()
    if kind == REGION:
        r.string_ref()
        r.skip(7)
        r.int32()
    elif kind == BOUNDINGBOX:
        vertices(r, r.count())
        if nonessential:
            r.int32()
    elif kind == MESH:
        r.string_ref()
        r.int32()
        n = r.count()
        r.skip(2 * n)
        r.take(2 * r.count())
        vertices(r, n)
        r.count()
        if nonessential:
            r.take(2 * r.count())
            r.skip(2)
    elif kind == LINKEDMESH:
        r.string_ref()
        r.int32()
        r.string_ref()
        r.string_ref()
        r.boolean()
        if nonessential:
            r.skip(2)
    elif kind == PATH:
        r.boolean()
        r.boolean()
        n = r.count()
        vertices(r, n)
        r.skip(n // 3)
        if nonessential:
            r.int32()
    elif kind == POINT:
        r.skip(3)
        if nonessential:
            r.int32()
    elif kind == CLIPPING:
        r.count()
        vertices(r, r.count())
        if nonessential:
            r.int32()
    else:
        raise ValueError(f'skel: attachment type {kind} at {r.p - 1}, expected 0..6')


def skin(r, default, nonessential):
    if default:
        slots = r.count()
        if slots == 0:
            return
    else:
        r.string_ref()
        for _ in range(4):  # bones, IK, transform and path constraint indices
            for _ in range(r.count()):
                r.count()
        slots = r.count()
    for _ in range(slots):
        r.count()
        for _ in range(r.count()):
            r.string_ref()
            attachment(r, nonessential)


def frames(r, n, floats, extra=None, curve=True):
    """n frames of time + floats (+ extra reader); returns the last frame time."""
    last = None
    for i in range(n):
        last = r.float()
        r.skip(floats)
        if extra:
            extra()
        if curve and i < n - 1:
            r.curve()
    if last is None:
        raise ValueError(f'skel: timeline with zero frames at {r.p}')
    return last


def animation(r, events):
    """Spine ReadAnimation: (duration bits, [(time bits, event name)]) ."""
    ends = []
    for _ in range(r.count()):  # slots
        r.count()
        for _ in range(r.count()):
            kind, n = r.byte(), r.count()
            if kind == 0:
                ends.append(frames(r, n, 0, r.string_ref, curve=False))
            elif kind == 1:
                ends.append(frames(r, n, 0, r.int32))
            elif kind == 2:
                ends.append(frames(r, n, 0, lambda: (r.int32(), r.int32())))
            else:
                raise ValueError(f'skel: slot timeline type {kind}, expected 0..2')
    for _ in range(r.count()):  # bones
        r.count()
        for _ in range(r.count()):
            kind, n = r.byte(), r.count()
            if kind not in (0, 1, 2, 3):
                raise ValueError(f'skel: bone timeline type {kind}, expected 0..3')
            ends.append(frames(r, n, 1 if kind == 0 else 2))
    for _ in range(r.count()):  # IK constraints
        r.count()
        ends.append(frames(r, r.count(), 2, lambda: (r.byte(), r.boolean(), r.boolean())))
    for _ in range(r.count()):  # transform constraints
        r.count()
        ends.append(frames(r, r.count(), 4))
    for _ in range(r.count()):  # path constraints
        r.count()
        for _ in range(r.count()):
            kind, n = r.byte(), r.count()
            if kind not in (0, 1, 2):
                raise ValueError(f'skel: path timeline type {kind}, expected 0..2')
            ends.append(frames(r, n, 2 if kind == 2 else 1))
    for _ in range(r.count()):  # deform: skin -> slot -> attachment
        r.count()
        for _ in range(r.count()):
            r.count()
            for _ in range(r.count()):
                r.string_ref()

                def deform():
                    end = r.count()
                    if end:
                        r.count()
                        r.skip(end)
                ends.append(frames(r, r.count(), 0, deform))
    n = r.count()  # draw order
    if n:
        # (slot index, offset) pairs; the offset is a ReadInt(true) that may wrap negative.
        ends.append(frames(r, n, 0, lambda: [(r.count(), r.varint()) for _ in range(r.count())], curve=False))
    keys = []
    n = r.count()
    for _ in range(n):
        time = r.float()
        i = r.count()
        if i >= len(events):
            raise ValueError(f'skel: event index {i} beyond {len(events)} events')
        name, audio = events[i]
        r.varint(False)
        r.float()
        if r.boolean():
            r.string()
        if audio:
            r.skip(2)
        keys.append((time, name))
    if n:
        ends.append(keys[-1][0])
    duration = 0
    for end in ends:
        if as_float(end) > as_float(duration):
            duration = end
    return duration, keys


def parse(data):
    """-> {'hash', 'version', 'animations': [(name, duration bits, [(time bits, event)])]} in file order."""
    r = Reader(data)
    head = {'hash': r.string(), 'version': r.string()}
    if not (head['version'] or '').startswith('3.8.') or head['version'] == '3.8.75':
        raise ValueError(f'skel: version {head["version"]!r}, expected a 3.8 binary other than 3.8.75')
    r.skip(4)
    nonessential = r.boolean()
    if nonessential:
        r.float()
        r.string()
        r.string()
    r.strings = [r.string() for _ in range(r.count())]
    for i in range(r.count()):  # bones
        r.string()
        if i:
            r.count()
        r.skip(8)
        r.count()
        r.boolean()
        if nonessential:
            r.int32()
    for _ in range(r.count()):  # slots
        r.string()
        r.count()
        r.int32()
        r.int32()
        r.string_ref()
        r.count()
    for _ in range(r.count()):  # IK constraints
        r.string()
        r.count()
        r.boolean()
        for _ in range(r.count()):
            r.count()
        r.count()
        r.skip(2)
        r.take(4)
    for _ in range(r.count()):  # transform constraints
        r.string()
        r.count()
        r.boolean()
        for _ in range(r.count()):
            r.count()
        r.count()
        r.take(2)
        r.skip(10)
    for _ in range(r.count()):  # path constraints
        r.string()
        r.count()
        r.boolean()
        for _ in range(r.count()):
            r.count()
        r.count()
        r.count()
        r.count()
        r.count()
        r.skip(5)
    skin(r, True, nonessential)
    for _ in range(r.count()):
        skin(r, False, nonessential)
    events = []
    for _ in range(r.count()):
        name = r.string_ref()
        r.varint(False)
        r.float()
        r.string()
        audio = r.string()
        if audio is not None:
            r.skip(2)
        events.append((name, audio is not None))
    animations = []
    for _ in range(r.count()):
        name = r.string()
        duration, keys = animation(r, events)
        animations.append((name, duration, keys))
    if r.p != len(data):
        raise ValueError(f'skel: parse ended at {r.p}, file has {len(data)} bytes')
    return {**head, 'animations': animations}


def parse_json(data):
    """The same from a JSON skeleton, as SkeletonJson.ReadAnimation computes it: a timeline is a list of frames, and a
    frame at 0 has no time."""
    root = json.loads(data)
    bits = lambda frame: struct.unpack('>I', struct.pack('>f', frame.get('time', 0)))[0]

    def ends(value):
        if isinstance(value, dict):
            return [end for v in value.values() for end in ends(v)]
        return [bits(value[-1])] if value else []

    # The bits of floats that are not negative sort like the floats.
    animations = [(name, max(ends(a), default=0), [(bits(e), e['name']) for e in a.get('events', ())])
                  for name, a in root['animations'].items()]
    return {'hash': root['skeleton']['hash'], 'version': root['skeleton']['spine'], 'animations': animations}
