"""python3 extract.py events.jsonl fast.txt

V 1；H 关卡 帧数 重置计数 省略预加载数 终值。每局先写输入，再写独立观测：
A/B/R 帧 阶段 下标 UID [A 的指针槽]（0 阶段为开局前，-1 下标为阶段入口）；
+/- 轮 位置 UID；X 轮 位置 派发UID borned。轮从 0 开始，主、晚轮交替。
"""

import json
from pathlib import Path
import sys


# 探针不记录关卡名，按采集顺序绑定。
BATTLES = [
    ('main_01-07', 3978, 0, 32, 257),
    ('act46side_06', 4613, 257, 36, 633),
    ('act55side_01', 5047, 633, 32, 965),
    ('wk_fly_5', 6310, 965, 20, 1255),
]


def require(row, condition, rule):
    if not condition:
        raise ValueError(f'line {row[0]} {row[3]}: expected {rule}, got {row[1:]}')


def observe(row, number, snapshot, identities, output):
    target, calls, registry, inactive, unchanged = row[4:]
    require(row, unchanged and not inactive and registry == target, 'stable cache, all eligible')
    require(row, len(target) == len(calls), 'one dispatch per snapshot entry')
    if target != snapshot:
        for i in reversed(range(len(snapshot))):
            if snapshot[i] not in target:
                output.append(f'- {number} {i} {snapshot.pop(i)}')
        for i, uid in enumerate(target):
            if i == len(snapshot) or snapshot[i] != uid:
                snapshot.insert(i, uid)
                output.append(f'+ {number} {i} {uid}')
    require(row, snapshot == target, 'exact positional delta reconstruction')
    for i, (uid, current) in enumerate(zip(target, calls)):
        if uid == current:
            continue
        identity = identities.pop(i, None)
        require(row, identity is not None, f'identity at changed dispatch {i}')
        require(identity, identity[5] == current and identity[10] == uid and identity[6] == 1,
                f'dispatch UID {current}, snapshot UID {uid}, borned 1')
        output.append(f'X {number} {i} {current} {identity[6]}')
    require(row, not identities, 'no unmatched identity rows')


# 类元数据、子类出生包装和结束通知不改变对象注册关系。
def ignored(kind):
    return (kind in ('type', 'Enemy.Born', 'Enemy.BornOut', 'Character.Born', 'Character.BornOut')
            or kind.endswith(('.FinishMe', '.OnFinish', '.OnHpZero')))


def battle(rows, stage, ticks, reset, preloads, final):
    inputs = [f'H {stage} {ticks} {reset} {preloads} {final}']
    output = []
    slots, live, pointers, identities = {}, {}, {}, {}
    snapshot = []
    counter = reset
    number = begun = 0
    started = finished = False
    last = (0, 0)

    take = rows.take

    def matching(other, uid):
        require(other, other[1:3] == row[1:3] and other[4:6] == [ptr, uid]
                and other[7:9] == row[7:9], f'same frame/phase/object as L{row[0]}, UID {uid}')
        return other

    def same(kind, uid):
        return matching(take(kind), uid)

    def birth(index, uid):
        same('OnBorn', uid)
        out = rows.read('BornOut')
        # BornOut[9] 是分配计数；仅连续六行 Register…BornOut 可继承同一派发下标。
        while index == -1 and out[3].endswith('.OnBorn'):
            matching(out, uid)
            out = rows.read('BornOut')
        matching(out, uid)
        require(out, out[3] == 'BornOut' and out[6] == 1, 'matching base BornOut')
        inputs.append(f'B {frame} {phase} {index} {uid}')

    def mutation(event):
        nonlocal begun
        count = event[11]
        if phase not in (3, 9):
            require(event, count is None, 'null dispatch count outside object rounds')
            return -1
        # 探针在虚调用前追加 UID；上界在收到 round 后校验。
        require(event, type(count) is int and count >= max(1, begun), 'positive ordered dispatch count')
        begun = count
        return count - 1

    take('resetIn')
    take('Clear')
    row = take('resetOut')
    require(row, row[1:3] == [0, 'pre'] and row[4:6] == [reset, 0], f'reset counter {reset}, frame 0')
    while True:
        expected = 'StartGame' if not started else 'round' if number < ticks * 2 else 'phases'
        row = rows.read(expected)
        _, frame, label, kind = row[:4]
        if kind == 'StartGame':
            require(row, not started and counter >= reset + preloads and frame == 0
                    and label == 'pre' and row[4:6] == [counter, 0], 'start after preload prefix')
            first = take('first')
            require(first, first[1:3] == [0, '1-2'] and first[4:6] == [counter, 1], 'first tick')
            started = True
            continue
        if kind == 'phases':
            require(row, finished and number == ticks * 2 and frame == ticks, 'all rounds including final late')
            end = take('final')
            require(end, end[1:3] == [ticks, 'outside'] and end[4:6] == [final, ticks]
                    and counter == final, f'final frame {ticks}, counter {final}')
            return inputs + output
        if ignored(kind):
            continue
        require(row, label in ('pre', '3', '5', '7', '9'), 'pre or supported phase 3/5/7/9')
        phase = 0 if label == 'pre' else int(label)
        require(row, (frame, phase) >= last and ((not started and (frame, phase) == (0, 0))
                or (started and phase and 1 <= frame <= ticks
                    and number == 2 * (frame - 1) + (phase > 3))), 'ordered phase within current frame')
        last = frame, phase
        if kind == 'FinishGame':
            require(row, not finished and last == (ticks, 7) and row[4:6] == [final, ticks], 'final phase 7')
            finished = True
            continue
        if kind == 'round':
            require(row, phase in (3, 9) and begun <= len(row[5]), 'object round with in-range dispatch counts')
            observe(row, number, snapshot, identities, output)
            number += 1
            begun = 0
            continue
        ptr, uid = row[4:6]
        if kind == 'identity':
            i, cached, address = row[9:12]
            require(row, phase in (3, 9) and type(i) is int and i >= begun and i not in identities
                    and ptr == address == pointers.get(cached),
                    'ordered object dispatch with matching cached and actual pointers')
            identities[i] = row
            begun = i + 1
            continue
        if kind == 'OnAllocate':
            preload = row[8] == 0
            require(row, uid == 0 and ptr not in live, 'unallocated instance with UID zero')
            require(row, preload == (counter < reset + preloads) and (not preload or not started),
                    'contiguous state-zero preload prefix before start')
            require(row, row[8] == (2 if started else 1) or preload, 'allocation in recorded controller state')
            counter += 1
            uid = same('Reset', counter)[5]
            out = same('ResetOut', uid)
            require(out, out[9] == uid and not out[6], 'one UID increment and cleared birth flag')
            same('wrapper', uid)
            if not preload:
                index = mutation(same('Register', uid))
                same('RegisterOut', uid)
                live[ptr] = uid
                pointers[uid] = ptr
                slot = slots.setdefault(ptr, len(slots))
                inputs.append(f'A {frame} {phase} {index} {uid} {slot}')
            out = same('OnAllocateOut', uid)
            require(out, out[9] == counter, 'unchanged counter after Reset')
            if preload:
                same('OnRecycle', uid)
                out = same('OnRecycleOut', 0)
                require(out, out[9] == counter, 'preload recycled without consuming another UID')
            elif index >= 0:
                same('Born', uid)
                birth(index, uid)
            continue
        require(row, live.get(ptr) == uid, 'live forwarded UID')
        if kind == 'OnRecycle':
            index = mutation(same('Unregister', uid))
            same('UnregisterOut', uid)
            same('OnRecycleOut', 0)
            del live[ptr]
            inputs.append(f'R {frame} {phase} {index} {uid}')
        elif kind == 'Born':
            require(row, phase not in (3, 9), 'indexed birth contiguous with Register')
            birth(-1, uid)
        else:
            raise ValueError(f'unexpected event: {row}')


MIN_FIELDS = {
    'identity': 12, 'Register': 12, 'Unregister': 12,
    'OnAllocate': 9, 'ResetOut': 10, 'OnAllocateOut': 10, 'OnRecycleOut': 10,
    'Born': 9, 'OnBorn': 9, 'BornOut': 9, 'OnRecycle': 9, 'Reset': 9, 'wrapper': 9,
    'RegisterOut': 9, 'UnregisterOut': 9,
    'phases': 4, 'resetOut': 6, 'StartGame': 6, 'first': 6, 'FinishGame': 6, 'final': 6,
}


class Events:
    def __init__(self, stream):
        self.lines = iter(stream)
        self.number = 0

    def read(self, expected):
        line = next(self.lines, None)
        if line is None:
            raise ValueError(f'unexpected EOF after line {self.number}: expected {expected}')
        self.number += 1
        try:
            row = json.loads(line)
            if not isinstance(row, list) or len(row) < 4 or not isinstance(row[3], str):
                raise ValueError('not an event array with a string event name')
            kind = row[3]
            if kind == 'round' and len(row) != 9:
                raise ValueError(f'round needs exactly 9 fields, got {len(row)}')
            minimum = MIN_FIELDS.get(kind)
            if minimum is None:
                minimum = 4 if kind == expected or ignored(kind) else 6
            if len(row) < minimum:
                raise ValueError(f'{kind} needs at least {minimum} fields, got {len(row)}')
        except ValueError as err:
            raise ValueError(f'line {self.number}: expected JSON array '
                             f'[sequence, frame, phase, event name, ...]: {err}') from err
        if row[0] != self.number:
            raise ValueError(f'line {self.number}: expected sequence {self.number}, got {row[0]}')
        return row

    def take(self, kind):
        row = self.read(kind)
        require(row, row[3] == kind, kind)
        return row


def extract(stream):
    rows = Events(stream)
    lines = ['V 1']
    for kind in ('meta', 'attach'):
        rows.take(kind)
    for spec in BATTLES:
        lines.extend(battle(rows, *spec))
    rows.take('Done')
    if next(rows.lines, None) is not None:
        raise ValueError(f'line {rows.number + 1}: expected EOF after Done')
    return ('\n'.join(lines) + '\n').encode('ascii')


if __name__ == '__main__':
    _, source, destination = sys.argv
    with open(source, encoding='utf8') as stream:
        Path(destination).write_bytes(extract(stream))
