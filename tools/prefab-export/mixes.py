"""Export SkeletonDataAsset crossfades alongside an existing prefab_data, without rewriting it."""
import argparse
import hashlib
import json
import struct
from collections import defaultdict
from pathlib import Path

from export import Bundle, Bundles, SKELETON_DATA, check_environment, context, dumps, fnv1a64, lines, members


def duration(value):
    if not (0 <= value < 2**31 and (value * 2.0**32).is_integer()):
        raise ValueError(f'expected a nonnegative mix duration representable in FP, got {value}')
    return struct.pack('>f', value).hex()


def settings(asset, names):
    if asset['skeletonDataModifiers']:
        raise ValueError('skeletonDataModifiers can change the animation set')
    pairs = {}
    # FillStateData 9428DD0–8E4C short circuits empty names. SetMix 93FD798 replaces an earlier pair.
    for i, source in enumerate(asset['fromAnimation']):
        if source == '':
            continue
        target = asset['toAnimation'][i]
        if target == '':
            continue
        if source not in names or target not in names:
            raise ValueError(f'no such animation in this skeleton: {source!r} -> {target!r}')
        pairs[source, target] = duration(asset['duration'][i])
    return {'defaultMix': duration(asset['defaultMix']),
            'mixes': [{'from': a, 'to': b, 'duration': d} for (a, b), d in pairs.items()]}


def project(bundles, sources, scripts, root, name, records):
    with context(name):
        data = bundles.read(name)
        if data is None:
            if next(bundles.candidates(name), None):
                raise ValueError(bundles.missing[name])
            return
        size, digest = bundles.pins[name]
        if f'{name} {size} {digest}' not in sources:
            raise ValueError('bundle digest differs from the original projection')
        selected = {int(r['key'].rsplit('_', 1)[1]) for r in records}
        bundle = Bundle(name, data, scripts, selected)
        for row in records:
            key = row['key']
            with context(key):
                raw = (root / 'spine' / f'{key}.json').read_bytes()
                record = json.loads(raw)
                pid = record['skeletonDataAsset']['pathID']
                if (fnv1a64(raw) != row['fnv1a64'] or key != f'{bundle.cab}_{pid}'
                        or bundle.types[pid] != SKELETON_DATA):
                    raise ValueError('skeleton reference or digest differs from manifest')
                yield key, {'key': key, 'fnv1a64': row['fnv1a64'],
                            **settings(bundle.trees[pid], {a[0] for a in record['animations']})}


def sources(pins, root, manifest):
    paths = {'bundles.txt': pins}
    if 'skin_bundles.txt' in manifest['source']:
        paths['skin_bundles.txt'] = root / 'skin_bundles.txt'
    result = set()
    for name, path in paths.items():
        listing = path.read_bytes()
        if hashlib.sha256(listing).hexdigest() != manifest['source'][name]:
            raise ValueError(f'{path}: digest differs from the manifest')
        result.update(listing.decode().splitlines())
    return result


def export(apk, pulled, pins, root):
    check_environment()
    manifest = json.loads((root / 'manifest.json').read_bytes())
    bundles = Bundles(apk, pulled)
    if bundles.resource != manifest['resource']:
        raise ValueError('resource does not match the existing manifest')
    pinned = sources(pins, root, manifest)
    scripts = bundles.scripts()
    wanted = defaultdict(list)
    for row in manifest['prefabs']:
        if row['kind'] == 'spine':
            wanted[row['bundle']].append(row)
    rows = {}
    for name, records in wanted.items():
        rows.update(project(bundles, pinned, scripts, root, name, records))
    body = members([('resource', dumps(bundles.resource)), ('unavailable', dumps(sorted(bundles.missing))),
                    ('spines', lines(dumps(rows[key]) for key in sorted(rows)))])
    with (root / 'spine_mix.json').open('xb') as out:
        out.write(body)
    print(f'{len(rows)} skeletons; {len(bundles.missing)} unavailable bundles: {sorted(bundles.missing)}')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('apk', 'pulled', 'pins', 'root'):
        parser.add_argument(arg, type=Path)
    export(**vars(parser.parse_args()))
