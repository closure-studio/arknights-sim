"""Check a prefab_data directory by itself, without the exporter: digests and listing, every value against its type tree,
every reference, and the baked events against the event keys of the Spine skeletons.

    check.py PREFAB_DATA
"""
import hashlib
import json
import math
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
# Components that only change what is drawn: 26587EC, 265CBD8, 265A318, 265D9E8, 338F154, 338D90C, 3399A70, 339A5C4
# FlyToPredefinedLocation 338E3F8: a tween, whose end only the interface listens to (event 21 of 26E80B8).
# PauseEffectIfNotMove 339C5BC → 3385350 → 337EE1C: reads enemy movement, pauses only the picture
# (ParticleEffect 33B6C64); no battle writes or random draws.
# FinishEffectIf 338D590–784 reads owner/dummy/animator and only calls FinishMe(false).
# 337DFB4 dispatches the separately checked behaviours; 33B5FD4 stops particles, no battle draw.
# 338B320–928 only updates tile colour; 3397EB0 writes a finish parameter to the visual animator.
# TriggerAnimatorWhenFinish 33B4360, 33B450C, 33B4654: only sets a trigger of the visual animator (33B4504).
COSMETIC = {'OnFinishAnime', 'ChangeEffectColor', 'FxDelay', 'FxLODSetting', 'FxUVRotation', 'FxUVTweener', 'FxUVTweenerAdvance', 'FollowDirection',
            'FinishEffectIf', 'FinishEffectViaOwnerBuff', 'PauseAnotherEffect', 'PauseEffectIf', 'PauseEffectIfNotMove',
            'PlayAnimationBehaviour', 'FlyToPredefinedLocation', 'TriggerAnimatorWhenFinish',
            # 339DB78 pauses by the animation of the owner, after a time of Unity (339DF98, 339E184).
            'PauseEffectWithAnimation',
            # 3392194 turns and moves only itself, drawing from UnityEngine.Random (9A1EAD4, 9A1E998).
            'FunnelHitEffect',
            # 338A14C sets a parameter of its own Animator from the board of a buff (3387BBC).
            'SetAnimatorFloatByCondition', 'BuffProgressFloatSource',
            # 338B9FC, 338BBBC, 338BC9C: only the color of its owner, held while it plays.
            'ColorModifier',
            # 3E6E610, Start alone: the colors of its own mesh.
            'MeshColorizer',
            # 33B4360 only sets a trigger of its own Animator (33B4504), whose hashes 33B450C and 33B4654 make.
            'TriggerAnimatorWhenFinish',
            # 33A8008 tweens itself to a card (33A86C8); its end 33A84B0 only tells the interface (33A85DC, event 21).
            'Svash2FlyToPredefinedTokenCard',
            # Transform or renderer only (33907E8, 3390BD4, 33A7F30 → 33901CC, 338DE88, 338BE34, 3386BC8).
            'FollowOwner', 'FollowOwnerRootTileHeight', 'StableFollowMountPoint', 'FlipViaProjectileDirection',
            'EffectFixedRotate', 'Act46SideFollowAreaDirection',
            # 339EB40 → 9A1EA6C → 9A1EA44 uses UnityEngine.Random, not a battle stream.
            'RandomDirection',
            # Material baseline/position, trail renderer and animator (2659A48, 2659764, 33B38AC, 33B3BD0).
            'FXInitBaseline', 'FxGetParticleSystemPosWS', 'TrailEmittingControl',
            # 33A0188, 33B11B8, 338A578/338A734, 3388264: animate by event, finish or buff presence.
            'SetAnimatorTriggerOnEvent', 'SwitchAnimatorStateWhenFinish', 'SetAnimatorTriggerByCondition', 'BuffsKeyAnimatorTrigger',
            # 3388A7C/3388D50 look up the trigger for an animation transition.
            'OwnerAnimKeyAnimatorTrigger',
            # Pause or finish visuals only (339C11C, 339D2EC, 339BEA4, 33A7B24, 3391C58).
            'PauseEffectIfDisappeared', 'PauseEffectIfSpineEvent', 'PauseEffectIfCharMenuNotOpen',
            'SpecifyUnitModeEffect', 'FreezeEffectIfOwnerControlled'}
# The effect itself. MapEffect 33B4A94-33B545C: a place, a height and whether it is shown, by the tile that it is on.
# ProjectileEffect 33B7FD8 draws from UnityEngine.Random (9A1EA44); its play delay uses WaitForSeconds (33807E0, 784F1B4).
# SimpleEffect 33B90C0: it ends by itself after a time of Unity's own clock.
ROOTS = {'ParticleEffect', 'EmptyEffect', 'MapEffect', 'ProjectileEffect', 'SimpleEffect'}
# What gives an effect its children.
EMITTERS = {'OnPlayEmitter', 'OnFinishEmitter', 'RandomEmitter', 'LineEffectEmitterDynamic', 'Act38sideSwitchableEffect',
            'EmitterRandomGroup', 'SwitchableBackEffect', 'SwitchableRightEffect', 'SwitchableEffectByFaceDirection',
            'SwitchableEffectByBuffStackCnt', 'SwitchableThreeFaceEffect',
            'SwitchableMultiEffectByBuffStackCnt', 'SwitchableWhenContainsBuff', 'YuS3EffectBehaviour',
            'YuS3EffectWithEdgeBehaviour', 'OnPlayEmitterIf', 'SwitchableLREffectVarDir',
            'SwitchableEffectByModeIndex', 'SwitchableWhenContainsEquipment'}


def visual_redirect(rows, source, target):
    # 26E2484: eliding a default replacement requires proof on both paths.
    return all(not key or (key in rows and not rows[key].get('steps')) for key in (source, target))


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
        heights = manifest.pop('sceneHeights', None)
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
        if 'skin_bundles.txt' in manifest['source']:
            name = 'skin_bundles.txt'
            files.add(name)
            data = (root / name).read_bytes()
            expect(hashlib.sha256(data).hexdigest() == manifest['source'][name], f'{name}: digest differs')
            rows = data.decode().splitlines()
            expect(all(re.fullmatch(r'skinpack/[\w-]+\.ab [1-9]\d* [0-9a-f]{64}', row) for row in rows)
                   and [row.split()[0] for row in rows] == [n for n in self.externals if n.startswith('skinpack/')],
                   f'{name}: expected one pin per skin pack in bundle order')
        actions = 'actions/effect_index.json'
        if (root / actions).is_file():
            files.update((actions, 'actions/sources.json'))
        if heights is not None:
            files.add('scene_heights.json')
            self.scene_heights(self.load('scene_heights.json', heights), manifest['resource'])
        if (root / 'spine_mix.json').is_file():
            files.add('spine_mix.json')
        legacy = 'legacy/clips.json'
        if (root / legacy).is_file():
            files.update((legacy, 'legacy/sources.json'))
        found = {p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()}
        expect(found == files, f'files that only the directory or only the manifest has: {sorted(found ^ files)}')

        unread = self.load('unread.json', manifest['unread'])
        self.assets = {(u['bundle'], u['pathID']) for u in unread}
        self.absent = {(a['cab'], a['pathID']) for a in manifest['absent']}
        self.spines = {}
        records = {(p['kind'], p['key']): self.load(f'{p["kind"]}/{p["key"]}.json', p['fnv1a64']) for p in manifest['prefabs']}
        if legacy in files:
            sources = self.load('legacy/sources.json')
            self.legacy(self.load(legacy, sources['fnv1a64']), sources, manifest['resource'], records)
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

    def scene_heights(self, table, resource):
        rows = table['levels']
        expect(list(table) == ['resource', 'levels'] and table['resource'] == resource and rows
               and increasing([row['level'] for row in rows]), 'scene_heights.json: resource or level list')
        for row in rows:
            key = row['level']
            expect(list(row) == ['level', 'bundle', 'md5', 'height'] and re.fullmatch(r'[\w-]+(?:/[\w-]+)*', key)
                   and row['bundle'] == f'scenes/{key}/{Path(key).name}.ab'
                   and re.fullmatch('[0-9a-f]{32}', row['md5']), f'{key}: scene provenance')
            expect(HEX8.fullmatch(row['height']), f'{key}: scene height bits')
            height, = struct.unpack('>f', bytes.fromhex(row['height']))
            expect(math.isfinite(height) and height >= 0, f'{key}: scene height')
        self.n['scene heights'] = len(rows)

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

    def legacy(self, index, sources, resource, records):
        expect(index['resource'] == sources['resource'] == resource, 'legacy: resource version differs')
        refs = set()
        for key, objects in records.items():
            if key[0] in ('bake', 'spine'):
                continue
            bundle = self.bundles[key]
            for _, kind, data in objects:
                if kind not in ('Torappu.Battle.MeshAnimator', 'Torappu.Battle.MeshChangeableAnimator'):
                    continue
                fields = [f[1] for f in self.trees[kind][3]]
                file, pid = data[fields.index('_animation')]
                if not pid:
                    continue
                rows = [v for i, t, v in objects if i == pid and t == 'Animation']
                expect(not file and len(rows) == 1, f'{key}: expected one local Animation')
                for file, pid in [rows[0][2], *rows[0][3]]:
                    if pid:
                        refs.add((self.externals[bundle][file - 1] if file else bundle, pid))
        pins, bundles = sources['pins'], sources['bundles']
        expect(set(bundles) == {c['source'] for c in index['clips']}
               and {k for k in pins if not k.endswith('.idx')} == set(bundles.values())
               and sum(k.endswith('.idx') for k in pins) == 1, 'legacy: missing or unused sources')
        for name, (size, digest) in pins.items():
            expect(type(size) is int and size > 0 and re.fullmatch('[0-9a-f]{64}', digest), f'legacy: bad pin {name}')
        for group in ('clips', 'missing'):
            keys = [(c['source'], c['pathID']) for c in index[group]]
            expect(increasing(keys) and set(keys) <= refs, f'legacy: unexpected or duplicate {group}')
            refs.difference_update(keys)
            self.n['legacy ' + group] = len(keys)
        expect(not refs, f'legacy: unaccounted references: {refs}')
        expect(all(set(row) == {'source', 'pathID'} for row in index['missing']), 'legacy: guessed missing data')
        for clip in index['clips']:
            where = f'legacy: {clip["source"]} {clip["pathID"]}'
            def value(bits):
                self.bits([bits], where)
                n = struct.unpack('>f', bytes.fromhex(bits))[0]
                expect(math.isfinite(n), f'{where}: non-finite value')
                return n
            lo, hi = value(clip['first']), value(clip['last'])
            expect(lo <= hi and value(clip['sampleRate']) > 0 and clip['name'] and clip['wrapMode'] in (0, 1, 2, 4, 8)
                   and increasing(clip['paths']), f'{where}: clip metadata')
            seen = set()
            for c in clip['curves']:
                channel = c['path'], c['kind']
                expect(c['path'] in clip['paths'] and channel not in seen and c['keys'], f'{where}: channel')
                seen.add(channel)
                width = {'Rotation': 4, 'Position': 3, 'Scale': 3, 'Euler': 3}[c['kind']]
                times = []
                for t, v, left, right, mode, a, b in c['keys']:
                    times.append(value(t))
                    expect(mode in range(4), f'{where}: weighted mode')
                    for i, vector in enumerate((v, left, right, a, b)):
                        expect(len(vector) == width, f'{where}: vector dimension')
                        for x in vector:
                            # Unity holds a value up to the next key by an infinite slope.
                            # The left slope of the first key is never read.
                            first = i == 1 and len(times) == 1 and x == 'ff800000'
                            if not first and (i not in (1, 2) or x != '7f800000'):
                                value(x)
                expect(increasing(times) and lo <= times[0] <= times[-1] <= hi, f'{where}: key times')

    @staticmethod
    def action_sources(index, sources, resource):
        rows, pins = sources['effects'], sources['pins']
        expect(resource == sources['resource'] and rows and set(index) == {'effects', 'whitelist'}
               and index['effects'] == {k: r.get('steps', []) for k, r in rows.items()},
               'actions: version or effect list differs')
        expect({name for name in pins if not name.endswith('.idx')} == {r['bundle'] for r in rows.values()}
               and sum(k.endswith('.idx') for k in pins) == 1, 'actions: missing or unused source')
        for name, (size, digest) in pins.items():
            expect(type(size) is int and size > 0 and re.fullmatch('[0-9a-f]{64}', digest), f'actions: bad pin {name}')
        for key, row in rows.items():
            scripts, children = row['scripts'], row['children']
            # Only these can be without a child: an emitter with an empty list creates nothing (3398D10, 3398264).
            named = sum(s in EMITTERS - {'LineEffectEmitterDynamic', 'OnPlayEmitter', 'OnFinishEmitter'} for s in scripts)
            if not children and 'SwitchableWhenContainsEquipment' in scripts:
                named -= 1
            steps = row.get('steps', [])
            expect(isinstance(steps, list) and [step['$type'] for step in steps] ==
                   [s for s in scripts if s in ('EffectRandomRotate', 'EmitterRandomGroup')]
                   and (not steps or 'ParticleEffect' in scripts),
                   f'actions: battle steps differ for {key}')
            for step in steps:
                if step['$type'] == 'EmitterRandomGroup':
                    flags = ['_selfExcluded', '_dontCheckOwner', '_useMainEffectPos', '_finishEffectWhenSelfFinish']
                    expect(len(steps) == 1 and children and children == step.get('_effectPickFrom')
                           and set(step) == {'$type', '_effectPickFrom', *flags}
                           and all(type(step[f]) is bool for f in flags), f'actions: invalid random group for {key}')
                    continue
                expect(not children, f'actions: rotation with emitter children for {key}')
                flags = ['_ignoreOwnerValid', '_rotateYFlipLOrR'] + [f'_rotateAlong{a}Axis' for a in 'XYZ']
                angles = [f'_{m}RotateAngleAlong{a}Axis' for a in 'XYZ' for m in ('min', 'max')]
                expect(set(step) == {'$type', *flags, *angles} and all(type(step[f]) is bool for f in flags)
                       and all(type(step[f]) is float and math.isfinite(step[f]) for f in angles),
                       f'actions: invalid rotation fields for {key}')
            # 33B30B0/32B4 read the aura radius; 33B310C/31F4/3318 write only the effect's local scale.
            expect(key and isinstance(children, list) and all(k in rows and not rows[k].get('steps') for k in children)
                   and named <= len(children) and bool(children) <= bool(EMITTERS & set(scripts))
                   and sum(s in ROOTS for s in scripts) == 1
                   and ('EffectData_Projectile' not in scripts or 'ProjectileEffect' in scripts)
                   and set(scripts) <= COSMETIC | ROOTS | EMITTERS | {'FollowMountPoint', 'OnPlayAudioPlayer',
                                                                       'FollowTileHeight', 'EffectData_Projectile', 'EffectData_Advanced',
                                                                       'SyncEffectScaleWithAuraRangeRadius',
                                                                       'EffectRandomRotate'},
                   f'actions: unverified component or missing child of {key}')
        TopologicalSorter({k: r['children'] for k, r in rows.items()}).prepare()

    def actions(self, index, sources, resource, records):
        self.action_sources(index, sources, resource)
        rows = sources['effects']
        whitelist = {}
        for (kind, key), record in records.items():
            if kind not in ('skin', 'enemy', 'token', 'character'):
                continue
            for _, name, values in record:
                if name == 'Torappu.Battle.CharacterSkinHooker':
                    pairs = [f[1] for f in self.trees[name][3]].index('_replaceEffectPairs')
                    if kind == 'skin' and '#' in key:
                        # Optional routes belong to the selected skin, not the default action index.
                        self.n['alternate effect pairs'] += len(values[pairs])
                    else:
                        expect(all(a == b or a not in rows or visual_redirect(rows, a, b) for a, b in values[pairs]),
                               f'actions: unverified replacement in {key}')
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
                # Some alternate bakes have mounts but explicitly empty event tables on every face.
                if '#' in where and not bake['events'] and bake['mountPoints']:
                    self.n['Spine clips with events but empty skin bake table'] += 1
                    continue
                expect(baked.get(name) == keys.get(name), f'{where} {face} {name}: baked {baked.get(name)}, .skel {keys.get(name)}')
                self.n['events compared'] += 1


if __name__ == '__main__':
    if len(sys.argv) != 2:
        raise SystemExit(__doc__)
    print('ok', dict(sorted(Check(Path(sys.argv[1])).n.items())))
