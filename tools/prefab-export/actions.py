"""Export or extend the verified cosmetic effects for unit actions, not a global index.

    actions.py APK PULLED PREFAB_DATA KEY [KEY ...]
"""
import gc
import json
from graphlib import TopologicalSorter
from pathlib import Path
import sys
from tempfile import TemporaryDirectory

from check import Check, COSMETIC, ROOTS
from export import Bundle, Bundles, KEY, check_environment, dumps, fnv1a64


def routing(root, manifest, keys):
    data = (root / 'schema.json').read_bytes()
    if fnv1a64(data) != manifest['schema']:
        raise ValueError('schema digest differs from the manifest')
    fields = {s['type']: [f[1] for f in s['tree'][3]] for s in json.loads(data)}
    whitelist = {}
    for row in manifest['prefabs']:
        kind, key = row['kind'], row['key']
        if kind not in ('skin', 'enemy', 'token', 'character'):
            continue
        data = (root / kind / f'{key}.json').read_bytes()
        if fnv1a64(data) != row['fnv1a64']:
            raise ValueError(f'{key}: prefab digest differs from the manifest')
        for _, name, values in json.loads(data):
            if name == 'Torappu.Battle.CharacterSkinHooker':
                pairs = values[fields[name].index('_replaceEffectPairs')]
                if any(old in keys and old != new for old, new in pairs):
                    raise ValueError(f'{key}: selected effect requires skin replacement')
            elif name == 'Torappu.Battle.EmptyAnimator':
                allowed = values[fields[name].index('_effectWhiteList')]
                if allowed:
                    if kind not in ('enemy', 'token') or key in whitelist or not all(allowed):
                        raise ValueError(f'{key}: ambiguous effect whitelist')
                    whitelist[key] = allowed
    return whitelist


def inspect(bundle, path, key):
    owner = bundle.roots[path]
    scripts, children, steps = [], [], []
    particle = None
    roots = 0
    for pid in bundle.hierarchy(owner):
        if not bundle.script(pid):
            continue
        name, tree = bundle.types[pid], bundle.trees[pid]
        scripts.append(name.rsplit('.', 1)[-1])
        if scripts[-1] in COSMETIC:
            continue
        root = tree['m_GameObject']['m_PathID'] == owner
        # A delay is a coroutine of Unity on its clock (33807E0, 33818AC, 339859C) and a random one draws from
        # UnityEngine.Random (3380770, 9A1EA44): no stream and no coroutine of the battle hears of either.
        if not tree['m_Enabled']:
            raise ValueError(f'{key}: disabled {name}')
        if name == 'Torappu.Battle.Effects.ProjectileEffect' and (tree['_randomAngle'] or tree['_delayToPlay']):
            raise ValueError(f'{key}: random or delayed {name}')
        if root and name in {f'Torappu.Battle.Effects.{r}' for r in ROOTS}:
            roots += 1
            if name == 'Torappu.Battle.Effects.ParticleEffect':
                particle = tree
        elif root and name == 'Torappu.Battle.Effects.EffectRandomRotate':
            # 338C060 consumes randomTrivial on play, once per enabled axis in XYZ order.
            step = {'$type': scripts[-1], '_ignoreOwnerValid': bool(tree['_ignoreOwnerValid']),
                    '_rotateYFlipLOrR': bool(tree['_rotateYFlipLOrR'])}
            for axis in 'XYZ':
                flag = f'_rotateAlong{axis}Axis'
                step[flag] = bool(tree[flag])
                for limit in ('min', 'max'):
                    field = f'_{limit}RotateAngleAlong{axis}Axis'
                    step[field] = tree[field]
            steps.append(step)
        elif root and name in ('Torappu.Battle.Effects.OnPlayEmitter', 'Torappu.Battle.Effects.OnFinishEmitter'):
            # OnFinish 33981B4/824C/82D8/8310 only varies placement, not selection or battle RNG.
            # GatherEffects 33983BC takes every child; closure rejects children with battle steps.
            delayed = scripts[-1] == 'OnPlayEmitter' and tree['_preDelay'] != 0
            if delayed or not isinstance(tree['_effects'], list) or not tree['_effects']:
                raise ValueError(f'{key}: require immediate emitter with named children')
            children.extend(tree['_effects'])
        elif root and name == 'Torappu.Battle.Effects.Act38sideSwitchableEffect':
            # 338678C/679C select by type and level, not RNG. Gather every candidate (3386584).
            if not tree['_effectSettings']:
                raise ValueError(f'{key}: require named firework children')
            children.extend(s['effectKey'] for s in tree['_effectSettings'])
        elif root and name == 'Torappu.Battle.Effects.RandomEmitter':
            # _DoEmit 339EF7C: a coroutine of Unity, too, and places from UnityEngine.Random (9A1EA6C).
            if not tree['_effect']:
                raise ValueError(f'{key}: require a random emitter with a named child')
            children.append(tree['_effect'])
        elif root and name == 'Torappu.Battle.Effects.LineEffectEmitterDynamic':
            # 3394200, 33949CC: every frame of Unity it lays these (3396B7C) between two units.
            children.extend(tree[f] for f in ('_startEffect', '_midEffect', '_endEffect', '_effectGeneratedOnTargetIfFinish',
                                              '_effectGeneratedOnSourceIfFinish') if tree[f])
        elif not (root and name in ('Torappu.Battle.Effects.FollowMountPoint',
                                    'Torappu.Battle.Effects.OnPlayAudioPlayer')):
            raise ValueError(f'{key}: unsupported component or placement: {name}')
    if roots != 1:
        raise ValueError(f'{key}: require one enabled root effect')
    row = dict(bundle=bundle.name, scripts=scripts, children=children)
    if steps:
        if not particle or particle['_delayToPlay'] or particle['_randomPlayDelay'] or children:
            raise ValueError(f'{key}: require immediate particle rotation without children')
        row['steps'] = steps
    return row


def closure(bundles, keys, old):
    scripts = bundles.scripts()
    parsed, rows = {}, {}
    # Only the resource lookup folds case, not routing or the action key.
    prefab = lambda key: f'dyn/battle/prefabs/effects/{key.lower()}.prefab'
    pending = sorted(keys | old.keys(), key=lambda key: (bundles.index.holder.get(prefab(key), ''), key))
    while pending:
        key = pending.pop()
        if not isinstance(key, str) or not KEY.fullmatch(key):
            raise ValueError(f'invalid effect key: {key!r}')
        if key in rows:
            continue
        path = prefab(key)
        name = bundles.index.holder.get(path)
        if not name:
            raise ValueError(f'{key}: missing effect prefab')
        if key in old and old[key]['bundle'] != name:
            raise ValueError(f'{key}: recorded bundle differs from the index')
        if name not in parsed:
            parsed.clear()  # one bundle at a time: together they do not fit in 3 GB
            gc.collect()
            if len(bundles.listed[name]['md5']) != 32:
                raise ValueError(f'{name}: missing bundle digest')
            data = bundles.read(name)
            # Reuse a verified row only for an absent bundle, never for a mismatched copy.
            if data is None and next(bundles.candidates(name), None) is not None:
                raise ValueError(f'{name}: {bundles.missing[name]}')
            parsed[name] = Bundle(name, data, scripts) if data is not None else None
        if parsed[name] is None:
            if key not in old:
                raise ValueError(f'{name}: {bundles.missing[name]}')
            rows[key] = old[key]
        else:
            rows[key] = inspect(parsed[name], path, key)
        pending.extend(rows[key]['children'])
    TopologicalSorter({k: r['children'] for k, r in rows.items()}).prepare()
    for key, row in rows.items():
        if any('steps' in rows[child] for child in row['children']):
            raise ValueError(f'{key}: emitter children must have no battle steps')
    return dict(sorted(rows.items()))


def render(resource, pins, rows, whitelist):
    # 3398BF0: only after checking every child may an emitter be folded to no battle steps.
    index = dict(effects={key: row.get('steps', []) for key, row in rows.items()}, whitelist=whitelist)
    sources = dict(resource=resource, pins=dict(sorted(pins.items())), effects=rows)
    return (json.dumps(sources, indent=2) + '\n').encode(), (dumps(index) + '\n').encode()


def export(apk, pulled, root, keys):
    check_environment()
    bundles = Bundles(apk, pulled)
    manifest = json.loads((root / 'manifest.json').read_bytes())
    if manifest['resource'] != bundles.resource:
        raise ValueError('bundle and prefab versions differ')
    target = root / 'actions'
    files = (target / 'sources.json', target / 'effect_index.json')
    before = None
    pins, old = {}, {}
    if target.exists():
        before = tuple(file.read_bytes() for file in files)
        sources, index = map(json.loads, before)
        Check.action_sources(index, sources, bundles.resource)
        pins, old = sources['pins'], sources['effects']
        if not bundles.pins.keys() <= pins.keys() or 'common_empty' not in old:
            raise ValueError('actions: missing recorded index or whitelist fallback')
        for name, (size, _) in pins.items():
            if bundles.listed[name]['abSize'] != size:
                raise ValueError(f'{name}: recorded size differs from the listing')
    rows = closure(bundles, set(keys) | {'common_empty'}, old)  # whitelist fallback, 26E24E8
    for name, pin in bundles.pins.items():
        if name in pins and list(pin) != pins[name]:
            raise ValueError(f'{name}: digest differs from the recorded pin')
    whitelist = routing(root, manifest, rows)
    if before is not None:
        previous = {k: row for k, row in rows.items() if k in old}
        if render(bundles.resource, pins, previous, whitelist) != before:
            raise ValueError('actions: existing rows or routing would change')
    output = render(bundles.resource, pins | bundles.pins, rows, whitelist)
    with TemporaryDirectory(dir=root) as tmp:
        for file, data in zip(files, output):
            (Path(tmp) / file.name).write_bytes(data)
        target.mkdir(exist_ok=True)
        for file in files:
            (Path(tmp) / file.name).replace(file)


if __name__ == '__main__':
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    export(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4:])
