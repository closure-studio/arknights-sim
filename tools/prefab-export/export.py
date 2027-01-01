"""Export the battle prefabs, animation bakes and Spine timelines that the simulator reads to a prefab_data directory.

    export.py APK PULLED OUT

writes OUT/prefab_data and OUT/bundles.txt, or names the bundles that are neither in the APK nor in PULLED. README.md
describes the inputs, docs/STAGE.md the format.
"""
import argparse
import hashlib
import importlib.metadata
import json
import re
import struct
import sys
from collections import Counter
from pathlib import Path

import UnityPy
from UnityPy.files.SerializedFile import SerializedFile

import bake
import skel
from bundles import Bundles, context

HERE = Path(__file__).resolve().parent
TABLES = HERE.parents[1] / 'data'
SOURCES = {p.name: p for p in (
    HERE / 'enemies.txt', HERE / 'operators.txt', HERE / 'requirements.lock.txt',
    TABLES / 'levels/enemydata/enemy_database.json',
    *(TABLES / 'excel' / f'{name}_table.json' for name in ('battle_equip', 'character', 'skill', 'uniequip')))}
FORMAT = 'arknights-sim-prefab-data 1'

PREFIXES = {
    'enemy': 'dyn/battle/prefabs/enemies/',
    'tile': 'dyn/battle/prefabs/[uc]tiles/',
    'character': 'dyn/battle/prefabs/characters/',
    'token': 'dyn/battle/prefabs/[uc]tokens/',
    'skin': 'dyn/battle/prefabs/skins/character/',
    'skill': 'dyn/battle/prefabs/[uc]skills/',
    'module': 'dyn/battle/prefabs/[uc]equips/',
    'projectile': 'dyn/battle/prefabs/[uc]projectiles/',
    'globalbuff': 'dyn/battle/prefabs/[uc]globalbuffs/',
    'envsystem': 'dyn/battle/prefabs/[uc]envsystems/',
    'dynamicability': 'dyn/battle/prefabs/[uc]dynamicabilities/',
    'bake': 'dyn/gamedata/bakemuzzledata/',
}
TRAP_SKINS = 'dyn/battle/prefabs/skins/trap/'
# The records of a step may select projectiles and skeletons of the later ones.
STEPS = (('enemy', 'tile', 'character', 'token', 'globalbuff', 'envsystem', 'dynamicability'), ('skin',),
         ('skill', 'module'), ('projectile',), ('bake',))
KEY = re.compile(r'[\w-][\w.\[\]&# -]*', re.ASCII)
EXTERNAL = re.compile(r'archive:/(CAB-[0-9a-f]{32})/\1|Library/unity default resources')
PROJECTILE_FIELD = re.compile(r'\w*[pP]rojec\w*Keys?')  # also FakeProjectileConfig.logicProjecitleKey (sic)
SKELETON = 'Spine.Unity.SkeletonAnimation'
SKELETON_DATA = 'Spine.Unity.SkeletonDataAsset'
INTEGERS = {'SInt16', 'UInt16', 'UInt8', 'int', 'unsigned int', 'SInt64'}
INF = float('inf')
NULL = {'m_FileID': 0, 'm_PathID': 0}


def dumps(value):
    return json.dumps(value, separators=(',', ':'), ensure_ascii=False, allow_nan=False)


def lines(elements):
    return '[' + ','.join('\n' + e for e in elements) + '\n]'


def members(pairs):
    return ('{' + ','.join('\n' + dumps(k) + ':' + v for k, v in pairs) + '\n}\n').encode()


def fnv1a64(data):
    h = 0xcbf29ce484222325
    for b in data:
        h = ((h ^ b) * 0x100000001b3) & 0xffffffffffffffff
    return f'{h:016x}'


def check_environment():
    """Every name==version pin must be the installed version."""
    for line in SOURCES['requirements.lock.txt'].read_text('utf-8').splitlines():
        name, _, want = line.partition('==')
        have = importlib.metadata.version(name)
        if have != want:
            raise ValueError(f'{name}: expected version {want}, installed {have}')


def table(name):
    return json.loads(SOURCES[name].read_bytes())


def keys(name):
    found = SOURCES[name].read_text('utf-8').splitlines()
    if not found or found != sorted(set(found)) or not all(KEY.fullmatch(k) for k in found):
        raise ValueError(f'{name}: expected sorted unique prefab keys, one per line')
    return found


def scoped_enemies():
    """The game loads the bake of an enemy by its id, the record is named by its prefab key: both must agree."""
    enemies = keys('enemies.txt')
    prefabs = {e['key']: {v['enemyData']['prefabKey']['m_value'] for v in e['value']
                          if v['enemyData']['prefabKey']['m_defined']}
               for e in table('enemy_database.json')['enemies']}
    differ = {k: sorted(prefabs.get(k, ())) for k in enemies if prefabs.get(k) != {k}}
    if differ:
        raise ValueError(f'enemies.txt: expected enemy ids that are their only prefabKey, got {differ}')
    return enemies


def selection():
    """container path -> (kind, key) of what the lists and the game tables select."""
    out = {}

    def select(kind, key, path):
        out[PREFIXES[kind] + path] = kind, key

    characters, skills = table('character_table.json'), table('skill_table.json')
    equips, parts = table('uniequip_table.json')['charEquip'], table('battle_equip_table.json')
    for operator in keys('operators.txt'):
        with context(f'operators.txt: {operator}'):
            skin = f'{operator}_defaultskin'
            select('character', operator, f'{operator}.prefab')
            select('skin', skin, f'{operator}/defaultskin.prefab')
            select('bake', skin, f'character/{skin}.bytes')
            for skill in characters[operator]['skills']:
                # 452CCE8.
                for level in skills[skill['skillId']]['levels'] if skill['skillId'] else ():
                    key = skill['overridePrefabKey'] or level['prefabId']
                    select('skill', key, f'{key}.prefab')
            # A module without attributes has no row in the battle table.
            for equip in equips.get(operator, ()):
                for phase in parts.get(equip, {'phases': ()})['phases']:
                    for key in (part['resKey'] for part in phase['parts'] if part['resKey']):
                        select('module', key, f'{key}.prefab')
    for enemy in scoped_enemies():
        select('bake', enemy, f'enemy/{enemy}.bytes')
    return out


def local(ref):
    if ref['m_FileID'] != 0:
        raise ValueError(f'm_FileID: expected a local reference, got {ref}')
    return ref['m_PathID']


def encode(node, value, path, refs):
    """The positional encoding of a typetree value; appends its PPtr leaves to refs."""
    t = node.m_Type
    if t == 'float':
        bits = struct.pack('>f', value)
        # An infinite slope is how an AnimationCurve holds a value until the next key.
        if bits[0] & 0x7f == 0x7f and bits[1] & 0x80 and not (value in (INF, -INF) and path.endswith(('inSlope', 'outSlope'))):
            raise ValueError(f'{path}: non-finite float')
        return bits.hex()
    if t in INTEGERS or t in ('bool', 'string'):
        if type(value) is not {'bool': bool, 'string': str}.get(t, int):
            raise ValueError(f'{path}: expected {t}, got {value!r}')
        if t == 'string':
            value.encode()  # rejects the surrogates UnityPy puts for invalid UTF-8
        return value
    if node.m_Children and node.m_Children[0].m_Type == 'Array':
        element = node.m_Children[0].m_Children[1]
        return [encode(element, v, f'{path}[{i}]', refs) for i, v in enumerate(value)]
    # A struct without fields, such as an empty Blackboard, has no bytes.
    if type(value) is not dict or list(value) != [c.m_Name for c in node.m_Children] \
            or not node.m_Children and node.m_ByteSize:
        raise ValueError(f'{path}: node type {t!r} has no encoding')
    if t.startswith('PPtr<'):
        refs.append((path, value['m_FileID'], value['m_PathID']))
    return [encode(c, value[c.m_Name], f'{path}.{c.m_Name}', refs) for c in node.m_Children]


def tree_schema(node):
    return [node.m_Type, node.m_Name, node.m_MetaFlag, [tree_schema(c) for c in node.m_Children]]


def strings(value, found, projectiles):
    """Every string below value, and those under fields named like *ProjectileKey(s)."""
    if isinstance(value, str):
        found.add(value)
    elif isinstance(value, list):
        for v in value:
            strings(v, found, projectiles)
    elif isinstance(value, dict):
        for name, v in value.items():
            strings(v, found, projectiles)
            if PROJECTILE_FIELD.fullmatch(name) and isinstance(v, (str, list)):
                projectiles.update(s for s in ([v] if isinstance(v, str) else v) if isinstance(s, str) and s)


def text(tree):
    """The payload of a TextAsset, which UnityPy decodes with surrogateescape."""
    return tree['m_Script'].encode('utf-8', 'surrogateescape')


class Bundle:
    """One parsed bundle: its objects with their type keys and values."""

    def __init__(self, name, data, scripts, selected=None):
        self.name = name
        env = UnityPy.load(data)
        (archive,) = env.files.values()
        serialized = [(cab, f) for cab, f in archive.files.items() if isinstance(f, SerializedFile)]
        if len(serialized) != 1:
            raise ValueError(f'expected one serialized file, got {sorted(archive.files)}')
        ((self.cab, file),) = serialized
        self.resources = sorted(f for f in archive.files if f != self.cab)
        self.externals = [e.path for e in file.externals]
        for path in self.externals:
            if not EXTERNAL.fullmatch(path):
                raise ValueError(f'externals: expected {EXTERNAL.pattern}, got {path!r}')
        self.objects = dict(sorted(file.objects.items()))
        self.types, self.trees = {}, {}
        for pid, obj in self.objects.items():
            if selected is not None and pid not in selected:
                continue
            with context(f'object {pid} {obj.type.name}'):
                if not file._enable_type_tree or obj.serialized_type is None or obj.serialized_type.node is None:
                    raise ValueError('no serialized typetree nodes')
                script = self.script(pid)
                self.types[pid] = scripts.get(script, (None, f'md4:{script}'))[1] if script else obj.type.name
                self.trees[pid] = obj.read_typetree()
        self.roots = {}
        # Only one serialized file: env.container also resolves unrelated external preload pointers via cwd.
        for path, ptr in sorted(file.container.items()):
            if ptr.file_id != 0:
                raise ValueError(f'{path}: expected a local object')
            self.roots[path] = ptr.path_id

    def script(self, pid):
        obj = self.objects[pid]
        return obj.serialized_type.script_id.hex() if obj.type.name == 'MonoBehaviour' else None

    def linked_cab(self, ref):
        """The CAB of the file a PPtr points into; None for the built-in resources."""
        return EXTERNAL.fullmatch(self.externals[ref['m_FileID'] - 1])[1] if ref['m_FileID'] else self.cab

    def hierarchy(self, root):
        """Path IDs in GameObject, m_Component, m_Children order."""
        rows = []

        def visit(gid, parent, expected):
            if self.types[gid] != 'GameObject':
                raise ValueError(f'expected a GameObject at {gid}, got {self.types[gid]}')
            components = [local(c['component']) for c in self.trees[gid]['m_Component']]
            transforms = [c for c in components if self.types[c] in ('Transform', 'RectTransform')]
            if len(transforms) != 1 or expected not in (None, transforms[0]):
                raise ValueError(f'GameObject {gid}: expected one Transform, which its parent lists, got {transforms}')
            rows.append(gid)
            for c in components:
                if local(self.trees[c]['m_GameObject']) != gid:
                    raise ValueError(f'GameObject {gid}: component {c} points to another GameObject')
                rows.append(c)
            transform = self.trees[transforms[0]]
            if local(transform['m_Father']) != parent:
                raise ValueError(f'Transform {transforms[0]}: expected parent {parent}')
            for child in map(local, transform['m_Children']):
                visit(local(self.trees[child]['m_GameObject']), transforms[0], child)

        visit(root, 0, None)
        return rows


def chosen(path, paths):
    """The same for the records that a file names as kind/key, one per line."""
    containers = {record: name for name, record in everything(paths).items()}
    out = {}
    for line in path.read_text('utf-8').splitlines():
        kind, _, key = line.partition('/')
        if kind not in PREFIXES or not KEY.fullmatch(key):
            raise ValueError(f'{path.name}: expected kind/key, got {line!r}')
        if (kind, key) not in containers:
            raise ValueError(f'{path.name}: resource index has no {line!r}')
        out[containers[kind, key]] = kind, key
    return out


def everything(paths):
    """The same for every asset of these kinds, including alternate skins and their bakes."""
    out = {}
    for path in paths:
        for kind, prefix in (*PREFIXES.items(), ('skin', TRAP_SKINS)):
            if path.startswith(prefix):
                key = path[len(prefix):].rpartition('.')[0]
                # skins/character/<operator>/<skin>, bakemuzzledata/{character,enemy}/<key>
                out[path] = kind, key.replace('/', '_') if kind == 'skin' else key.rpartition('/')[2]
    if len(set(out.values())) != len(out):
        raise ValueError('two assets have the same record key')
    return out


class Export:
    def __init__(self, bundles, records=None, whole=False):
        self.bundles = bundles
        self.index = bundles.index
        self.scripts = bundles.scripts()
        self.only = records is not None
        self.whole = whole
        self.wanted = everything(self.index.holder) if whole else chosen(records, self.index.holder) if self.only else selection()
        for kind in () if self.only or whole else ('enemy', 'tile'):
            prefix = PREFIXES[kind]
            for path in filter(lambda p: p.startswith(prefix), self.index.holder):
                self.wanted[path] = kind, path[len(prefix):].removesuffix('.prefab')
        self.enemies = set(keys('enemies.txt'))
        self.schema = {}
        self.records = {}  # (kind, key) -> (bundle, bytes)
        self.unread = []
        self.externals = {}  # bundle -> its external files
        self.cabs = {}  # CAB -> bundle
        self.skeletons = {}  # (CAB, pathID) -> the records that refer to a SkeletonDataAsset not read yet
        self.custom_mixes, self.crossfades = set(), set()
        self.strings, self.projectiles = set(), set()
        self.parsed = Counter()

    def run(self):
        unknown = sorted(path for path in self.wanted if path not in self.index.holder)
        if unknown:
            raise ValueError(f'the resource index has no {unknown}')
        for step in STEPS:
            wanted = {self.index.holder[path] for path, (kind, _) in self.wanted.items() if kind in step}
            if 'projectile' in step:
                wanted |= self.index.under(PREFIXES['projectile'])
            for name in sorted(wanted - self.externals.keys()):
                self.load(name)
        # The skeletons of enemies have bundles of their own.
        for cab in sorted({cab for cab, _ in self.skeletons} - self.cabs.keys()):
            self.load(self.origin(cab))

    def origin(self, cab):
        """The unread bundle with this CAB, a name that no table lists. It is a dependency of those that link to it and
        of no other."""
        links = {name: any(cab in path for path in paths) for name, paths in self.externals.items()}
        names = set.intersection(*(self.index.dependencies[n] for n, links_to in links.items() if links_to))
        names -= self.externals.keys()
        names -= set().union(*(self.index.dependencies[n] for n, links_to in links.items() if not links_to))
        if len(names) != 1:
            raise ValueError(f'{cab}: expected one bundle that only its referrers depend on, got {sorted(names)}')
        return names.pop()

    def load(self, name):
        data = self.bundles.read(name)
        if data is None:
            return
        with context(name):
            bundle = Bundle(name, data, self.scripts)
            self.externals[name] = bundle.externals
            self.cabs[bundle.cab] = name
            self.extract(bundle)

    def extract(self, b):
        for file in b.resources:
            if not file.endswith('.resS'):
                raise ValueError(f'{file}: expected a .resS resource file next to the serialized file')
            self.unread.append({'bundle': b.name, 'pathID': None, 'file': file, 'type': 'resS', 'reason': 'resource-file'})
        owner, rows = {}, {}
        for path, root in b.roots.items():
            if b.types[root] != 'GameObject':
                continue
            with context(path):
                rows[path] = b.hierarchy(root)
                for pid in rows[path]:
                    if owner.setdefault(pid, path) != path:
                        raise ValueError(f'object {pid} is also in {owner[pid]}')
            if not path.startswith('dyn/battle/prefabs/'):
                self.skip(b, root, 'non-battle-container')

        decoded = set()
        # A projectile may name further ones of the same bundle.
        while pending := [p for p in b.roots if p in self.wanted and self.wanted[p] not in self.records]:
            for path in pending:
                kind, key = self.wanted[path]
                with context(path):
                    if kind == 'bake':
                        self.bake(b, key, b.roots[path])
                        decoded.add(b.roots[path])
                    else:
                        self.prefab(b, kind, key, rows[path], owner)
        for pid in sorted(pid for cab, pid in self.skeletons if cab == b.cab):
            with context(f'SkeletonDataAsset {pid}'):
                decoded.update((pid, self.spine(b, pid)))

        bakes = {root for path, root in b.roots.items() if path.startswith(PREFIXES['bake'])}
        for pid, kind in b.types.items():
            if pid in owner or pid in decoded:
                continue
            if kind == 'GameObject':
                raise ValueError(f'GameObject {pid}: unreachable from every container prefab root')
            # The readers must end at the last byte of these too, which checks them against more layouts.
            if kind == 'TextAsset':
                with context(f'TextAsset {pid} {b.trees[pid]["m_Name"]}'):
                    if pid in bakes:
                        bake.parse(text(b.trees[pid]))
                        self.parsed['bake'] += 1
                    elif '.skel' in b.trees[pid]['m_Name'].lower():
                        skel.parse(text(b.trees[pid]))
                        self.parsed['skel'] += 1
            self.skip(b, pid, 'assetbundle-index' if kind == 'AssetBundle' else 'outside-hierarchy')

    def skip(self, b, pid, reason):
        self.unread.append({'bundle': b.name, 'pathID': pid, 'file': None, 'type': b.types[pid], 'reason': reason})

    def prefab(self, b, kind, key, rows, owner):
        inside, container = set(rows), owner[rows[0]]
        selects = not self.only and not self.whole and (kind not in ('enemy', 'tile') or key in self.enemies)
        projectiles = set()
        encoded = []
        for pid in rows:
            tree = b.trees[pid]
            refs = []
            name, value = self.typed(b, pid, refs)
            encoded.append(dumps([pid, name, value]))
            for path, file, target in refs:
                # A target outside every hierarchy is in unread or the source of a bake or spine record; one inside
                # another hierarchy must be a record too.
                known = target == 0 or target in inside or target in b.objects and owner.get(target, container) in self.wanted
                if not known if file == 0 else target == 0 or not 1 <= file <= len(b.externals):
                    raise ValueError(f'{path}: PPtr [{file},{target}] is neither null, local nor external')
            if tree.get('m_Script') == NULL:
                self.skip(b, pid, 'null-script')
            if selects:
                strings(tree, self.strings, projectiles)
            if kind == 'skin' and name == 'Torappu.Battle.CharacterAnimator' and tree['_mixSettings']:
                self.custom_mixes.add(b.name)
            if name == SKELETON and (selects or self.whole or kind in ('token', 'skin')):
                ref = tree['skeletonDataAsset']
                self.skeletons.setdefault((b.linked_cab(ref), ref['m_PathID']), set()).add(f'{kind}/{key}')
        self.projectiles |= projectiles
        prefix = PREFIXES['projectile']
        self.wanted.update({f'{prefix}{p}.prefab': ('projectile', p) for p in projectiles})
        self.add(b, kind, key, (lines(encoded) + '\n').encode())

    def add(self, b, kind, key, data):
        if not KEY.fullmatch(key):
            raise ValueError(f'record key {key!r} does not match {KEY.pattern}')
        self.records[kind, key] = b.name, data

    def typed(self, b, pid, refs):
        """Encode a component and register its schema, including an inline local collider material."""
        obj, name, script = b.objects[pid], b.types[pid], b.script(pid)
        node, fields = obj.serialized_type.node, b.trees[pid]
        tree = tree_schema(node)
        value = encode(node, fields, f'{pid} {name}', refs)
        if name == 'CircleCollider2D' and not fields['m_Material']['m_FileID']:
            mid = local(fields['m_Material'])
            if mid:
                if b.types.get(mid) != 'PhysicsMaterial2D':
                    raise ValueError(f'{pid}: expected a local PhysicsMaterial2D at {mid}')
                material = b.objects[mid].serialized_type.node
                properties = {c.m_Name: c for c in material.m_Children}
                pair = [properties[k] for k in ('friction', 'bounciness')]
                i = next(i for i, c in enumerate(node.m_Children) if c.m_Name == 'm_Material')
                tree[3][i] = ['PhysicsMaterial2D', 'm_Material', 0, list(map(tree_schema, pair))]
                value[i] = [encode(c, b.trees[mid][c.m_Name], f'{mid}.{c.m_Name}', refs) for c in pair]
                name += '+PhysicsMaterial2D'
        entry = {'type': name, 'class': obj.type.name, 'script': script,
                 'assembly': self.scripts.get(script, (None,))[0], 'tree': tree}
        if self.schema.setdefault(name, entry) != entry:
            raise ValueError(f'{pid}: type {name} has two different schemas')
        return name, value

    def bake(self, b, key, pid):
        """bake/<key>.json; absent strings, vectors and tables fail, for the record has no null."""
        parsed = bake.parse(text(b.trees[pid]))
        faces, events, mounts = [], [], []
        for face, anim in (parsed['faces'] or {}).items():
            absent = [k for k in ('md5', 'mountPoints', 'events') if anim[k] is None]
            if absent:
                raise ValueError(f'face {face}: absent {absent}')
            faces.append(dumps({'face': face, 'md5': anim['md5'], 'skipZeroFrameUpdate': anim['skipZeroFrameUpdate']}))
            for name, line in anim['events'].items():
                if line['eventTime'] is None or line['events'] is None:
                    raise ValueError(f'face {face} animation {name}: absent eventTime or events')
                events.append(dumps([face, name, line['eventTime'], line['events']]))
            for name, points in anim['mountPoints'].items():
                for point, m in points.items():
                    if m['trsData'] is None:
                        raise ValueError(f'face {face} animation {name} mount point {point}: absent trsData')
                    mounts.append(dumps([face, name, point, m['bakedStepInterval'], m['frameCount'], m['trsData']]))
        if not faces:
            raise ValueError('no face in bakedAnimDatas')
        self.add(b, 'bake', key, members([
            ('asset', dumps({'name': b.trees[pid]['m_Name'], 'pathID': pid})),
            ('signature', dumps(parsed['signature'])), ('faces', lines(faces)),
            ('events', lines(events)), ('mountPoints', lines(mounts))]))

    def spine(self, b, pid):
        """spine/<CAB>_<pathID>.json: the durations and event keys of one SkeletonDataAsset's .skel."""
        asset = b.trees[pid]
        if b.types[pid] != SKELETON_DATA:
            raise ValueError(f'expected a {SKELETON_DATA}, got {b.types[pid]}')
        if asset['skeletonDataModifiers']:
            raise ValueError('skeletonDataModifiers: expected none, which would change the loaded data')
        if asset['defaultMix'] or any(asset['duration']):
            self.crossfades.add(b.name)
        source = local(asset['skeletonJSON'])
        name = b.trees[source]['m_Name']
        if b.types[source] != 'TextAsset':
            raise ValueError(f'skeletonJSON {name!r}: expected a TextAsset')
        binary = '.skel' in name.lower()  # the test of GetSkeletonData
        parsed = (skel.parse if binary else skel.parse_json)(text(b.trees[source]))
        names = [a for a, _, _ in parsed['animations']]
        if len(names) != len(set(names)):
            raise ValueError('duplicate animation name')
        animations = [dumps([a, f'{d:08x}', [[f'{t:08x}', e] for t, e in events]]) for a, d, events in parsed['animations']]
        self.add(b, 'spine', f'{b.cab}_{pid}', members([
            ('skeletonDataAsset', dumps({'name': asset['m_Name'], 'pathID': pid})),
            ('skeletonJSON', dumps({'name': name, 'pathID': source})),
            ('hash', dumps(parsed['hash'])), ('version', dumps(parsed['version'])),
            ('animations', lines(animations))]))
        del self.skeletons[b.cab, pid]
        return source

    def check(self):
        """Fails on whatever was selected and not read; only a missing skeleton leaves a usable directory."""
        absent = {self.origin(cab) for cab, _ in self.skeletons if cab not in self.cabs}
        problems = []
        if not self.whole:  # main names the missing bundles
            problems += sorted(f'{name}: not in the APK nor in the pulled files' for name in self.bundles.missing.keys() - absent)
            problems += sorted(f'{kind} {key}: selected, but no bundle has it' for kind, key in self.wanted.values()
                               if (kind, key) not in self.records)
        problems += sorted(f'{cab} {pid}: read too early for {sorted(users)}'
                           for (cab, pid), users in self.skeletons.items() if cab in self.cabs)
        prefix = PREFIXES['projectile']
        named = {s for s in self.strings if f'{prefix}{s}.prefab' in self.index.holder}
        if named != self.projectiles and not self.whole:
            problems.append(f'projectiles that only a field name or only a string selects: {sorted(named ^ self.projectiles)}')
        if problems:
            raise ValueError('\n'.join(problems))

    def write(self, out):
        absent = [dumps({'cab': cab, 'pathID': pid, 'type': SKELETON_DATA, 'bundle': self.origin(cab),
                         'referencedBy': sorted(users)}) for (cab, pid), users in sorted(self.skeletons.items())]
        pins = ''.join(f'{name} {size} {digest}\n' for name, (size, digest) in sorted(self.bundles.pins.items()))
        pins = f'resource {self.bundles.resource}\nlibil2cpp.so sha256 {self.bundles.library()}\n{pins}'.encode()
        source = {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in SOURCES.items()}
        source['bundles.txt'] = hashlib.sha256(pins).hexdigest()
        schema = (lines(dumps(self.schema[t]) for t in sorted(self.schema)) + '\n').encode()
        self.unread.sort(key=lambda u: (u['bundle'], u['reason'], u['file'] if u['pathID'] is None else u['pathID']))
        unread = (lines(map(dumps, self.unread)) + '\n').encode()
        manifest = members([
            ('format', dumps(FORMAT)),
            ('resource', dumps(self.bundles.resource)),
            ('source', dumps(dict(sorted(source.items())))),
            ('schema', dumps(fnv1a64(schema))),
            ('bundles', lines(dumps({'name': name, 'externals': e}) for name, e in sorted(self.externals.items()))),
            ('zeroMixBundles', dumps(sorted(self.custom_mixes - self.crossfades))),
            ('unread', dumps(fnv1a64(unread))),
            ('absent', lines(absent)),
            ('prefabs', lines(dumps({'kind': kind, 'key': key, 'bundle': name, 'fnv1a64': fnv1a64(data)})
                              for (kind, key), (name, data) in sorted(self.records.items()))),
        ])
        files = {f'{kind}/{key}.json': data for (kind, key), (_, data) in self.records.items()}
        files |= {'schema.json': schema, 'unread.json': unread, 'manifest.json': manifest}
        for name, data in files.items():
            path = out / 'prefab_data' / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        (out / 'bundles.txt').write_bytes(pins)


def main():
    cli = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    cli.add_argument('apk', type=Path)
    cli.add_argument('pulled', type=Path, help='files pulled from Bundles/ of the device, under their own names')
    cli.add_argument('out', type=Path, help='a new directory')
    some = cli.add_mutually_exclusive_group()
    some.add_argument('--records', type=Path, help='only these records, as kind/key lines')
    some.add_argument('--all', action='store_true', help='every battle prefab, bake and skeleton, including skins')
    args = cli.parse_args()
    if args.out.exists():
        raise SystemExit(f'{args.out}: expected a new path')
    check_environment()
    bundles = Bundles(args.apk, args.pulled)
    export = Export(bundles, args.records, args.all)
    try:
        export.run()
        export.check()
    except ValueError as exc:
        raise SystemExit(str(exc)) from exc
    finally:
        for name, state in sorted(bundles.missing.items()):
            print(f'to pull: {name} ({state})', file=sys.stderr)
    export.write(args.out)
    print(f'{len(export.externals)} bundles; records {dict(sorted(Counter(k for k, _ in export.records).items()))}; '
          f'unread {dict(sorted(Counter(u["reason"] for u in export.unread).items()))}; '
          f'schema {len(export.schema)} types; also parsed {dict(sorted(export.parsed.items()))}')


if __name__ == '__main__':
    main()
