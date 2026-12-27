//! LevelScript.ActionExecutor. The event stack is distinct from either list of suspended jobs.
#[test]
fn wiring_split_waits_on_the_child_clock_and_releases_the_header() {
    use crate::read::{Field, Log};
    let file = std::path::Path::new("tests/level_inputs/split.json");
    let graph =
        Log::load(|log| Graph::read(Field::root(log, file, &log.json(file)?), "split")).unwrap();
    let (mut b, id) = super::buff_tests::crowd();
    let graphs = [Arc::new(graph)];
    b.running_game().stage.scripts = graphs.to_vec();
    b.setup_scripts(&graphs);
    b.level_event("start", id, None);
    b.level_event("start", id, None);
    let dt = Fp::from_float(0.033);
    assert_eq!(b.scripts.running.len(), 1);
    assert_eq!(b.scripts.jobs[0].len(), 1);
    for i in 0..3 {
        b.tick_scripts(true, dt);
        assert_eq!(b.scripts.values[0].contains_key("child"), i == 2);
        if i == 2 {
            assert_eq!(b.scripts.running.len(), 1);
        }
        b.tick_scripts(false, dt);
    }
    assert!(matches!(b.scripts.values[0]["child"], Value::Float(7.)));
    assert!(b.scripts.running.is_empty());
    b.level_event("start", id, None);
    assert_eq!(b.scripts.jobs[0].len(), 1);
}
use super::{
    BattleController as B,
    scheduler::{MAIN, summon::RouteSpawn},
};
use crate::engine::{Fp, GameResult, InstanceId, ObjectPtr, PlayerSide};
use crate::stage::{
    route::RouteData,
    script::{Get, Graph, Op, Param, Value},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[test]
fn opening_shipped_script_scores_on_the_calling_frame() {
    use crate::read::{Field, Log};
    let file = std::path::Path::new("data/levelscripts/formal/level_act44side_sp01.json");
    let graph = Log::load(|log| {
        let v = log.json(file)?;
        Graph::read(Field::root(log, file, &v), "level_act44side_sp01")
    })
    .unwrap();
    let (mut b, spot) = super::buff_tests::crowd();
    let enemy = b.unit(spot).block.list[0].enemy;
    let graphs = vec![Arc::new(graph)];
    b.running_game().stage.scripts = graphs.clone();
    b.setup_scripts(&graphs);
    // Not in enemy_key: index zero. 100 for a fall and 10 times the capped factor for a push.
    use super::node_tests::{act, run};
    let grade = |ally: bool, collide: bool| {
        act("Act44SideGainGrade",serde_json::json!({"_targetType":"TARGET","_isAllyGainGrade":ally,"_isEnemyGainGrade":!ally,"_isCollideGainGrade":collide,"_isFallDownGainGrade":!collide,"_hitCountKey":"hits"})).with("hits",12.)
    };
    assert!(run(&mut b, enemy, 0, &[grade(false, false)]));
    assert!(run(&mut b, enemy, 0, &[grade(false, true)]));
    assert!(run(&mut b, spot, 0, &[grade(true, false)]));
    assert!(
        matches!(b.scripts.values[0]["total_score"], Value::Float(420.)),
        "{:?}",
        b.scripts.values[0]
    );
    assert!(b.scripts.running.is_empty());
}

#[derive(Default, Clone)]
pub(super) struct Scripts {
    values: Vec<BTreeMap<String, Value>>,
    triggers: Vec<(usize, usize)>,
    running: BTreeSet<(usize, usize)>,
    jobs: [Vec<Job>; 2],
}
#[derive(Clone)]
struct Job {
    index: usize,
    header: Option<usize>,
    pc: i32,
    timer: Fp,
    due: Fp,
    ticked: bool,
    unit: ObjectPtr,
    ptr: Option<String>,
    integer: Option<i32>,
    output: BTreeMap<String, f32>,
}
impl Job {
    fn get(&self, b: &B, graph: &Graph, p: &Param) -> f32 {
        let idx = match p {
            Param::Const(n) => return *n,
            Param::Path(k) => return self.output.get(k).copied().unwrap_or_default(),
            Param::Getter(i) => *i,
        };
        let vars = &b.scripts.values[self.index];
        match graph.getters.get(&idx) {
            Some(Get::Temp(k)) => match vars.get(k) {
                Some(Value::Float(n)) => *n,
                Some(Value::Int(n)) => *n as f32,
                _ => 0.,
            },
            Some(Get::Event(k)) if k == "integer" => self.integer.unwrap_or(0) as f32,
            Some(Get::Blocks(k)) if self.ptr.as_ref() == Some(k) => {
                self.unit.lock(b).map_or(0., |id| b.block_cnt(id) as f32)
            }
            Some(Get::Index(k, i)) => {
                let (Some(Value::Strings(v)), Some(Get::Enemy(path)), Some(id)) =
                    (vars.get(k), graph.getters.get(i), self.unit.lock(b))
                else {
                    return 0.;
                };
                if self.ptr.as_ref() != Some(path) {
                    return 0.;
                }
                v.iter()
                    .position(|name| name == b.unit_key(id))
                    .unwrap_or_default() as f32
            }
            Some(Get::Item(k, i)) => {
                let Some(Value::Ints(list)) = vars.get(k) else {
                    return 0.;
                };
                let index = self.get(b, graph, &Param::Getter(*i)) as i32;
                list.get(index as usize).copied().unwrap_or_default() as f32
            }
            _ => 0.,
        }
    }
}
impl B {
    pub(super) fn setup_scripts(&mut self, graphs: &[Arc<Graph>]) {
        for (i, g) in graphs.iter().enumerate() {
            self.scripts.values.push(g.values.clone());
            for (s, runtime) in graphs[..=i].iter().enumerate() {
                self.scripts
                    .triggers
                    .extend((0..runtime.headers.len()).map(|h| (s, h)));
            }
        }
    }
    /// RaiseLevelEvent 2E06E44. A completed invocation can be reused by the next registration.
    pub(crate) fn level_event(&mut self, event: &str, id: InstanceId, integer: Option<i32>) {
        if self.scripts.triggers.is_empty() {
            return;
        }
        let ptr = ObjectPtr::new(self, id);
        for i in (0..self.scripts.triggers.len()).rev() {
            let (index, header) = self.scripts.triggers[i];
            let h = &self.stage().scripts[index].headers[header];
            if h.event != event
                || h.enemy != self.is_enemy(id)
                || h.number.is_some() && integer.is_none()
                || h.sender
                    .as_ref()
                    .is_some_and(|s| !s.is_empty() && s != self.unit_key(id))
            {
                continue;
            }
            let mut output = BTreeMap::new();
            if let Some(k) = &h.number {
                output.insert(k.clone(), integer.unwrap_or_default() as f32);
            }
            let job = Job {
                index,
                header: Some(header),
                pc: h.next,
                timer: Fp::from(0),
                due: Fp::from(0),
                ticked: false,
                unit: ptr,
                ptr: h.ptr.clone(),
                integer,
                output,
            };
            if self.scripts.running.insert((index, header)) {
                self.start_script(job);
            }
        }
    }
    fn start_script(&mut self, mut job: Job) {
        if !self.execute_script(&mut job, Fp::from_float(0.033)) {
            self.scripts.jobs[usize::from(job.header.is_some())].push(job);
        }
    }
    // 2DFE520, 2E07804. Each table clears only its own survivors after the reverse walk.
    pub(in crate::engine) fn tick_scripts(&mut self, parallel: bool, dt: Fp) {
        let table = usize::from(!parallel);
        for i in (0..self.scripts.jobs[table].len()).rev() {
            if self.scripts.jobs[table][i].ticked {
                continue;
            }
            let mut job = self.scripts.jobs[table].remove(i);
            if !self.execute_script(&mut job, dt) {
                self.scripts.jobs[table].insert(i, job);
            }
        }
        for j in &mut self.scripts.jobs[table] {
            j.ticked = false;
        }
    }
    /// 2E00D80–2E01F4C. The delay gate precedes the increment; exhausting the budget adds no time.
    fn execute_script(&mut self, job: &mut Job, dt: Fp) -> bool {
        job.ticked = true;
        let graph = self.stage().scripts[job.index].clone();
        for _ in 0..1024 {
            if job.due < Fp::from(0) || job.timer.below(job.due) {
                job.timer = job.timer + dt;
                return false;
            }
            let Some(a) = graph.actions.get(&job.pc) else {
                if let Some(h) = job.header {
                    self.scripts.running.remove(&(job.index, h));
                }
                return true;
            };
            job.pc = a.next;
            let read = |v: &Param| job.get(self, &graph, v);
            let result = match &a.op {
                Op::Add(x, y) => read(x) + read(y),
                Op::Mul(x, y) => read(x) * read(y),
                Op::IntMul(x, y) => (read(x) as i32).wrapping_mul(read(y) as i32) as f32,
                Op::Float(x) => read(x),
                Op::Clamp(x, min, max) => read(x).max(read(min)).min(read(max)),
                Op::Store(k, x) => {
                    let n = read(x);
                    self.scripts.values[job.index].insert(k.clone(), Value::Float(n));
                    continue;
                }
                Op::Wait(x) => {
                    job.due = job.timer + Fp::from_float(read(x));
                    continue;
                }
                Op::Branch(p, t, f) => {
                    job.pc = if read(p) != 0. { *t } else { *f };
                    continue;
                }
                Op::Split(a, b) => {
                    for &pc in [a, b] {
                        if pc >= 0 {
                            self.start_script(Job {
                                header: None,
                                pc,
                                timer: Fp::from(0),
                                due: Fp::from(0),
                                ..job.clone()
                            });
                        }
                    }
                    continue;
                }
                Op::Win => {
                    self.finish_game(GameResult::Win, false, None);
                    continue;
                }
                Op::Hide(name) => {
                    let cards: Vec<_> = self
                        .hand(PlayerSide::Default)
                        .filter(|c| self.card_data(*c).member.character == *name)
                        .collect();
                    for c in cards {
                        self.card_mut(c)
                            .reasons
                            .insert("deck_default_hidden".into());
                    }
                    continue;
                }
                Op::Withdraw(name) => {
                    if let Some(id) = self.character_by_key(name) {
                        self.withdraw(id, false, false, true);
                    }
                    continue;
                }
                Op::Spawn(key, from, to, mode) => {
                    if self.on_map(*from) && self.on_map(*to) {
                        self.spawn_array(
                            MAIN,
                            key,
                            None,
                            RouteData::new(*mode, *from, *to),
                            &RouteSpawn {
                                always_killed: true,
                                ..Default::default()
                            },
                            None,
                        );
                    }
                    continue;
                }
            };
            if let Some(path) = &a.output {
                job.output.insert(path.clone(), result);
            }
        }
        false
    }
    pub(crate) fn character_by_key(&self, key: &str) -> Option<InstanceId> {
        self.tables()
            .of_type(false)
            .iter()
            .copied()
            .find(|&id| self.unit_key(id) == key)
    }
}
