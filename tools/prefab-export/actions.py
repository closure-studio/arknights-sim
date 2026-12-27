"""Export only the non-random, fixed action effects of this batch, not a global index.

    actions.py APK PULLED PREFAB_DATA KEY [KEY ...]
"""
import json
from pathlib import Path
import sys

from export import Bundle, Bundles, KEY, check_environment, dumps, fnv1a64


def routing(root, manifest, keys):
    schema = json.loads((root / 'schema.json').read_bytes())
    fields = {s['type']: [f[1] for f in s['tree'][3]] for s in schema}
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


def export(apk, pulled, root, keys):
    check_environment()
    bundles = Bundles(apk, pulled)
    manifest = json.loads((root / 'manifest.json').read_bytes())
    if manifest['resource'] != bundles.resource:
        raise ValueError('bundle and prefab versions differ')
    whitelist = routing(root, manifest, keys)
    if whitelist:
        keys.add('common_empty')  # BattleController.CreateEffect, 26E24E8
    scripts = bundles.scripts()
    effects = {}
    for key in sorted(keys):
        if not KEY.fullmatch(key):
            raise ValueError(f'invalid effect key: {key!r}')
        path = f'dyn/battle/prefabs/effects/{key}.prefab'
        name = bundles.index.holder[path]
        data = bundles.read(name)
        if data is None:
            raise ValueError(f'{name}: {bundles.missing[name]}')
        bundle = Bundle(name, data, scripts)
        owner = bundle.roots[path]
        components = [p for p in bundle.hierarchy(owner) if bundle.script(p)]
        # 33830C4: accepting an unseen behaviour as cosmetic would change the RNG stream.
        if len(components) != 1 or bundle.types[components[0]] not in (
                'Torappu.Battle.Effects.ParticleEffect', 'Torappu.Battle.Effects.EmptyEffect'):
            raise ValueError(f'{key}: require a simple effect without extra behaviours')
        effect = bundle.trees[components[0]]
        if (effect['m_GameObject']['m_PathID'] != owner or not effect['m_Enabled']
                or effect.get('_randomPlayDelay') or effect['_subFXDelayConfigs']):
            raise ValueError(f'{key}: require an enabled root without random delays or subeffects')
        effects[key] = []
        print(key, name, *bundles.pins[name])
    target = root / 'actions' / 'effect_index.json'
    target.parent.mkdir(exist_ok=True)
    with target.open('x', encoding='utf-8') as file:
        print(dumps(dict(effects=effects, whitelist=whitelist)), file=file)


if __name__ == '__main__':
    if len(sys.argv) < 5:
        raise SystemExit(__doc__)
    export(Path(sys.argv[1]), Path(sys.argv[2]), Path(sys.argv[3]), set(sys.argv[4:]))
