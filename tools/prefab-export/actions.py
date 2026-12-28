"""Export only verified cosmetic effects for unit actions, not a global index.

    actions.py APK PULLED PREFAB_DATA KEY [KEY ...]
"""
import json
from graphlib import TopologicalSorter
from pathlib import Path
import sys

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
                    if kind not in ('enemy', 'token') or key in whitelist:
                        raise ValueError(f'{key}: ambiguous effect whitelist')
                    whitelist[key] = allowed
    return whitelist


def inspect(bundle, path, key):
    owner = bundle.roots[path]
    scripts, children = [], []
    roots = 0
    for pid in bundle.hierarchy(owner):
        if not bundle.script(pid):
            continue
        name, tree = bundle.types[pid], bundle.trees[pid]
        root = tree['m_GameObject']['m_PathID'] == owner
        if not tree['m_Enabled'] or tree.get('_randomPlayDelay') or tree.get('_subFXDelayConfigs'):
            raise ValueError(f'{key}: disabled or delayed {name}')
        if root and name in ('Torappu.Battle.Effects.ParticleEffect', 'Torappu.Battle.Effects.EmptyEffect'):
            roots += 1
        elif root and name == 'Torappu.Battle.Effects.OnPlayEmitter':
            if tree['_preDelay'] != 0 or not isinstance(tree['_effects'], list) or not tree['_effects']:
                raise ValueError(f'{key}: require immediate emitter with named children')
            children.extend(tree['_effects'])
        elif not (root and name == 'Torappu.Battle.Effects.FollowMountPoint'
                  or not root and name == 'Torappu.Fx.FxUVTweener'):
            raise ValueError(f'{key}: unsupported component or placement: {name}')
        scripts.append(name.rsplit('.', 1)[-1])
    if roots != 1:
        raise ValueError(f'{key}: require one enabled root effect')
    return dict(bundle=bundle.name, scripts=scripts, children=children)


def closure(bundles, keys):
    scripts = bundles.scripts()
    parsed, rows = {}, {}
    pending = list(keys)
    while pending:
        key = pending.pop()
        if not isinstance(key, str) or not KEY.fullmatch(key):
            raise ValueError(f'invalid effect key: {key!r}')
        if key in rows:
            continue
        # Only the resource lookup folds case, not routing or the action key.
        path = f'dyn/battle/prefabs/effects/{key.lower()}.prefab'
        name = bundles.index.holder.get(path)
        if not name:
            raise ValueError(f'{key}: missing effect prefab')
        if name not in parsed:
            data = bundles.read(name)
            if data is None:
                raise ValueError(f'{name}: {bundles.missing[name]}')
            if len(bundles.listed[name]['md5']) != 32:
                raise ValueError(f'{name}: missing bundle digest')
            parsed[name] = Bundle(name, data, scripts)
        rows[key] = inspect(parsed[name], path, key)
        pending.extend(rows[key]['children'])
    TopologicalSorter({k: r['children'] for k, r in rows.items()}).prepare()
    return dict(sorted(rows.items()))


def export(apk, pulled, root, keys):
    check_environment()
    bundles = Bundles(apk, pulled)
    manifest = json.loads((root / 'manifest.json').read_bytes())
    if manifest['resource'] != bundles.resource:
        raise ValueError('bundle and prefab versions differ')
    rows = closure(bundles, set(keys) | {'common_empty'})  # whitelist fallback, 26E24E8
    whitelist = routing(root, manifest, rows)
    # 3398BF0: only after checking every child may an emitter be folded to no battle steps.
    index = dict(effects={key: [] for key in rows}, whitelist=whitelist)
    sources = dict(resource=bundles.resource, pins=dict(sorted(bundles.pins.items())), effects=rows)
    target = root / 'actions'
    target.mkdir()
    (target / 'sources.json').write_text(json.dumps(sources, indent=2) + '\n', encoding='utf-8')
    (target / 'effect_index.json').write_text(dumps(index) + '\n', encoding='utf-8')


if __name__ == '__main__':
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    export(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), sys.argv[4:])
