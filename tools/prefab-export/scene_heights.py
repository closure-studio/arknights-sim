"""Export baked Tile._height from shipped scenes into an existing prefab_data directory.

    scene_heights.py SCENES HOT_UPDATE_LIST LEVELS PREFAB_DATA
"""
import argparse
import hashlib
import json
import math
from pathlib import Path
import struct

import UnityPy
from bundles import context, md4
from export import check_environment, dumps, fnv1a64, lines, members


# Map._InitTilesAndWidgets 296637C–63E8 follows Map._tiles, not every Tile in the bundle.
def scene(data):
    script = md4(b'MapTorappu.BattleAssembly-CSharp.dll')
    (owner,) = [o for o in UnityPy.load(data).objects if o.type.name == 'MonoBehaviour'
                and o.serialized_type.script_id == script]
    grid = owner.read_typetree()['_tiles']
    tiles = []
    seen = set()
    for ref in grid['_tiles']:
        pid = ref['m_PathID']
        if ref['m_FileID'] or not pid or pid in seen:
            raise ValueError(f'expected distinct local tile references, got {ref}')
        seen.add(pid)
        tiles.append(owner.assets_file.objects[pid].read_typetree())
    return grid['_width'], grid['_height'], tiles


def highland(level, width, height, tiles):
    rows = level['map']
    if not width or not height or len(rows) != height or any(len(row) != width for row in rows) or len(tiles) != width * height:
        raise ValueError('scene dimensions do not match level')
    walls = set()
    for i, tile in enumerate(tiles):
        row, col = divmod(i, width)
        with context(f'tile[{row},{col}]'):
            index = rows[-1 - row][col]
            if not 0 <= index < len(level['tiles']):
                raise ValueError('invalid level tile index')
            spec = level['tiles'][index]
            kind = spec['heightType']
            if (kind not in (0, 1) or tile['_tileKey'] != spec['tileKey']
                    or any(tile['_data'][key] != spec[key] for key in ('tileKey', 'heightType'))):
                raise ValueError('tile key or height type differs from level')
            if tile['_locateHeightOffset'] != 0:
                raise ValueError('expected zero _locateHeightOffset')
            h = tile['_height']
            if not math.isfinite(h) or h < 0 or (not kind and h != 0):
                raise ValueError('expected finite nonnegative _height and zero on lowland')
            if kind:
                walls.add(struct.pack('>f', h).hex())
    if len(walls) != 1:
        raise ValueError('expected one highland height')
    return walls.pop()


def export(scenes, listing, levels, root):
    check_environment()
    manifest = root / 'manifest.json'
    original = manifest.read_bytes()
    info = json.loads(original)
    source = json.loads(listing.read_bytes())
    if source['versionId'] != info['resource']:
        raise ValueError('resource version differs from manifest')
    entries = {item['name']: item for item in source['abInfos']}
    records = []
    for path in sorted(scenes.rglob('*.ab')):
        bundle = path.relative_to(scenes).as_posix()
        with context(bundle):
            level = path.parent.relative_to(scenes / 'scenes').as_posix()
            if path.stem != path.parent.name:
                raise ValueError('expected a scene bundle named after its level')
            raw = path.read_bytes()
            entry = entries[bundle]
            if len(raw) != entry['abSize'] or hashlib.md5(raw).hexdigest() != entry['md5']:
                raise ValueError('size or MD5 differs from hot_update_list')
            spec = json.loads((levels / f'{level}.json').read_bytes())['mapData']
            records.append(dumps(dict(level=level, bundle=bundle, md5=entry['md5'], height=highland(spec, *scene(raw)))))
    if not records:
        raise ValueError('no scene bundles')
    data = members([('resource', dumps(info['resource'])), ('levels', lines(records))])
    if 'sceneHeights' in info or not original.startswith(b'{\n'):
        raise ValueError('expected a fresh export without sceneHeights')
    updated = b'{\n"sceneHeights":"' + fnv1a64(data).encode() + b'",' + original[1:]
    with (root / 'scene_heights.json').open('xb') as out:
        out.write(data)
    tmp = root / 'manifest.json.tmp'
    with tmp.open('xb') as out:
        out.write(updated)
    tmp.replace(manifest)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ('scenes', 'listing', 'levels', 'root'):
        parser.add_argument(arg, type=Path)
    export(**vars(parser.parse_args()))
