"""Extract run A scheduling evidence (not game logic) with Python 3.10+ stdlib.
From the repository root:
  p=/root/closure-hook/arknights-sim/.agent-tools/probe/p2
  python3 docs/evidence/coroutines/extract.py "$p/raw/A/events.jsonl" "$p/A-recycles.jsonl" docs/evidence/coroutines
SHA256 events.jsonl    c5363a519c21c19ee953b0d7540ece169f7b10763be05ef3d969838d86678192
SHA256 A-recycles.jsonl 58835c2b5550d7bbe496d1951942dc8ffaaacf09a2d57607752f56a5afe24f45

V1: ASCII, LF, one space between fields, decimal integers, lists may be empty.
manual.txt starts with `V 1 manual`. Read each B..F section before executing:
 B 0 3978 168       battle, tick count, last issued ID (includes private starts)
 U 930 940          sorted nonzero target UIDs (example abbreviated)
 H 330 170           handler -> synthetic host; missing H means None
 P 0 pre T0:0 S1    frame, phase, external operations in order
 R 1 C169 Y2 D      routine ID, chronological instructions
 E 18 519 7 930:672:1000 | 0:930:1
                    dispatcher ID, dispatch frame, zero-based snapshot slot,
                    registration triples uid:secondary:weight in input order,
                    | then native sorted triples seq:effectiveUid:lockSuccess
 K 101 1 A103 A104 S102       dispatcher, registration seq, successful callback effects
 O 1 0 0 +1 +169 +170 +171
                    repeats, prefix length, suffix length, replacement tokens
 F 7 13 36 602      final pending IDs in native order

Fresh controller per battle. For nonempty U use with_global_counter(seed,min-1),
allocate(side,None) through max, recycle gap fillers, born targets with no-op,
check instance_uid. Allocate and recycle one more instance for UID 0. No native
allocation times or storage reuse inferred. Create each H/A/L host once with
create_coroutine_host(true). Groups project StopAll arguments and observed
victims only. L inputs for 330/343 and 681/682 project rejection at F2669/5858,
not actual activation times. Run pre before ticks; call on_tick once per frame
1..ticks, inject P at TickEvent::Phase (3 ObjectFixedUpdate,
5 PlayerOrReplayInput, 6 PhysicsAndDialog, 7 CoroutineSimulateTick before copy).

Operations in P/R/K, executed inline:
 S1 start_battle_coroutine(host,Routine::new(...)); assert simulator_id()==1
    even if immediately done, retain returned ID for T/F. Nested S is synchronous.
 T0:0 stop_battle_coroutine(id), assert bool after colon (0 ID = CoroutineId::NULL)
 A5 stop_all_battle_coroutines(host 5), including calls without victims
 L5 set_coroutine_host_active(host 5,false)
 X940 recycle(target 940); never use expected locks to suppress callbacks
 I940 trig_or_queue_fixed_entity_event(target,cb); log actual UID in immediate cb
 Q18:0 trig_or_queue_fixed_ptr_event(target,secondary,weight,cb) from E18 seq 0
    (zero-based); never pre-sort. First Q consumes ID 18 internally, no S/R.
    Check via subsequent S IDs, not a private getter. Log real callback before
    executing K if present; missing K = no effects. Assert successful E order,
    UID, frame and silence for failed locks; slots and all-stale lock traversal
    are native diagnostics, not observable via the public API.

Each R owns its PC. On entry log then execute effects through the controller
until Y2 (two Step::Yield calls, one per advance), C169 (Step::Child of fresh
R169; never drive it manually), or D (Step::Done). Roots use native IDs;
children numbered above last issued ID in first-touch order. Exhaustion is NOT
Done: stopped/pending scripts may end mid-lifetime. Reject unexpected advances.

O is the independent raw entry log. Start previous=[] per B. Take prefix and
suffix of previous expanded token vector (sum <= previous length), inserting
replacement between them; emit this entire vector repeats times, including
empty frames. Cover exactly frame 0 (pre) through ticks. Phase starts at pre
on frame 0, otherwise implicit 7; P3 etc switch phase until next switch/frame.
+169 = synchronous iterator entry (inside S, including child); 171 = resumed
handler's iterator entry. I940 = Entity delivery; Q18:0:930 = successful Ptr
callback dispatcher:seq:actualUid. No private dispatcher iterator tokens.
Compare exact frame/phase/order, consume all scripts, operations and callbacks,
check F membership by stopping all retained user IDs on a disposable clone.

recycles.txt starts with `V 1 recycles`; e.g. `0 37 563 3 563 592` means
battle uid finishFrame creationPhase firstResumeFrame recycleFrame. Preserve
file order. Fresh controller and active pool host per battle. At finishFrame,
3 = P3 phase callback before copy, 7 = inside an already registered P7 driver
AFTER copy (not phase callback). invoke_async_fixed_seconds(Some(pool),cb,1.0);
compare ordered (battle,uid,frame,P7) against recycleFrame. In the same run,
schedule a companion invoke_next_fixed_frame at each site just before the
corresponding delayed call to verify firstResumeFrame.
"""

import hashlib
import json
import sys
from collections import Counter, defaultdict
from itertools import groupby
from pathlib import Path
from types import SimpleNamespace as Context


# tick, start, MoveNext, snapshot calls, iter, Entity, Ptr, batch, callback,
# failed lock, StopAll victims, successful ID stops, pending
EXPECTED = {
    0: (3978, 168, 9303, 9135, 10873, 0, 0, 0, 0, 0, 107, 0, []),
    2: (6358, 700, 48430, 47730, 51509, 610, 152, 128, 148, 4, 157, 42, [7, 13, 36, 602]),
}
DELAYS = [(40, 1), (82, 9), (147, 2), (49, 14), (45, 1), (37, 6), (10, 8)]
ENTITY = 'TrigOrQueueFixedEntityEvent'
PTR = 'TrigOrQueueFixedPtrEvent'
DISPATCH = '<_InvokeNextFixedFrame>d__13`1'


def check(ok, rule):
    if not ok:
        raise ValueError(rule)


def record(*fields):
    return ' '.join(map(str, fields))


def oracle(frames):
    prev = []
    for tokens, run in groupby(frames):
        n = min(len(prev), len(tokens))
        a = z = 0
        while a < n and prev[a] == tokens[a]:
            a += 1
        while a + z < n and prev[-1-z] == tokens[-1-z]:
            z += 1
        middle = tokens[a:len(tokens)-z]
        check(a + z <= len(prev) and prev[:a] + middle + prev[len(prev)-z:] == tokens,
              'O retained segments must be disjoint and round-trip')
        yield record('O', sum(1 for _ in run), a, z, *middle)
        prev = tokens


class Battle:
    def __init__(self, battle):
        self.b = battle
        self.count = Counter()
        self.frames = [[]]
        self.phase = 'pre'
        self.phases = defaultdict(list)
        self.stack = []
        self.live = []
        self.snapshot = None
        self.cleanup = None
        self.paths = defaultdict(list)
        self.child = EXPECTED[battle][1]
        self.scripts = {}
        self.groups = {}
        self.host = {}
        self.calls = []
        self.rejected = []
        self.targets = set()
        self.recycled = set()
        self.entries = []
        self.dispatcher = 0
        self.private = set()
        self.events = []
        self.callbacks = {}

    def push(self, kind, **data):
        self.stack.append(Context(kind=kind, **data))

    def top(self, kind):
        check(self.stack and self.stack[-1].kind == kind, f'context must be {kind}')
        return self.stack[-1]

    def pop(self, kind):
        item = self.top(kind)
        self.stack.pop()
        return item

    def state(self, raw, *, before_create=False):
        counter, ids, keys, size = raw
        check(counter == self.count['create'] - before_create and ids == self.live and
              set(keys) == set(ids) and len(ids) == size == len(keys) == len(set(ids)),
              'pending counter/list/dictionary must match live handlers')

    def log(self, p, token):
        if self.phase != p:
            self.frames[-1].append('P' + p)
            self.phase = p
        self.frames[-1].append(token)

    def effect(self, p, op):
        if not self.stack:
            check(p in ('pre', '3', '5', '6'), 'external phase must precede snapshot')
            self.phases[len(self.frames)-1, p].append(op)
            return
        owner = self.stack[-1]
        check(owner.kind in ('iter', 'batch') and owner.program is not None,
              'effect requires scripted iterator or successful callback')
        owner.program.append(op)

    def row(self, line, f, p, slot, h, k, v):
        c = self.count
        c[k] += 1
        if k == 'ResetAll':  # Still carries the preceding battle's frame counter.
            return
        check(f == len(self.frames)-1, 'frame must follow tick counter')
        if k == 'tick':
            check(not self.stack and c['tickEnd'] == f and v[:2] == [1, 1], 'manual tick pairing')
            self.frames.append([])
            self.phase = '7'
        elif k == 'tickEnd':
            check(not self.stack and c[k] == c['simEnd'] == f and p == '9', 'tickEnd after simEnd')
        elif k == 'sim':
            check(v == [self.live, c['create']] and p == '7b' and c[k] == f, 'sim entry list')
        elif k == 'snapshot':
            check(v == [self.live, self.live] and p == '7' and c[k] == c['sim'] == f, 'snapshot copy')
            self.snapshot = v[0]
            self.pos = 0
        elif k == 'simEnd':
            check(self.pos == len(self.snapshot) and not self.stack and self.cleanup is None,
                  'snapshot must be fully consumed')
            self.state(v[0])
            self.snapshot = None
        elif k == 'startBattle':
            self.push(k, args=v)
        elif k == 'create':
            ptr, name, caller, _, before, _ = v
            check(self.pop('startBattle').args == [caller, name], 'startBattle caller/class')
            self.state(before, before_create=True)
            cid = c[k]
            if self.stack and self.stack[-1].kind == 'queue':
                check(not self.entries and not self.dispatcher and name == DISPATCH,
                      'first queue must create exactly one dispatcher')
                self.dispatcher = cid
                self.private.add(cid)
            else:
                self.effect(p, f'S{cid}')
            self.push(k, cid=cid, root=[name, ptr], result=None)
        elif k == 'created':
            a = self.pop('create')
            check(a.result is not None and v[0] == a.root[1] and int(v[1], 16) == a.cid,
                  'created must return issued ID after synchronous move')
            if a.result:
                self.live.append(a.cid)
            self.state(v[2])
        elif k == 'move':
            sync, top, ret = v
            if sync:
                a = self.top('create')
                check(h == a.cid and top == [1, 1, *a.root] and a.result is None, 'sync ID/root')
            else:
                check(not self.stack and self.cleanup is None and p == '7' and slot == self.pos
                      and self.snapshot[slot] == h and ret == '0x26faa70', 'snapshot slot/handler')
                self.pos += 1
                c['resume'] += 1
                path = self.paths[h]
                check(top == [len(path), 0, *path[-1][1:]], 'resume top')
            self.push(k, h=h, sync=sync, slot=slot, top=top, last=None)
        elif k == 'iter':
            m = self.top('move')
            ptr, name, first, depth, _ = v
            path = self.paths[h]
            check((m.h, m.slot) == (h, slot) and first in (0, 1), 'iterator handler/slot/firstTouch')
            if m.last is None:
                check(m.top == [depth+1, first, name, ptr], 'initial iterator must match move top')
            elif m.last.result:
                check(first and depth == m.last.depth+1, 'true followed by child at depth+1')
                self.child += 1
                m.last.program.append(f'C{self.child}')
            else:
                check(not first and not m.last.first and depth == m.last.depth-1, 'same-call unwind')
            if first:
                check(len(path) == depth, 'first touch depth')
                rid = self.child if depth else h
                path.append((rid, name, ptr))
                self.scripts[rid] = []
            rid, cls, address = path[-1]
            check((depth, name, ptr) == (len(path)-1, cls, address), 'iterator stack identity')
            if h not in self.private:
                self.log(p, ('+' if m.sync else '') + str(rid))
                c['visible'] += 1
            self.push(k, ptr=ptr, first=first, depth=depth, program=self.scripts[rid])
        elif k == 'yield':
            it = self.pop('iter')
            m = self.top('move')
            check(m.h == h and it.ptr == v[0] and v[1] in (0, 1), 'yield handler/pointer/result')
            m.last = it
            it.result = v[1]
            if not it.result:
                it.program.append('D')
                self.paths[h].pop()
        elif k == 'moved':
            m = self.pop('move')
            result, top, _ = v
            check((m.h, m.slot) == (h, slot), 'moved handler/slot')
            path = self.paths[h]
            if m.last is None:
                check(not m.sync and not result and top == m.top, 'nonempty rejected resume')
                host = len(self.groups)+1
                self.groups[('inactive', h)] = host
                self.host[h] = host
                self.rejected.append((f, h))
                self.phases[f, '7'].append(f'L{host}')
            else:
                if m.last.result:
                    m.last.program.append('Y')
                check(top == ([len(path), 0, *path[-1][1:]] if path else [0]) and result == bool(path),
                      'moved result/top must match iterator path')
            if m.sync:
                self.top('create').result = result
            elif not result:
                self.cleanup = h
        elif k == 'removed':
            check(self.cleanup == v[0], 'removed must follow false snapshot return')
            if v[0] in self.live:
                self.live.remove(v[0])
            self.state(v[1])
            self.cleanup = None
        elif k.startswith('Stop'):
            self.stop(line, f, p, h, k, v)
        elif k == 'BObject.OnRecycle':
            uid = v[0]
            if uid in self.targets:
                check(uid not in self.recycled, 'target must recycle at most once')
                self.recycled.add(uid)
                self.effect(p, f'X{uid}')
        elif k in ('producer', 'produced', 'queue', 'queued', 'batch', 'sorted', 'lock', 'dispatch', 'end'):
            self.event(f, p, slot, h, k, v)
        elif k == 'final':
            self.state(v[2])
            return self.finish(v[2][1])
        else:
            # Instrumentation and business logic without additional replay effects.
            check(k in ('meta', 'class', 'resetOut', 'StartGame', 'FinishGame', 'physics+', 'physics-',
                        'wait', 'waitStep', 'poll', 'Enemy.OnFinish', 'Enemy.OnRecycle', 'BObject.DestroyMe',
                        'InvokeNextFixedFrameGlobal', 'InvokeFixedDelayGlobal'), 'known probe kind')

    def stop(self, line, f, p, h, k, v):
        arg, state, value = v
        if k == 'Stop':
            if self.stack:
                parent = self.stack[-1]
                check(parent.kind in ('StopAllCoroutines', 'StopCoroutine') and arg in self.live,
                      'manual Stop requires live victim')
                parent.victims.append(arg)
            else:
                check(self.cleanup and arg == (self.cleanup if self.cleanup in self.live else 0),
                      'automatic Stop must match completed handler')
            self.push(k, arg=arg, state=state)
        elif k == 'StopEnd':
            a = self.pop('Stop')
            check(arg == a.arg, 'StopEnd victim')
            if arg:
                ids = a.state[1]
                ids[ids.index(arg)] = 0
            check(state == a.state, 'StopEnd must invalidate only the victim ID')
        elif k in ('StopBattleCoroutine', 'StopCoroutine', 'StopAllCoroutines'):
            if state is not None:
                self.state(state)
            if k == 'StopCoroutine':
                check(self.top('StopBattleCoroutine').arg == arg, 'ID stop wrapper argument')
            self.push(k, arg=arg, victims=[], before=self.live.copy(), line=line)
        elif k == 'StopBattleCoroutineEnd':
            a = self.pop('StopBattleCoroutine')
            check(a.arg == arg and hasattr(a, 'op'), 'ID stop wrapper pairing')
            self.state(state)
            self.effect(p, a.op)
        else:
            check(k in ('StopCoroutineEnd', 'StopAllCoroutinesEnd'), 'known cancellation end')
            a = self.pop(k[:-3])
            check(arg == a.arg, 'stop argument pairing')
            for victim in a.victims:
                self.live.remove(victim)
            self.state(state)
            if k == 'StopCoroutineEnd':
                cid = int(arg, 16)
                check(cid <= self.count['create'] and cid not in self.private and
                      a.victims == ([cid] if cid in a.before else []) and value == bool(a.victims),
                      'stop ID/victim/success')
                self.top('StopBattleCoroutine').op = f'T{cid}:{value}'
                self.count['stops'] += value
                return
            host = self.groups.setdefault(arg, len(self.groups)+1)
            self.calls.append((a.line, f, host, a.before, set(a.victims)))
            for victim in a.victims:
                check(victim not in self.host and victim not in self.private, 'unique StopAll host')
                self.host[victim] = host
            self.count['victims'] += len(a.victims)
            self.count['self'] += h in a.victims
            self.effect(p, f'A{host}')

    def pending(self):
        rows = []
        for seq, (target, secondary, weight, delegate) in enumerate(self.entries):
            uid = target[1]
            current = 0 if uid in self.recycled else uid
            rows.append([current, secondary, weight, seq, uid, current, delegate])
        return rows

    def event(self, f, p, slot, h, k, v):
        if k == 'producer':
            kind, physics, after, _, target, secondary, weight, delegate = v
            uid = target[1]
            check(kind in (ENTITY, PTR) and not after and physics == (p == '6') and
                  uid not in self.recycled, 'producer path and current UID')
            if uid:
                self.targets.add(uid)
            else:
                self.count['zero'] += 1
            if kind == ENTITY:
                self.effect(p, f'I{uid}')
                self.log(p, f'I{uid}')
            self.push(k, name=kind, entry=[target, secondary, weight, delegate], op=None)
        elif k == 'produced':
            a = self.pop('producer')
            check(v == [a.name] and (a.name == PTR) == bool(a.op), 'producer queue count/path')
            if a.op:
                self.effect(p, a.op)
        elif k == 'queue':
            a = self.top('producer')
            check(a.name == PTR and not a.op and v == [len(self.entries), self.dispatcher, *a.entry, False],
                  'queue count/dispatcher/producer fields')
            self.push(k)
        elif k == 'queued':
            self.pop('queue')
            a = self.top('producer')
            a.op = f'Q{self.dispatcher}:{len(self.entries)}'
            self.entries.append(a.entry)
            check(self.dispatcher and v == [self.pending(), self.dispatcher], 'queued entries/ID')
        elif k == 'batch':
            self.top('iter')
            check(h == self.dispatcher and h in self.private and v == [self.pending(), h],
                  'batch dispatcher and registration order')
            self.push(k, raw=v[0], results=[], frame=f, slot=slot, program=None, lock=None)
        elif k == 'sorted':
            a = self.top('batch')
            order = sorted(a.raw, key=lambda x: (x[0], x[1], -x[2], x[3]))
            check(v == [order, len(order)] and not hasattr(a, 'order'), 'four-key order and batch size')
            a.order = v[0]
            self.count['reorder'] += a.order != a.raw
            self.count['single'] += len(order) == 1
            self.count['stale'] += not any(e[0] for e in order)
        elif k == 'lock':
            a = self.top('batch')
            i, ok, target = v
            check(i == len(a.results) and a.lock is None, 'lock index and prior callback')
            uid, _, _, seq, cached, current, delegate = a.order[i]
            check(ok == bool(uid and cached not in self.recycled) and
                  target == (self.entries[seq][0] if ok else ['', 0]), 'lock result and identity')
            a.results.append(f'{seq}:{uid}:{int(ok)}')
            a.program = None
            if ok:
                a.lock = [i, delegate, target]
            else:
                self.count['failed'] += 1
        elif k == 'dispatch':
            a = self.top('batch')
            check(h == self.dispatcher and v == a.lock, 'callback dispatcher/index/delegate/target')
            seq = a.order[v[0]][3]
            self.log(p, f'Q{h}:{seq}:{v[2][1]}')
            a.lock = None
            a.program = self.callbacks[h, seq] = []
        else:
            a = self.pop('batch')
            check(h == self.dispatcher and a.lock is None and len(a.results) == len(a.order)
                  and v == [[], 0], 'complete batch and cleared queue/ID')
            inputs = [f'{t[1]}:{s}:{w}' for t, s, w, _ in self.entries]
            self.events.append(record('E', h, a.frame, a.slot, *inputs, '|', *a.results))
            self.entries.clear()
            self.dispatcher = 0

    def finish(self, pending):
        c = self.count
        check(c['Stop'] == c['removed'] + c['victims'] + c['stops'], 'one Stop per removal')
        check(not self.stack and self.cleanup is self.snapshot is None and not self.dispatcher
              and c['tickEnd']+1 == len(self.frames), 'balanced contexts and complete ticks')
        for line, frame, group, live, victims in self.calls:
            check({i for i in live if self.host.get(i) == group} == victims,
                  f'line {line} battle {self.b} frame {frame}: StopAll live membership')
        check(self.rejected == ([(2669, 330), (2669, 343), (5858, 681), (5858, 682)] if self.b else []),
              'inactive host IDs and frames')
        for cid in self.private:
            check(self.scripts.pop(cid) == ['Y', 'D'], 'dispatcher must advance twice')
        check(c['visible'] == c['iter'] - 2*len(self.private), 'scripted advances')
        if self.b == 2:
            check((len(self.targets), len(self.recycled), c['zero'], c['reorder'], c['single'], c['self'], c['stale'])
                  == (152, 148, 86, 6, 104, 153, 2), 'target/recycle/zero/reorder/single/self-stop/stale totals')
        stats = (c['tick'], c['create'], c['move'], c['resume'], c['iter'], c['producer']-c['queue'],
                 c['queue'], c['batch'], c['dispatch'], c['failed'], c['victims'], c['stops'], pending)
        check(stats == EXPECTED[self.b], f'battle totals {stats} expected {EXPECTED[self.b]}')
        print(f'battle {self.b}: ticks starts moves resumes iters Entity Ptr batches callbacks failed '
              f'StopAll stops pending = {stats}; scripted={c["visible"]}', file=sys.stderr)
        lines = [record('B', self.b, *stats[:2]), record('U', *sorted(self.targets))]
        lines.extend(record('H', i, g) for i, g in sorted(self.host.items()))
        lines.extend(record('P', f, p, *ops) for (f, p), ops in self.phases.items())
        for rid, script in sorted(self.scripts.items()):
            ops = []
            for op, run in groupby(script):
                if op == 'Y':
                    ops.append(f'Y{sum(1 for _ in run)}')
                else:
                    ops.extend(run)
            lines.append(record('R', rid, *ops))
        lines.extend(self.events)
        lines.extend(record('K', *key, *ops) for key, ops in self.callbacks.items() if ops)
        lines.extend(oracle(self.frames))
        lines.append(record('F', *pending))
        return lines


class Recycles:
    """Rebuild the decoder's physical links independently of the supplied index."""

    def __init__(self, source):
        self.source = source
        self.lines = ['V 1 recycles']
        self.finished = {}
        self.destroy = None
        self.jobs = {}
        self.last_create = 0
        self.counts = [[0, 0] for _ in DELAYS]
        self.copied = None

    def row(self, loc, kind, v):
        line, b, f, phase, slot, h = loc
        key = b, h
        if kind == 'snapshot':
            self.copied = (b, f)
        elif kind == 'Enemy.OnFinish':
            uid, after, _ = v
            check(type(after) is bool and after == (self.copied == (b, f)) and
                  phase == ('7' if after else '3'), 'finish phase/copy flag')
            check((b, uid) not in self.finished, 'unique enemy finish')
            self.finished[b, uid] = (loc, after)
        elif kind == 'BObject.DestroyMe':
            self.destroy = (b, v[0])
        elif kind == 'create' and v[1] == '<_RecycleAsync>d__3' and self.destroy in self.finished:
            cid = v[4][0] + 1
            self.jobs[b, cid] = Context(create=loc, target=self.destroy, root=v[0],
                                        steps=0, resume=None, wait=None)
            self.destroy = None
        elif key in self.jobs:
            job = self.jobs[key]
            if kind == 'move':
                if v[0]:
                    check(v[1] == [1, 1, '<_RecycleAsync>d__3', job.root], 'recycle root identity')
                    job.start = loc
                elif not job.resume:
                    job.resume = loc
            elif kind == 'wait':
                # Frida serializes integral float 1.0 as 1; d__0 identifies the float overload.
                check(not job.wait and v[1] == '<WaitForFixedSeconds>d__0' and v[2] == 1.0
                      and type(v[2]) in (int, float), 'wait must be float overload with delay 1.0')
                job.wait, job.ptr = loc, v[0]
            elif kind == 'waitStep':
                n = job.steps
                check(v[:4] == [job.ptr, int(n < 30), 30, n] and n <= 30,
                      'recycle wait pointer/result/count=30/index')
                if n == 0:
                    check(loc[1:] == job.wait[1:] == job.start[1:], 'wait start location')
                else:
                    check(phase == '7' and f == job.resume[2]+n-1, 'wait step frame/phase')
                job.steps += 1
            elif kind == 'Enemy.OnRecycle':
                uid = v[0]
                check(job.target == (b, uid) and job.steps == 31, 'recycle UID and completed wait')
                finish, after = self.finished.pop(job.target)
                create, resume, wait = job.create, job.resume, job.wait
                check(create[1:] == finish[1:] and wait[1:5] == create[1:5] and
                      self.last_create < create[0], 'creation order and finish/create/wait site')
                check(resume[2] == finish[2]+after and resume[3] == phase == '7' and
                      f == resume[2]+29, 'first resume and recycle must match T+29/T+30')
                self.last_create = create[0]
                linked = [b, uid, finish, after, create, resume, wait, loc]
                check(json.loads(self.source.readline()) == linked,
                      f'A-recycles.jsonl line {len(self.lines)} expected {linked}')
                self.lines.append(record(b, uid, finish[2], create[3], resume[2], f))
                self.counts[b][after] += 1
                del self.jobs[key]

    def finish(self):
        check(not self.jobs and not self.finished and not self.source.readline(), 'unmatched recycle links')
        check(list(map(tuple, self.counts)) == DELAYS, f'T+29/T+30 counts must equal {DELAYS}')
        print('T+29/T+30 by battle:', *('%d/%d' % tuple(x) for x in self.counts),
              'total %d/%d' % tuple(map(sum, zip(*self.counts))), 'rows', len(self.lines)-1,
              file=sys.stderr)
        return self.lines


def extract(events, index):
    manual = ['V 1 manual']
    delays = Recycles(index)
    battle = None
    seq = results = groups = scripted = 0
    finals = []
    done = False
    digest = hashlib.sha256()
    b = f = k = '?'
    line = 0
    try:
        for line, raw in enumerate(events, 1):
            check(not done, 'done must be terminal')
            digest.update(raw)
            row = json.loads(raw)
            if row == ['done']:
                done = True
                continue
            if row[0] == 'result':
                results += 1
                check(row[1] == results and row[3:] == [True, 'manual', 3], 'ordered manual result')
                continue
            number, b, f, p, slot, h, k, *v = row
            seq += 1
            check(number == seq, f'global sequence must be {seq} excluding result/done')
            check(b == len(finals), 'battle must follow final order')
            delays.row([line, b, f, p, slot, h], k, v)
            if k == 'ResetAll' and b in EXPECTED:
                check(battle is None, 'single battle context')
                battle = Battle(b)
            if battle is not None:
                section = battle.row(line, f, p, slot, h, k, v)
                if section:
                    manual.extend(section)
                    groups += len({g for _, _, g, _, victims in battle.calls if victims})
                    scripted += battle.count['visible']
                    battle = None
            if k == 'final':
                finals.append(b)
        check(done and results == 6 and finals == list(range(7)) and seq == 2103548,
              'expected seven finals, six results, 2103548 numbered rows and done')
        check(groups == 41 and scripted == 62126, '41 victim groups and 62126 scripted advances')
        print(f'StopAll groups={groups} scripted={scripted}', file=sys.stderr)
        recycles = delays.finish()
        index.seek(0)
        for name, sha in [('events.jsonl', digest.hexdigest()),
                          ('A-recycles.jsonl', hashlib.sha256(index.read()).hexdigest())]:
            check(sha in __doc__, f'{name} SHA256 must match run A, got {sha}')
    except (ValueError, KeyError, TypeError, IndexError, AttributeError) as err:
        raise ValueError(f'line {line} battle {b} frame {f} field {k}: {err}') from err
    return manual, recycles


def main(events, index, out):
    with open(events, 'rb') as trace, open(index, 'rb') as links:
        manual, recycles = extract(trace, links)
    files = {name: ('\n'.join(lines)+'\n').encode('ascii') for name, lines in
             [('manual.txt', manual), ('recycles.txt', recycles)]}
    size = sum(map(len, files.values()))
    check(size <= 200000, f'fixture size {size} exceeds 200000 bytes')
    Path(out).mkdir(parents=True, exist_ok=True)
    for name, data in files.items():
        (Path(out) / name).write_bytes(data)
        print(name, len(data), 'bytes', file=sys.stderr)


if __name__ == '__main__':
    main(*sys.argv[1:])
