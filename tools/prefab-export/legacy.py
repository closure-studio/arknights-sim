"""Export legacy AnimationClips referenced by MeshAnimators in an existing export.

    legacy.py APK PULLED PREFAB_DATA
"""
from collections import defaultdict
import json
from pathlib import Path
import struct
import sys

import UnityPy
from export import Bundles, check_environment, dumps, fnv1a64, lines, members

# The derived one switches renderers (26B6D88). Its clips are those of the other (26B68A4).
MESHES = 'Torappu.Battle.MeshAnimator', 'Torappu.Battle.MeshChangeableAnimator'


def mounts(objects, mesh, root):
    """Animation paths of explicit mounts and the first active renderer (26A9ED4)."""
    transforms = {v['m_GameObject'][1]: pid for pid, (t, v) in objects.items() if t == 'Transform'}
    points = [v[1] for k, v in mesh.items() if k.startswith('_specialPoint') or k in
              ('_muzzleTransform', '_hitTransform', '_headTransform', '_graphicFootTransform')]
    def ancestors(pid):
        for _ in range(len(transforms) + 1):
            if not pid:
                return
            tr = objects[pid][1]
            yield tr['m_GameObject'][1]
            pid = tr['m_Father'][1]
        raise ValueError(f'cyclic transform hierarchy at {pid}')

    for t, v in objects.values():
        if not t.endswith('Renderer'):
            continue
        pid = transforms[v['m_GameObject'][1]]
        chain = list(ancestors(pid))
        if mesh['m_GameObject'][1] in chain and all(objects[go][1]['m_IsActive'] for go in chain):
            points.append(pid)
            break
    paths = set()
    for pid in points:
        names = []
        for go in ancestors(pid):
            if go == root:
                paths.add('')
                paths.update('/'.join(reversed(names[i:])) for i in range(len(names)))
                break
            names.append(objects[go][1]['m_Name'])
    return paths


def references(root, manifest):
    data = (root / 'schema.json').read_bytes()
    if fnv1a64(data) != manifest['schema']:
        raise ValueError('schema digest differs from the manifest')
    fields = {s['type']: [f[1] for f in s['tree'][3]] for s in json.loads(data)}
    externals = {b['name']: b['externals'] for b in manifest['bundles']}
    wanted, owners = defaultdict(set), set()
    for row in manifest['prefabs']:
        if row['kind'] in ('bake', 'spine'):
            continue
        data = (root / row['kind'] / (row['key'] + '.json')).read_bytes()
        if not any(mesh.encode() in data for mesh in MESHES):
            continue
        if fnv1a64(data) != row['fnv1a64']:
            raise ValueError(f'{row["key"]}: prefab digest differs from the manifest')
        objects = {pid: (t, dict(zip(fields[t], v, strict=True))) for pid, t, v in json.loads(data)}
        for t, mesh in objects.values():
            if t not in MESHES or mesh['_animation'] == [0, 0]:
                continue
            file, pid = mesh['_animation']
            if file or objects[pid][0] != 'Animation':
                raise ValueError(f'{row["key"]}: expected a local Animation')
            anim = objects[pid][1]
            paths = mounts(objects, mesh, anim['m_GameObject'][1])
            bundle = row['bundle']
            owners.add(bundle)
            for file, pid in [anim['m_Animation'], *anim['m_Animations']]:
                if pid:
                    source = externals[bundle][file - 1] if file else bundle
                    wanted[source, pid].update(paths)
    return wanted, owners


def bits(x):
    return struct.pack('>f', x).hex()


def curve(row, kind):
    c = row['curve']
    keys = []
    for key in c['m_Curve']:
        def vector(name):
            return [bits(key[name][axis]) for axis in ('xyzw' if kind == 'Rotation' else 'xyz')]
        keys.append([bits(key['time']), vector('value'), vector('inSlope'), vector('outSlope'),
                     key['weightedMode'], vector('inWeight'), vector('outWeight')])
    return dict(path=row['path'], kind=kind, pre=c['m_PreInfinity'], post=c['m_PostInfinity'],
                order=c['m_RotationOrder'], keys=keys)


def clip(tree, points):
    kinds = ('Position', 'Rotation', 'Scale', 'Euler')
    if not tree['m_Legacy'] or tree['m_Compressed'] or tree['m_Events'] or any(
            v for k, v in tree.items() if k.endswith('Curves') and k[2:-6] not in (*kinds, 'Float')):
        raise ValueError(f'{tree["m_Name"]}: require uncompressed legacy curves without events')
    times, paths, curves = [], set(), []
    # Renderer visibility contributes to AnimationClip.length (26AC2A0) without moving a mount.
    for row in tree['m_FloatCurves']:
        if row['classID'] != 25 or row['attribute'] != 'm_Enabled':
            raise ValueError(f'{tree["m_Name"]}: require Renderer.m_Enabled for a float curve')
        times.extend(k['time'] for k in row['curve']['m_Curve'])
    for kind in kinds:
        for row in tree[f'm_{kind}Curves']:
            paths.add(row['path'])
            times.extend(k['time'] for k in row['curve']['m_Curve'])
            if row['path'] in points:
                curves.append(curve(row, kind))
    return dict(name=tree['m_Name'], wrapMode=tree['m_WrapMode'], sampleRate=bits(tree['m_SampleRate']),
                first=bits(min(times, default=0.)), last=bits(max(times, default=0.)), paths=sorted(paths), curves=curves)


def export(apk, pulled, root):
    check_environment()
    bundles = Bundles(apk, pulled)
    manifest = json.loads((root / 'manifest.json').read_bytes())
    if manifest['resource'] != bundles.resource:
        raise ValueError('bundle and prefab versions differ')
    wanted, owners = references(root, manifest)
    clips, origins = {}, {}
    # The index names dependencies, not their CABs. Only a matching CAB and path ID resolve an external.
    candidates = owners.union(*(bundles.index.dependencies[name] for name in owners))
    for name in sorted(candidates):
        data = bundles.read(name)
        if data is None:
            continue
        for obj in UnityPy.load(data).objects:
            if obj.type.name != 'AnimationClip':
                continue
            cab = obj.assets_file.name
            for source in (name, f'archive:/{cab}/{cab}'):
                ref = source, obj.path_id
                if ref not in wanted:
                    continue
                if ref in clips or origins.setdefault(source, name) != name:
                    raise ValueError(f'{ref}: duplicate clip or CAB')
                clips[ref] = clip(obj.read_typetree(), wanted[ref])
    def rows(refs):
        return lines(dumps(dict(source=s, pathID=p, **clips.get((s, p), {}))) for s, p in sorted(refs))
    index = members([('resource', dumps(bundles.resource)), ('clips', rows(clips)),
                     ('missing', rows(wanted.keys() - clips.keys()))])
    pins = {k: v for k, v in sorted(bundles.pins.items()) if k.endswith('.idx') or k in origins.values()}
    sources = dict(resource=bundles.resource, pins=pins, bundles=dict(sorted(origins.items())), fnv1a64=fnv1a64(index))
    target = root / 'legacy'
    target.mkdir()
    (target / 'sources.json').write_text(json.dumps(sources, indent=2) + '\n', encoding='utf-8')
    (target / 'clips.json').write_bytes(index)
    print(f'{len(clips)} clips; {len(wanted) - len(clips)} missing')


if __name__ == '__main__':
    if len(sys.argv) != 4:
        raise SystemExit(__doc__)
    export(*map(Path, sys.argv[1:]))
