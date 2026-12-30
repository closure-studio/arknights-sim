"""Fetch the bundles that `export.py --all` needs from the device: adb pull on the test server, then parallel rsync.

    pull.py APK PULLED [PREFAB_DATA]

Reads SERVER_SSH_HOST, SERVER_SSH_PORT, SERVER_SSH_USER and SSH_PASSWORD from the environment. The device is only read.
PULLED gets the resource list and index of the device and every bundle that neither it nor the APK has in that version,
so a second run continues where the first one stopped. With PREFAB_DATA, also what actions.py --all and legacy.py read.
What the client has not downloaded is taken out of the APK that is installed there.
"""
import json
import os
import random
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from bundles import APK_ROOT, Bundles
from export import everything
from legacy import references

DEVICE = '/sdcard/Android/data/com.hypergryph.arknights/files/Bundles'
SKELETONS = 'refs/arts/enm_art'  # the skeletons of enemies, which no container path names
STREAMS = 12  # one connection gives about 0.5 MB/s, twelve 2.7 MB/s
SSH = ['ssh', '-o', 'StrictHostKeyChecking=accept-new', '-o', 'ConnectTimeout=15', '-o', 'ServerAliveInterval=15']
# Some bundles are stored without the hash in their name.
PULL = f'''
pgrep -x adb >/dev/null || own=1
# adb can list the one device twice, by its address and as an emulator.
export ANDROID_SERIAL=$(adb devices | awk '$2 == "device" {{print $1; exit}}')
[ -n "$ANDROID_SERIAL" ] || {{ echo 'no device' >&2; exit 1; }}
apk=$(adb shell pm path com.hypergryph.arknights </dev/null | head -1 | tr -d '\\r')
while IFS= read -r name; do
  mkdir -p "$(dirname "$name")"
  found=
  for file in "$name" "$(printf %s "$name" | sed -E 's/\\.[0-9a-f]{{6}}\\.ab$/.ab/')"; do
    adb pull "{DEVICE}/$file" "$file" </dev/null >/dev/null 2>&1 && found=$file && break
  done
  if [ -z "$found" ]; then
    member=$(printf %s "$name" | sed 's/\\[/\\\\[/g')  # unzip takes a pattern
    adb exec-out "unzip -p '${{apk#package:}}' '{APK_ROOT}$member'" </dev/null >"$name" 2>/dev/null
    [ -s "$name" ] && found=$name
  fi
  [ -z "$found" ] || printf '%s\\n' "$found"
done
[ -z "$own" ] || adb kill-server
'''


class Server:
    def __init__(self):
        env = os.environ
        self.ssh = [*SSH, '-p', env['SERVER_SSH_PORT']]
        self.host = f'{env["SERVER_SSH_USER"]}@{env["SERVER_SSH_HOST"]}'
        self.env = {**env, 'SSHPASS': env['SSH_PASSWORD']}

    def run(self, script, text=''):
        return subprocess.run(['sshpass', '-e', *self.ssh, self.host, script], env=self.env, input=text, text=True,
                              stdout=subprocess.PIPE, check=True).stdout

    def __enter__(self):
        self.dir = self.run('mktemp -d').strip()
        return self

    def __exit__(self, *_):
        self.run(f'rm -rf {self.dir}')

    def fetch(self, names, out):
        """Copies these files of the device to out, as far as the device has them."""
        files = self.run(f'cd {self.dir}\n{PULL}', ''.join(f'{n}\n' for n in names)).splitlines()

        def copy(part):
            with tempfile.NamedTemporaryFile('w') as listing:
                listing.writelines(f'{f}\n' for f in part)
                listing.flush()
                command = ['sshpass', '-e', 'rsync', '-a', '--partial', f'--files-from={listing.name}', '-e',
                           ' '.join(self.ssh), f'{self.host}:{self.dir}/', f'{out}/']
                # sshd refuses some of the connections that start together.
                for wait in (1, 2, 4, 8):
                    if not subprocess.run(command, env=self.env).returncode:
                        return
                    time.sleep(wait + random.random())
                subprocess.run(command, env=self.env, check=True)

        with ThreadPoolExecutor(STREAMS) as pool:
            list(pool.map(copy, filter(None, (files[i::STREAMS] for i in range(STREAMS)))))


def missing(apk, pulled, root=None):
    """name -> reason, for each bundle that neither the APK nor pulled has in the listed version, the largest first."""
    bundles = Bundles(apk, pulled)
    names = {bundles.index.holder[path] for path in everything(bundles.index.holder)}
    names |= {n for n in bundles.index.names if n.startswith(SKELETONS)}
    if root:
        names |= bundles.index.under('dyn/battle/prefabs/effects/')
        _, owners = references(root, json.loads((root / 'manifest.json').read_bytes()))
        names |= owners.union(*(bundles.index.dependencies[name] for name in owners))
    for name in names:
        bundles.read(name)
    return dict(sorted(bundles.missing.items(), key=lambda m: -bundles.listed[m[0]]['abSize']))


def main():
    if len(sys.argv) not in (3, 4):
        raise SystemExit(__doc__)
    apk, pulled, *root = map(Path, sys.argv[1:])
    pulled.mkdir(parents=True, exist_ok=True)
    with Server() as server:
        server.fetch(['hot_update_list.json'], pulled)
        listing = json.loads((pulled / 'hot_update_list.json').read_bytes())
        if not (pulled / listing['manifestName']).is_file():
            server.fetch([listing['manifestName']], pulled)
        wanted = missing(apk, pulled, *root)
        print(f'resource {listing["versionId"]}: {len(wanted)} bundles to pull', flush=True)
        server.fetch(wanted, pulled)
    left = missing(apk, pulled, *root)
    for name, reason in left.items():
        print(f'still missing: {name} ({reason})')
    raise SystemExit(bool(left))


if __name__ == '__main__':
    main()
