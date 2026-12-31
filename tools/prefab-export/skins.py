"""Append indexed # skins, bakes, projectiles and skeletons to a pinned full export.

    skins.py APK PULLED BUNDLES_TXT PREFAB_DATA [UNIT ...]

UNIT limits the skin packs (including their bakes); omit to finish all remaining packs.
"""
import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

import mixes
from export import Bundles, Export, check_environment, dumps, fnv1a64, lines, members


class Skins(Export):
    def __init__(self, bundles, manifest, units):
        super().__init__(bundles, whole=True)
        self.mixes = {}
        existing = {(r['kind'], r['key']) for r in manifest['prefabs']}
        skins = {key for path, (kind, key) in self.wanted.items() if kind == 'skin' and '#' in key
                 and (not units or path.split('/')[-2] in units)}
        self.wanted = {path: (kind, key) for path, (kind, key) in self.wanted.items()
                       if '#' in key and (kind == 'projectile' or key in skins) and (kind, key) not in existing}

    def spine(self, bundle, pid):
        source = super().spine(bundle, pid)
        key = f'{bundle.cab}_{pid}'
        record = json.loads(self.records['spine', key][1])
        self.mixes[key] = mixes.settings(bundle.trees[pid], {a[0] for a in record['animations']})
        return source


def export(apk, pulled, pins, root, units):
    check_environment()
    manifest = json.loads((root / 'manifest.json').read_bytes())
    bundles = Bundles(apk, pulled)
    pinned = mixes.sources(pins, root, manifest)
    if bundles.resource != manifest['resource']:
        raise ValueError('resource differs from the manifest')
    x = Skins(bundles, manifest, units)
    if not x.wanted:
        raise ValueError('no new skins selected')
    for name in sorted({bundles.index.holder[p] for p in x.wanted}):
        x.load(name)
    if bundles.missing or x.skeletons or set(x.wanted.values()) - x.records.keys():
        raise ValueError(f'incomplete export: {bundles.missing}, unresolved skeletons {x.skeletons}, '
                         f'missing records {set(x.wanted.values()) - x.records.keys()}')

    original = {r['name']: r['externals'] for r in manifest['bundles']}
    new = x.externals.keys() - original.keys()
    for name, externals in x.externals.items():
        if original.setdefault(name, externals) != externals:
            raise ValueError(f'{name}: changed external references')
    added = set()
    for name, (size, digest) in bundles.pins.items():
        line = f'{name} {size} {digest}'
        if name in new and name.startswith('skinpack/'):
            added.add(line)
        elif line not in pinned:
            raise ValueError(f'{name}: not pinned or changed bundle')
    added.update(line for line in pinned if line.startswith('skinpack/'))
    listing = ''.join(line + '\n' for line in sorted(added)).encode()
    manifest['source']['skin_bundles.txt'] = hashlib.sha256(listing).hexdigest()
    manifest['bundles'] = [{'name': name, 'externals': e} for name, e in sorted(original.items())]
    manifest['zeroMixBundles'] = sorted(set(manifest['zeroMixBundles']) | (x.custom_mixes - x.crossfades))

    def checked(name):
        data = (root / f'{name}.json').read_bytes()
        if fnv1a64(data) != manifest[name]:
            raise ValueError(f'{name}.json: digest differs from the manifest')
        return json.loads(data)

    schema = {s['type']: s for s in checked('schema')}
    for name, entry in x.schema.items():
        if schema.setdefault(name, entry) != entry:
            raise ValueError(f'{name}: schema changed')
    # Bakes in shared bundles were previously catalogued as unread TextAssets.
    decoded = {(name, json.loads(data)['asset']['pathID']) for (kind, _), (name, data) in x.records.items()
               if kind == 'bake'}
    unread = [r for r in checked('unread') if (r['bundle'], r['pathID']) not in decoded]
    unread.extend(r for r in x.unread if r['bundle'] in new)
    unread.sort(key=lambda r: (r['bundle'], r['reason'], r['file'] if r['pathID'] is None else r['pathID']))
    mix = json.loads((root / 'spine_mix.json').read_bytes())
    files = {'skin_bundles.txt': listing}
    for (kind, key), (bundle, data) in sorted(x.records.items()):
        name = f'{kind}/{key}.json'
        if (root / name).exists():
            raise ValueError(f'{name}: refusing to replace an existing record')
        files[name] = data
        digest = fnv1a64(data)
        manifest['prefabs'].append(dict(kind=kind, key=key, bundle=bundle, fnv1a64=digest))
        if kind == 'spine':
            mix['spines'].append(dict(key=key, fnv1a64=digest, **x.mixes[key]))
    manifest['prefabs'].sort(key=lambda r: (r['kind'], r['key']))
    mix['spines'].sort(key=lambda r: r['key'])
    for name, rows in [('unread', unread), ('schema', [schema[k] for k in sorted(schema)])]:
        body = (lines(map(dumps, rows)) + '\n').encode()
        manifest[name] = fnv1a64(body)
        files[f'{name}.json'] = body
    for name, obj in [('spine_mix', mix), ('manifest', manifest)]:
        files[f'{name}.json'] = members((k, lines(map(dumps, v)) if k in ('prefabs', 'bundles', 'absent', 'spines')
                                        else dumps(v)) for k, v in obj.items())
    with TemporaryDirectory(dir=root) as tmp:
        for name, data in files.items():
            path = Path(tmp) / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(data)
        for name in files:
            (Path(tmp) / name).replace(root / name)
    print(f'{len(new)} packs, added {Counter(k for k, _ in x.records)}')


if __name__ == '__main__':
    cli = argparse.ArgumentParser(description=__doc__)
    for arg in ('apk', 'pulled', 'pins', 'root'):
        cli.add_argument(arg, type=Path)
    cli.add_argument('units', nargs='*')
    export(**vars(cli.parse_args()))
