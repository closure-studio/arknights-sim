"""Export or extend the verified cosmetic effects for unit actions, not a global index.

    actions.py APK PULLED PREFAB_DATA [KEY ...] [--keys-file FILE] [--verify]
    actions.py APK PULLED PREFAB_DATA --all DATA
    actions.py APK PULLED PREFAB_DATA --skins

With --all: every effect that the prefabs or the tables and levels in DATA name. With --skins: every effect that an
alternate skin puts in the place of another. What cannot be verified is left out, as without this export, and listed
with its reason, the most frequent first.
"""
import argparse
import ctypes
import gc
import hashlib
import json
import os
import re
from collections import Counter
from graphlib import CycleError, TopologicalSorter
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from time import monotonic

from check import Check, COSMETIC, ROOTS, visual_redirect
from export import Bundle, Bundles, KEY, check_environment, dumps, fnv1a64


def prefab(key):
    """Only the resource lookup folds case, not routing or the action key."""
    return f'dyn/battle/prefabs/effects/{key.lower()}.prefab'


def referenced(root, data, holder):
    """Every string of the battle data that is the key of an effect."""
    files = [f for f in root.glob('*/*.json') if f.parent.name not in ('actions', 'legacy', 'bake', 'spine')]
    files += [data / 'buff_table.json', *data.glob('battle/**/*.json'), *data.glob('levels/**/*.json')]
    words = set()
    for file in files:
        words.update(re.findall(rb'"([\w-][\w.\[\]&# -]*)"', file.read_bytes()))
    return {key for key in map(bytes.decode, words) if prefab(key) in holder}


class Progress:
    def __init__(self, phase, effects, bundles):
        self.phase, self.effects, self.bundles = phase, effects, bundles
        self.start = monotonic()
        self.next = 0

    def show(self, done, count, name):
        now = monotonic()
        if now < self.next:
            return
        self.next = now + 3
        elapsed = now - self.start
        eta = f'{elapsed * (self.bundles - count) / count:.0f}s' if count else '?'
        counts = (f'prefabs {count}/{self.bundles}' if self.phase == 'routing' else
                  f'effects {done}/{self.effects}, bundles {count}/{self.bundles}')
        print(f'{self.phase}: {counts}, elapsed {elapsed:.0f}s, ETA {eta}, {name}', file=sys.stderr, flush=True)


def routing(root, manifest):
    """The effect whitelists, the effects that a default skin replaces, and what the alternate skins put for others."""
    data = (root / 'schema.json').read_bytes()
    if fnv1a64(data) != manifest['schema']:
        raise ValueError('schema digest differs from the manifest')
    fields = {s['type']: [f[1] for f in s['tree'][3]] for s in json.loads(data)}
    whitelist, replaced, skins = {}, {}, set()
    progress = Progress('routing', 0, len(manifest['prefabs']))
    for number, row in enumerate(manifest['prefabs']):
        kind, key = row['kind'], row['key']
        if kind not in ('skin', 'enemy', 'token', 'character'):
            continue
        progress.show(0, number, key)
        data = (root / kind / f'{key}.json').read_bytes()
        if fnv1a64(data) != row['fnv1a64']:
            raise ValueError(f'{key}: prefab digest differs from the manifest')
        for _, name, values in json.loads(data):
            # The index verifies literal keys. An alternate skin may redirect the same key only when equipped.
            if name == 'Torappu.Battle.CharacterSkinHooker':
                pairs = values[fields[name].index('_replaceEffectPairs')]
                if kind == 'skin' and '#' in key:
                    skins.update(new for _, new in pairs if new)
                else:
                    for old, new in pairs:
                        if old != new:
                            replaced.setdefault(old, set()).add(new)
            elif name == 'Torappu.Battle.EmptyAnimator':
                allowed = values[fields[name].index('_effectWhiteList')]
                if allowed:
                    if kind not in ('enemy', 'token') or key in whitelist or not all(allowed):
                        raise ValueError(f'{key}: ambiguous effect whitelist')
                    whitelist[key] = allowed
    return whitelist, replaced, skins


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
        # ProjectileEffect also rotates only its own transform (33B7FD8 → 9A1EA44 → 9C8D2C8, 33B8004).
        # 33B91EC: the disabled source only initializes two transform lists, not an effect behaviour.
        # 33B91DC: the advanced one is a height and a list of transforms, without a method of its own.
        data = [f'Torappu.Battle.Effects.Data.EffectData_{kind}' for kind in ('Projectile', 'Advanced')]
        if root and name in data and not tree['m_Enabled']:
            continue
        if not tree['m_Enabled']:
            raise ValueError(f'{key}: disabled {name}')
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
        elif root and name == 'Torappu.Battle.Effects.EmitterRandomGroup':
            # 338C5A8: optional self dice, then Uniform in the original order, including duplicates.
            picks = tree['_effectPickFrom']
            if not isinstance(picks, list) or not picks or not all(isinstance(k, str) and k for k in picks):
                raise ValueError(f'{key}: require named random group children')
            children.extend(picks)
            step = {'$type': scripts[-1], '_effectPickFrom': picks}
            for field in ('_selfExcluded', '_dontCheckOwner', '_useMainEffectPos', '_finishEffectWhenSelfFinish'):
                step[field] = bool(tree[field])
            steps.append(step)
        elif root and name in ('Torappu.Battle.Effects.OnPlayEmitter', 'Torappu.Battle.Effects.OnPlayEmitterIf',
                               'Torappu.Battle.Effects.OnFinishEmitter'):
            # 3399750 gates the same children (33992D4). Pre-delay is Unity WaitForSeconds (3398BDC,
            # 3399570) before the same _DoEmit (33995A0); closure still requires draw-free children.
            if not isinstance(tree['_effects'], list):
                raise ValueError(f'{key}: require emitter with named children')
            children.extend(tree['_effects'])
        elif root and name in ('Torappu.Battle.Effects.SwitchableEffectByModeIndex',
                               'Torappu.Battle.Effects.SwitchableWhenContainsEquipment'):
            # 33ACBC4 and 33B03C4 select by mode or equipment; gather all candidates (33AC8EC, 33B0D2C).
            if scripts[-1] == 'SwitchableEffectByModeIndex':
                options = [item['effectId'] for item in tree['_optionalEffects']]
            else:
                options = [item['hookEffectKey'] for item in tree['_equipmentEffectHookSchemas']]
            if not all(isinstance(k, str) and k for k in options):
                raise ValueError(f'{key}: require named switch effects')
            children.extend(options)
        elif root and name == 'Torappu.Battle.Effects.SwitchableWhenContainsBuff':
            # 33AFEAC/33AFF64/33B0038: a buff gates the single gathered child; closure checks its draws.
            hook = tree['_hookEffect']
            if not isinstance(hook, str) or not hook:
                raise ValueError(f'{key}: require a named hook effect')
            children.append(hook)
        elif root and name == 'Torappu.Battle.Effects.SwitchableBackEffect':
            # Both creation paths (33A8B8C, 33A8EC0) use the single child of GatherEffects (33A8F74).
            back = tree['_backEffect']
            if not isinstance(back, str) or not back:
                raise ValueError(f'{key}: require a named back effect')
            children.append(back)
        elif root and name in ('Torappu.Battle.Effects.SwitchableRightEffect', 'Torappu.Battle.Effects.SwitchableLREffectVarDir'):
            # 33AE8B0/33AEB44 and 33AD480/33AD510: a single child on the right.
            right = tree['_rightEffect']
            if not isinstance(right, str) or not right:
                raise ValueError(f'{key}: require a named right effect')
            children.append(right)
        elif root and name == 'Torappu.Battle.Effects.YuS3EffectBehaviour':
            # 33A4824 lays this child on every tile of the row or column of the owner, without a draw (33A4FF8 gathers it).
            grid = tree['_effectEachGrid']
            if not isinstance(grid, str) or not grid:
                raise ValueError(f'{key}: require a named grid effect')
            children.append(grid)
        elif root and name == 'Torappu.Battle.Effects.YuS3EffectWithEdgeBehaviour':
            # 33A56EC: every frame of Unity it lays these by where the owner stands. Gathered in this order (33A6AE4).
            sides = [tree[f] for f in ('_effectVerticalWhenAtWorldRight', '_effectVerticalWhenAtWorldLeft', '_effectWhenHorizontal',
                                       '_effectEdgeWhenHorizontalLeft', '_effectEdgeWhenHorizontalRight',
                                       '_effectEdgeWhenVerticalWorldLeftUp', '_effectEdgeWhenVerticalWorldLeftDown',
                                       '_effectEdgeWhenVerticalWorldRightUp', '_effectEdgeWhenVerticalWorldRightDown')]
            if not all(isinstance(k, str) and k for k in sides):
                raise ValueError(f'{key}: require named edge effects')
            children.extend(sides)
        elif root and name == 'Torappu.Battle.Effects.SwitchableEffectByFaceDirection':
            # 33ABF30 selects by the direction of the owner, without a draw. Gathered in this order (33AC570).
            faces = [tree[f] for f in ('_upEffect', '_downEffect', '_leftEffect')]
            if not all(isinstance(k, str) for k in faces) or not any(faces):
                raise ValueError(f'{key}: require named direction effects')
            children.extend(k for k in faces if k)
        elif root and name == 'Torappu.Battle.Effects.SwitchableThreeFaceEffect':
            # 33AF41C selects by the face of the owner, without a draw. 33AF870 gathers these in order, and needs both.
            faces = [tree[f] for f in ('_upEffect', '_downEffect')]
            if not all(isinstance(k, str) and k for k in faces):
                raise ValueError(f'{key}: require both named face effects')
            children.extend(faces)
        elif root and name == 'Torappu.Battle.Effects.Act38sideSwitchableEffect':
            # 338678C/679C select by type and level, not RNG. Gather every candidate (3386584).
            if not tree['_effectSettings']:
                raise ValueError(f'{key}: require named firework children')
            children.extend(s['effectKey'] for s in tree['_effectSettings'])
        elif root and name in ('Torappu.Battle.Effects.RandomEmitter', 'Torappu.Battle.Effects.SwitchableEffectByBuffStackCnt'):
            # RandomEmitter 339EF7C uses Unity time and RNG; 33AB8D8/33AB9F8 selects one child by buff count only.
            if not isinstance(tree['_effect'], str) or not tree['_effect']:
                raise ValueError(f'{key}: require a named emitter child')
            children.append(tree['_effect'])
        elif root and name == 'Torappu.Battle.Effects.SwitchableMultiEffectByBuffStackCnt':
            # 33ADB4C–33ADD2C: first matching stack count, not RNG. GatherEffects (33AE01C) includes
            # the optional transition (33AE790) before every nonempty candidate; closure checks all of them.
            keys = [tree['_switchEffect'], *(item['effect'] for item in tree['_effects'])]
            if not all(isinstance(k, str) for k in keys) or not any(keys):
                raise ValueError(f'{key}: require named stack effects')
            children.extend(k for k in keys if k)
        elif root and name == 'Torappu.Battle.Effects.LineEffectEmitterDynamic':
            # 3394200, 33949CC: every frame of Unity it lays these (3396B7C) between two units.
            children.extend(tree[f] for f in ('_startEffect', '_midEffect', '_endEffect', '_effectGeneratedOnTargetIfFinish',
                                              '_effectGeneratedOnSourceIfFinish') if tree[f])
        elif not (root and name in ('Torappu.Battle.Effects.FollowMountPoint',
                                    'Torappu.Battle.Effects.FollowTileHeight',  # 33913C0/339171C: visual offset only.
                                    'Torappu.Battle.Effects.SyncEffectScaleWithAuraRangeRadius',
                                    'Torappu.Battle.Effects.OnPlayAudioPlayer')):
            raise ValueError(f'{key}: unsupported component or placement: {name}')
    if 'EffectData_Projectile' in scripts and 'ProjectileEffect' not in scripts:
        raise ValueError(f'{key}: require a projectile effect for projectile data')
    if roots != 1:
        raise ValueError(f'{key}: require one enabled root effect')
    row = dict(bundle=bundle.name, scripts=scripts, children=children)
    if steps:
        group = len(steps) == 1 and steps[0].get('_effectPickFrom') == children
        if not particle or particle['_delayToPlay'] or particle['_randomPlayDelay'] or (children and not group):
            raise ValueError(f'{key}: require immediate particle rotation or one random group')
        row['steps'] = steps
    return row


def read_bundle(bundles, name):
    if len(bundles.listed[name]['md5']) != 32:
        raise ValueError(f'{name}: missing bundle digest')
    data = bundles.read(name)
    if data is None and next(bundles.candidates(name), None) is not None:
        raise ValueError(f'{name}: {bundles.missing[name]}')
    return data


def reusable_bundles(bundles, pins, old, verify):
    # Reuse proves the input bytes, not that today's inspect() would produce the same rows.
    reusable = set()
    counts = Counter(row['bundle'] for row in old.values())
    progress = Progress('hash', len(old), len(pins))
    done = 0
    for number, (name, pin) in enumerate(pins.items()):
        progress.show(done, number, name)
        done += counts[name]
        if bundles.listed.get(name, {}).get('abSize') != pin[0]:
            raise ValueError(f'{name}: recorded size differs from the listing')
        if name.endswith('.idx'):
            if list(bundles.pins[name]) != pin:
                raise ValueError(f'{name}: digest differs from the recorded pin')
        elif read_bundle(bundles, name) is None or (not verify and list(bundles.pins[name]) == pin):
            reusable.add(name)
    return reusable


def closure(bundles, keys, old, replaced, reusable, refused=None):
    """The rows of these keys and all their children. With `refused`, what fails goes there instead of ending the export."""
    rows, reasons = {}, {}
    for key, row in old.items():
        if not KEY.fullmatch(key) or bundles.index.holder.get(prefab(key)) != row['bundle']:
            raise ValueError(f'{key}: recorded bundle differs from the index')
        if row['bundle'] in reusable:
            rows[key] = row

    pending = (keys | old.keys()) - rows.keys()
    scripts = bundles.scripts() if pending else None
    bundle = None
    while pending:
        groups = {}
        for key in sorted(pending):
            if not KEY.fullmatch(key):
                reasons[key] = f'invalid effect key: {key!r}'
            elif name := bundles.index.holder.get(prefab(key)):
                groups.setdefault(name, []).append(key)
            else:
                reasons[key] = f'{key}: missing effect prefab'
        progress = Progress('parse', sum(map(len, groups.values())), len(groups))
        done, pending = 0, set()
        for number, (name, group) in enumerate(sorted(groups.items())):
            progress.show(done, number, name)
            done += len(group)
            if bundle is None or bundle.name != name:
                bundle = None
                gc.collect()  # release UnityPy's cycles before loading the next bundle
                try:
                    data = read_bundle(bundles, name)
                    if data is None:
                        raise ValueError(f'{name}: {bundles.missing[name]}')
                    bundle = Bundle(name, data, scripts)
                except ValueError as error:
                    reasons.update({key: f'{key}: {error}' for key in group})
                    continue
            for key in group:
                try:
                    rows[key] = inspect(bundle, prefab(key), key)
                except KeyError as error:
                    reasons[key] = f'{key}: missing {error}'
                except ValueError as error:
                    reasons[key] = str(error)
                else:
                    pending.update(rows[key]['children'])
        pending -= rows.keys() | reasons.keys()
    while True:
        bad = {}
        for key, row in rows.items():
            if any(not visual_redirect(rows, key, to) for to in replaced.get(key, ())):
                bad[key] = f'{key}: require draw-free default skin replacements'
            for child in row['children']:
                if child in reasons:
                    bad[key] = f'{key}: refused child {reasons[child]}'
                elif 'steps' in rows[child]:
                    bad[key] = f'{key}: emitter children must have no battle steps'
        if not bad:
            break
        for key, reason in bad.items():
            reasons[key] = reason
            del rows[key]
    graph = TopologicalSorter({k: r['children'] for k, r in rows.items()})
    try:
        graph.prepare()
    except CycleError:
        if refused is not None:
            raise
        blocked = set(rows)
        while ready := graph.get_ready():
            blocked.difference_update(ready)
            graph.done(*ready)
        for key in blocked:
            reasons[key] = f'{key}: cycle in effect children'
    if reasons and (refused is None or old.keys() & reasons.keys()):
        raise ValueError('\n'.join(reasons[key] for key in sorted(reasons)))
    if refused is not None:
        refused.update(reasons)
    return dict(sorted(rows.items()))


def render(resource, pins, rows, whitelist):
    # 3398BF0: only after checking every child may an emitter be folded to no battle steps.
    index = dict(effects={key: row.get('steps', []) for key, row in rows.items()}, whitelist=whitelist)
    sources = dict(resource=resource, pins=dict(sorted(pins.items())), effects=rows)
    return (json.dumps(sources, indent=2) + '\n').encode(), (dumps(index) + '\n').encode()


def export(apk, pulled, root, keys, data=None, skins=False, verify=False):
    check_environment()
    verify = verify or data is not None or skins
    if not verify:
        rules = hashlib.sha256()
        for name in ('actions.py', 'check.py', 'export.py', 'bundles.py'):
            rules.update(Path(__file__).with_name(name).read_bytes())
        print(f'incremental rules SHA-256 {rules.hexdigest()}; after rule changes run --verify before integration', flush=True)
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
    reusable = reusable_bundles(bundles, pins, old, verify)
    whitelist, replaced, redirected = routing(root, manifest)
    refused = None
    if data is not None:
        keys, refused = referenced(root, data, bundles.index.holder), {}
    elif skins:
        keys, refused = redirected, {}
    # Include the whitelist fallback (26E24E8).
    rows = closure(bundles, set(keys) | {'common_empty'}, old, replaced, reusable, refused)
    for name, pin in bundles.pins.items():
        if name in pins and list(pin) != pins[name]:
            raise ValueError(f'{name}: digest differs from the recorded pin')
    if before is not None:
        previous = {k: row for k, row in rows.items() if k in old}
        if render(bundles.resource, pins, previous, whitelist) != before:
            raise ValueError('actions: existing rows or routing would change')
    # A bundle of which every effect was refused is no source.
    used = {row['bundle'] for row in rows.values()}
    pins = {name: pin for name, pin in (pins | bundles.pins).items() if name in used or name.endswith('.idx')}
    output = render(bundles.resource, pins, rows, whitelist)
    if output != before:
        publish(target, files, output)
    if refused is not None:
        # The reason without the names of the effects on the way to it.
        causes = {key: 'missing bundle' if ' bytes' in reason else reason.rsplit(': ', 1)[-1] for key, reason in refused.items()}
        count = Counter(causes.values())
        print(f'{len(rows)} effects exported, {len(refused)} refused')
        for key in sorted(refused, key=lambda key: (-count[causes[key]], causes[key], key)):
            print(count[causes[key]], causes[key], refused[key], sep='\t')


def publish(target, files, output):
    # Two independent renames can leave a mixed pair on SIGKILL. Exchange whole directories on Linux.
    with TemporaryDirectory(dir=target.parent) as tmp:
        staged = Path(tmp) / 'actions'
        staged.mkdir()
        for file, data in zip(files, output):
            (staged / file.name).write_bytes(data)
        if not target.exists():
            staged.rename(target)
            return
        if target.is_symlink() or set(target.iterdir()) != set(files) or not all(f.is_file() for f in files):
            raise ValueError(f'{target}: expected only the two action files')
        renameat2 = ctypes.CDLL(None, use_errno=True).renameat2
        if renameat2(-100, os.fsencode(staged), -100, os.fsencode(target), 2):  # AT_FDCWD, RENAME_EXCHANGE
            raise OSError(ctypes.get_errno(), os.strerror(ctypes.get_errno()), target)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('apk', type=Path)
    parser.add_argument('pulled', type=Path)
    parser.add_argument('root', type=Path)
    parser.add_argument('keys', nargs='*')
    parser.add_argument('--keys-file', type=Path)
    parser.add_argument('--verify', action='store_true', help='reinspect recorded effects before integration')
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument('--all', type=Path, dest='data')
    mode.add_argument('--skins', action='store_true')
    args = parser.parse_intermixed_args()
    if args.data or args.skins:
        if args.keys or args.keys_file:
            parser.error('cannot combine --all or --skins with named keys')
    elif args.keys_file:
        args.keys.extend(k for k in args.keys_file.read_text('utf-8').splitlines() if k)
    elif not args.keys and not args.verify:
        parser.error('name keys or use --verify, --all or --skins')
    try:
        export(args.apk, args.pulled, args.root, args.keys, args.data, args.skins, args.verify)
    except ValueError as error:
        sys.exit(str(error))
