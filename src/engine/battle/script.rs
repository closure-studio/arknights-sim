//! 2E06E44: run the event on the caller's frame, with one active invocation per header.
use super::BattleController as B;
use crate::engine::{InstanceId, ObjectPtr};
use crate::stage::script::{Get, Graph, Op, Param, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

#[derive(Default, Clone)]
pub(super) struct Scripts {
    values: Vec<BTreeMap<String, Value>>,
    triggers: Vec<(usize, usize)>,
    running: BTreeSet<(usize, usize)>,
    jobs: Vec<Job>,
}
#[derive(Clone)]
struct Job {
    index: usize,
    header: usize,
    pc: i32,
    ticked: bool,
    unit: ObjectPtr,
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
        let ptr = graph.headers[self.header].ptr.as_ref();
        match graph.getters.get(&idx) {
            Some(Get::Temp(k)) => match vars.get(k) {
                Some(Value::Float(n)) => *n,
                Some(Value::Int(n)) => *n as f32,
                _ => 0.,
            },
            Some(Get::Event(k)) if k == "integer" => self.integer.unwrap_or(0) as f32,
            Some(Get::Blocks(k)) if ptr == Some(k) => {
                self.unit.lock(b).map_or(0., |id| b.block_cnt(id) as f32)
            }
            Some(Get::Index(k, i)) => {
                let (Some(Value::Strings(v)), Some(Get::Enemy(path)), Some(id)) =
                    (vars.get(k), graph.getters.get(i), self.unit.lock(b))
                else {
                    return 0.;
                };
                if ptr != Some(path) {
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
    pub(crate) fn level_event(&mut self, event: &str, id: InstanceId, integer: Option<i32>) {
        for i in (0..self.scripts.triggers.len()).rev() {
            let (index, header) = self.scripts.triggers[i];
            let h = &self.stage().scripts[index].headers[header];
            if h.event != event
                || h.enemy != self.is_enemy(id)
                || h.number.is_some() && integer.is_none()
            {
                continue;
            }
            let mut output = BTreeMap::new();
            if let Some(k) = &h.number {
                output.insert(k.clone(), integer.unwrap_or_default() as f32);
            }
            let mut job = Job {
                index,
                header,
                pc: h.next,
                ticked: false,
                unit: ObjectPtr::new(self, id),
                integer,
                output,
            };
            if self.scripts.running.insert((index, header)) && !self.execute_script(&mut job) {
                self.scripts.jobs.push(job);
            }
        }
    }
    pub(in crate::engine) fn tick_scripts(&mut self) {
        for i in (0..self.scripts.jobs.len()).rev() {
            if self.scripts.jobs[i].ticked {
                continue;
            }
            let mut job = self.scripts.jobs.remove(i);
            if !self.execute_script(&mut job) {
                self.scripts.jobs.insert(i, job);
            }
        }
        for j in &mut self.scripts.jobs {
            j.ticked = false;
        }
    }
    // 2E00D80: a graph that exhausts its instruction budget resumes on the next frame.
    fn execute_script(&mut self, job: &mut Job) -> bool {
        job.ticked = true;
        let graph = self.stage().scripts[job.index].clone();
        for _ in 0..1024 {
            let Some(a) = graph.actions.get(&job.pc) else {
                self.scripts.running.remove(&(job.index, job.header));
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
#[test]
fn opening_shipped_script_scores_on_the_calling_frame() {
    use super::node_tests::{act, run};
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
