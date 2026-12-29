"""Check a prefab_data directory by itself, without the exporter: digests and listing, every value against its type tree,
every reference, and the baked events against the event keys of the Spine skeletons.

    check.py PREFAB_DATA
"""
import json
import re
import struct
import sys
from collections import Counter
from graphlib import TopologicalSorter
from pathlib import Path

MANIFEST = ['format', 'resource', 'source', 'schema', 'bundles', 'unread', 'absent', 'prefabs']
BAKE = ['asset', 'signature', 'faces', 'events', 'mountPoints']
SPINE = ['skeletonDataAsset', 'skeletonJSON', 'hash', 'version', 'animations']
INTEGERS = {'SInt16', 'UInt16', 'UInt8', 'int', 'unsigned int', 'SInt64'}
HEX8 = re.compile(r'[0-9a-f]{8}')


def fnv1a64(data):
    h = 0xcbf29ce484222325
    for b in data:
        h = ((h ^ b) * 0x100000001b3) & 0xffffffffffffffff
    return f'{h:016x}'


def expect(holds, message):
    if not holds:
        raise SystemExit(f'FAIL {message}')


def increasing(values):
    return all(a < b for a, b in zip(values, values[1:]))


class Check:
    def __init__(self, root):
        self.root = root
        self.n = Counter()
        manifest = self.load('manifest.json')
        zero_mix = manifest.pop('zeroMixBundles', [])
        expect(list(manifest) == MANIFEST, f'manifest.json: expected the members {MANIFEST}')
        schema = self.load('schema.json', manifest['schema'])
        expect(increasing([s['type'] for s in schema]), 'schema.json: types strictly increasing')
        scripts = [s['script'] for s in schema if s['script']]
        expect(len(scripts) == len(set(scripts)), 'schema.json: one type for each script')
        self.trees = {s['type']: s['tree'] for s in schema}
        self.externals = {b['name']: b['externals'] for b in manifest['bundles']}
        expect(increasing(list(self.externals)), 'manifest.json: bundles strictly increasing')
        expect(isinstance(zero_mix, list) and all(isinstance(b, str) and b in self.externals for b in zero_mix)
               and increasing(zero_mix), 'manifest.json: expected sorted unique zeroMixBundles from bundles')
        self.bundles = {(p['kind'], p['key']): p['bundle'] for p in manifest['prefabs']}
        expect(increasing([(p['kind'], p['key']) for p in manifest['prefabs']]), 'manifest.json: prefabs strictly increasing')
        files = {'manifest.json', 'schema.json', 'unread.json', *(f'{kind}/{key}.json' for kind, key in self.bundles)}
        actions = 'actions/effect_index.json'
        if (root / actions).is_file():
            files.update((actions, 'actions/sources.json'))
        if (root / 'spine_mix.json').is_file():
            files.add('spine_mix.json')
        found = {p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()}
        expect(found == files, f'files that only the directory or only the manifest has: {sorted(found ^ files)}')

        unread = self.load('unread.json', manifest['unread'])
        self.assets = {(u['bundle'], u['pathID']) for u in unread}
        self.absent = {(a['cab'], a['pathID']) for a in manifest['absent']}
        self.spines = {}
        records = {(p['kind'], p['key']): self.load(f'{p["kind"]}/{p["key"]}.json', p['fnv1a64']) for p in manifest['prefabs']}
        if actions in files:
            self.actions(self.load(actions), self.load('actions/sources.json'), manifest['resource'], records)
        for (kind, key), record in records.items():
            self.n[kind] += 1
            # A decoded asset is a record instead of a row of unread.json.
            for member in {'bake': ('asset',), 'spine': ('skeletonDataAsset', 'skeletonJSON')}.get(kind, ()):
                asset = self.bundles[kind, key], record[member]['pathID']
                expect(asset not in self.assets, f'{kind}/{key}: its {member} is also in unread.json')
                self.assets.add(asset)
            if kind not in ('bake', 'spine'):  # a prefab may refer to an object of another record
                self.assets.update((self.bundles[kind, key], pid) for pid, _, _ in record)
        for (kind, key), record in records.items():
            where = f'{kind}/{key}'
            if kind == 'bake':
                self.bake(record, where)
            elif kind == 'spine':
                self.spine(record, where)
                self.spines[key] = {name: events for name, _, events in record['animations']}
            else:
                self.prefab(record, where, self.bundles[kind, key])
        if 'spine_mix.json' in files:
            self.mixes(self.load('spine_mix.json'), manifest, zero_mix)
        for (kind, key), record in records.items():
            if kind == 'bake':
                owner = next((o for o in (('skin', key), ('enemy', key), ('token', key.removesuffix('_default')))
                              if o in records), None)
                if owner is None:  # --all without the bundle of the skin
                    self.n['bakes without owner'] += 1
                    continue
                self.events(record, records[owner], self.bundles[owner], f'bake/{key}')

    def mixes(self, table, manifest, zero):
        absent = table['unavailable']
        rows = [r for r in manifest['prefabs'] if r['kind'] == 'spine']
        expect(table['resource'] == manifest['resource'] and increasing(absent)
               and set(absent) <= {r['bundle'] for r in rows}, 'spine_mix.json: resource or unavailable bundles')
        known = [r for r in rows if r['bundle'] not in absent]
        expect([r['key'] for r in known] == [r['key'] for r in table['spines']], 'spine_mix.json: skeleton list')
        for record, row in zip(known, table['spines']):
            key = row['key']
            pairs = [(r['from'], r['to']) for r in row['mixes']]
            expect(row['fnv1a64'] == record['fnv1a64'] and len(set(pairs)) == len(pairs)
                   and all(k and k in self.spines[key] for p in pairs for k in p), f'{key}: mix digest or pair')
            for d in [row['defaultMix'], *(r['duration'] for r in row['mixes'])]:
                expect(isinstance(d, str) and HEX8.fullmatch(d), f'{key}: mix duration bits')
                value, = struct.unpack('>f', bytes.fromhex(d))
                expect(0 <= value < 2**31 and (value * 2**32).is_integer()
                       and (record['bundle'] not in zero or value == 0), f'{key}: mix duration')

    def actions(self, index, sources, resource, records):
        rows, pins = sources['effects'], sources['pins']
        expect(resource == sources['resource'] and rows and set(index) == {'effects', 'whitelist'}
               and index['effects'] == {key: [] for key in rows}, 'actions: version or effect list differs')
        expect({name for name in pins if not name.endswith('.idx')} == {r['bundle'] for r in rows.values()}
               and sum(k.endswith('.idx') for k in pins) == 1, 'actions: missing or unused source')
        for name, (size, digest) in pins.items():
            expect(type(size) is int and size > 0 and re.fullmatch('[0-9a-f]{64}', digest), f'actions: bad pin {name}')
        for key, row in rows.items():
            scripts, children = row['scripts'], row['children']
            expect(key and isinstance(children, list) and all(k in rows for k in children)
                   and bool(children) == ('OnPlayEmitter' in scripts)
                   and scripts.count('ParticleEffect') + scripts.count('EmptyEffect') == 1
                   and set(scripts) <= {'ParticleEffect', 'EmptyEffect', 'FollowMountPoint', 'FxUVTweener', 'OnPlayEmitter'},
                   f'actions: unverified component or missing child of {key}')
        TopologicalSorter({k: r['children'] for k, r in rows.items()}).prepare()
        whitelist = {}
        for (kind, key), record in records.items():
            if kind not in ('skin', 'enemy', 'token', 'character'):
                continue
            for _, name, values in record:
                if name == 'Torappu.Battle.CharacterSkinHooker':
                    pairs = [f[1] for f in self.trees[name][3]].index('_replaceEffectPairs')
                    expect(all(a == b or a not in rows for a, b in values[pairs]), f'actions: replacement in {key}')
                elif name == 'Torappu.Battle.EmptyAnimator':
                    allowed = values[[f[1] for f in self.trees[name][3]].index('_effectWhiteList')]
                    if allowed:
                        expect(kind in ('enemy', 'token') and key not in whitelist and 'common_empty' in rows
                               and all(allowed), f'actions: bad whitelist for {key}')
                        whitelist[key] = allowed
        expect(index['whitelist'] == whitelist, 'actions: whitelist differs from the prefabs')

    def load(self, name, digest=None):
        data = (self.root / name).read_bytes()
        expect(digest in (None, fnv1a64(data)), f'{name}: FNV-1a64 differs from the manifest')
        expect(data.endswith(b'\n') and b'\r' not in data, f'{name}: expected LF lines')
        return json.loads(data)

    def prefab(self, record, where, bundle):
        inside = {pid for pid, _, _ in record}
        expect(record[0][1] == 'GameObject' and len(inside) == len(record), f'{where}: root first, path IDs unique')
        self.n['objects'] += len(record)
        for pid, name, value in record:
            self.value(self.trees[name], value, f'{where} {pid} {name}', bundle, inside)

    def value(self, node, value, where, bundle, inside):
        kind, _, _, children = node
        if kind == 'float':
            self.bits([value], where)
        elif kind in INTEGERS or kind in ('bool', 'string'):
            expect(type(value) is {'bool': bool, 'string': str}.get(kind, int), f'{where}: {kind} {value!r}')
        elif children and children[0][0] == 'Array':
            for v in value:
                self.value(children[0][3][1], v, where, bundle, inside)
        else:
            expect(type(value) is list and len(value) == len(children), f'{where}: {kind} needs {len(children)} members')
            if kind.startswith('PPtr<'):
                file, pid = value
                known = pid == 0 or pid in inside or (bundle, pid) in self.assets
                expect(known if file == 0 else pid and 1 <= file <= len(self.externals[bundle]), f'{where}: {kind} {value}')
                self.n['references'] += pid != 0
            for child, v in zip(children, value):
                self.value(child, v, where, bundle, inside)

    def bits(self, values, where):
        expect(all(type(v) is str and HEX8.fullmatch(v) for v in values), f'{where}: expected binary32 as 8 hex digits')
        self.n['floats'] += len(values)

    def bake(self, record, where):
        faces = [f['face'] for f in record['faces']]
        expect(list(record) == BAKE and faces and increasing(faces), f'{where}: expected the members {BAKE} and sorted faces')
        for face, name, times, events in record['events']:
            expect(face in faces and len(times) == len(events), f'{where} {face} {name}: one time for each event')
            self.bits(times, where)
        for face, _, _, _, _, samples in record['mountPoints']:
            expect(face in faces, f'{where}: mount point of an unknown face {face}')
            self.bits(samples, where)

    def spine(self, record, where):
        expect(list(record) == SPINE, f'{where}: expected the members {SPINE}')
        for _, duration, events in record['animations']:
            self.bits([duration, *(time for time, _ in events)], where)

    def events(self, bake, objects, bundle, where):
        """The two sources of an animation event, decoded by different readers, must agree bit by bit."""
        def field(obj, name):
            names = [c[1] for c in self.trees[obj[1]][3]]
            return obj[2][names.index(name)] if name in names else []

        # The bake leaves out a clip that no row of the animator names, for nothing can play it.
        multi = [f for o in objects if o[1] == 'Torappu.Battle.MultiSpineAnimator' for f in field(o, '_faces')]
        shared = [row for o in objects for row in field(o, '_animations')]
        skeletons = {o[0]: field(o, 'skeletonDataAsset') for o in objects if o[1] == 'Spine.Unity.SkeletonAnimation'}
        animators = [o for o in objects if o[1] in ('Torappu.Battle.CharacterAnimator', 'Torappu.Battle.ThreeFaceAnimator')]
        sides = [(name, field(animators[0], f'_{name.lower()}')) for name in ('Front', 'Back', 'Down')] if animators else ()
        faces = {name: side[0][1] for name, side in sides if side} or {str(i): f[0][1] for i, f in enumerate(multi)} \
            or {'Default': pid for pid in skeletons}
        expect(sorted(faces) == [f['face'] for f in bake['faces']], f'{where}: expected the faces {sorted(faces)}')
        for face, animation in faces.items():
            playable = {name for _, name, *_ in (multi[int(face)][1] if multi else shared)}
            if face in ('Back', 'Down') and field(animators[0], '_enableFaceAnimNameReplace'):
                renamed = {row[0]: row[1 if face == 'Back' else 2] for row in field(animators[0], '_faceAnimNameReplaces')}
                playable = {renamed.get(name, name) for name in playable}
            file, pid = skeletons[animation]
            if file:
                cab = self.externals[bundle][file - 1].split('/')[1]
                if (cab, pid) in self.absent:
                    self.n['faces without skeleton'] += 1
                    continue
                keys = self.spines[f'{cab}_{pid}']
            else:
                keys = next(v for k, v in self.spines.items() if k.endswith(f'_{pid}') and self.bundles['spine', k] == bundle)
            baked = {name: [[t, e] for t, e in zip(times, events)] for f, name, times, events in bake['events'] if f == face}
            for name in sorted(baked.keys() | {k for k, v in keys.items() if v and k in playable}):
                expect(baked.get(name) == keys.get(name), f'{where} {face} {name}: baked {baked.get(name)}, .skel {keys.get(name)}')
                self.n['events compared'] += 1


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    print('ok', dict(sorted(Check(Path(sys.argv[1])).n.items())))
