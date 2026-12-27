//! What loads and what does not, with every reason: each stage row, each enemy prefab and each operator.
use arknights_sim::stage::{
    AssetKind, Failure, GameData, Input, LoadError, Member, Module, PrefabData, ReferenceProblem,
    Run, Stage,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

/// The ordinary deck used to load a reserve; terrain is checked at deployment (2BEEE90).
const STAGE: &str = "main_00-01";

#[derive(Default)]
struct Census {
    /// For stages, enemies and operators: how many load, and how many there are.
    counts: BTreeMap<String, (usize, usize)>,
    /// The line that names each entry that loads.
    keys: Vec<String>,
    /// By reason: how many failures have it, and the entries that they belong to.
    reasons: BTreeMap<String, (usize, BTreeSet<String>)>,
}

impl Census {
    /// Prints an entry of this `kind` with its reasons. `key` is its line if it loads.
    fn add(&mut self, kind: &str, name: &str, key: String, result: Result<(), LoadError>) {
        let name = format!("{kind} {name}");
        let (loaded, all) = self.counts.entry(kind.into()).or_default();
        *all += 1;
        let Err(error) = result else {
            println!("loads {name}");
            *loaded += 1;
            self.keys.push(key);
            return;
        };
        println!("refused {name}: {}", error.failures().len());
        for failure in error.failures() {
            println!("  {}: {failure}", failure.kind());
            let reason = format!("{}: {}", failure.kind(), reason(failure));
            let (count, entries) = self.reasons.entry(reason).or_default();
            *count += 1;
            entries.insert(name.clone());
        }
    }
}

/// The last member that a path names, without the ID of an object.
fn field(path: &str) -> &str {
    let field = path.rsplit('.').next().unwrap_or(path);
    field.split(" [").next().unwrap_or(field)
}

/// What the failures with one cause share, whatever their places.
fn reason(failure: &Failure) -> String {
    match failure {
        Failure::Unregistered { class, .. } => format!("no part for {class}"),
        Failure::Unwired { event, .. } => format!("nothing brings {event}"),
        Failure::Unread { path, .. } => format!("{}: unread", field(path)),
        Failure::Refused { path, rule, .. } => format!("{}: {rule:?}", field(path)),
        Failure::Read { .. } => "file that cannot be read".into(),
        Failure::Syntax { .. } => "invalid JSON".into(),
        Failure::Shape { path, expected, .. } => format!("{}: expected {expected}", field(path)),
        Failure::Reference(error) => match &error.problem {
            ReferenceProblem::Missing => "reference to no object".into(),
            ReferenceProblem::External => "external reference".into(),
            ReferenceProblem::Class { expected, actual } => {
                format!("reference to {actual} instead of {expected}")
            }
        },
    }
}

fn table(root: &Path, name: &str) -> Result<Value, Box<dyn Error>> {
    let file = root.join(name);
    let text = std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(serde_json::from_slice(&text)?)
}

/// The configurations of an operator with these phases, this number of skills and these modules: in each
/// phase every level of every skill at the last level and the first, and every level of every module.
fn builds(character: &str, levels: &[i32], skills: i32, modules: &[&str]) -> Vec<Member> {
    let mut all = Vec::new();
    for (phase, &last) in levels.iter().enumerate() {
        let mut add = |level, potential, (skill, skill_level), module| {
            all.push(Member {
                card: 1,
                character: character.into(),
                phase,
                level,
                favor: 0,
                potential,
                skill,
                skill_level,
                module,
            });
        };
        let ranks = (0..skills).flat_map(|skill| (1..=10).map(move |rank| (skill, rank)));
        let picks: Vec<_> = [(-1, 0)].into_iter().chain(ranks).collect();
        for &pick in &picks {
            add(last, 5, pick, None);
        }
        for &pick in picks.iter().filter(|(_, rank)| [0, 1, 7, 9].contains(rank)) {
            add(1, 0, pick, None);
        }
        for id in modules {
            for level in 1..=3 {
                for &pick in picks
                    .iter()
                    .filter(|(_, rank)| [0, 1, 7, 10].contains(rank))
                {
                    let id = (*id).to_owned();
                    add(last, 5, pick, Some(Module { id, level }));
                }
            }
        }
    }
    all
}

/// What `load` makes of each of these, in their order. Every core takes the next one when it is done with its own.
fn each<T: Sync, R: Send + Sync>(all: &[T], load: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let made: Vec<_> = all.iter().map(|_| OnceLock::new()).collect();
    let work = || {
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(i) else { break };
            made[i].get_or_init(|| load(one));
        }
    };
    thread::scope(|scope| {
        for _ in 0..thread::available_parallelism().map_or(1, |cores| cores.get()) {
            scope.spawn(work);
        }
    });
    let made = made.into_iter().map(OnceLock::into_inner);
    made.map(|made| made.expect("one result for each"))
        .collect()
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [root, dir] = args.as_slice() else {
        return Err("usage: support_census <data root> <prefab data dir>".into());
    };
    let root = Path::new(root);
    let data = GameData::open(root)?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    let mut census = Census::default();
    let ids: Vec<_> = data.stage_ids().collect();
    let stages = each(&ids, |id| Stage::load(&data, id, &prefabs).map(|_| ()));
    for (id, stage) in ids.into_iter().zip(stages) {
        census.add("stage", id, format!("stage {id}"), stage);
    }
    let keys: Vec<_> = prefabs.enemy_keys().collect();
    let enemies = each(&keys, |key| prefabs.admit_enemy(key));
    for (key, enemy) in keys.into_iter().zip(enemies) {
        census.add("enemy", key, format!("admitted {key}"), enemy);
    }
    let ids: Vec<_> = data.enemy_ids().collect();
    let enemies = each(&ids, |id| data.load_enemy(&prefabs, id, 0));
    for (id, enemy) in ids.into_iter().zip(enemies) {
        census.add("enemy data", id, format!("loaded {id}"), enemy);
    }
    let characters = table(root, "excel/character_table.json")?;
    let modules = table(root, "excel/uniequip_table.json")?;
    let modules = modules["equipDict"].as_object().ok_or("equipDict")?;
    let mut operators = Vec::new();
    for (character, row) in characters.as_object().ok_or("character_table")? {
        // The others are tokens and traps, which no squad has.
        if !character.starts_with("char_") {
            continue;
        }
        let own = modules.iter().filter(|(_, m)| m["charId"] == **character);
        let own: Vec<_> = own.map(|(id, _)| id.as_str()).collect();
        let phases = row["phases"].as_array().ok_or("phases")?.iter();
        let levels = phases.map(|phase| Some(phase["maxLevel"].as_i64()? as i32));
        let levels: Option<Vec<_>> = levels.collect();
        let skills = row["skills"].as_array().ok_or("skills")?.len() as i32;
        let mut all = builds(character, &levels.ok_or("maxLevel")?, skills, &own);
        // Without a prefab none of them loads, all for this reason.
        if prefabs
            .asset_record(AssetKind::Character, character)
            .is_none()
        {
            all.truncate(1);
        }
        operators.push(all);
    }
    let operators = each(&operators, |all| {
        let load = |member: &Member| {
            let module = member
                .module
                .as_ref()
                .map(|m| format!("{} {}", m.id, m.level));
            let build = format!(
                "{} E{} L{} P{} skill {} {} module {module:?}",
                member.character,
                member.phase,
                member.level,
                member.potential,
                member.skill,
                member.skill_level,
            );
            let input = Input {
                squad: vec![member.clone()],
                operations: vec![],
            };
            let result = Run::load(&data, STAGE, &prefabs, &input).map(|_| ());
            (build, result)
        };
        all.iter().map(load).collect::<Vec<_>>()
    });
    for (build, result) in operators.into_iter().flatten() {
        census.add("operator", &build, build.clone(), result);
    }
    println!();
    for (kind, (loaded, all)) in &census.counts {
        println!("{kind}: {loaded} of {all} load");
    }
    println!("\nreasons (failures, entries)");
    let mut reasons: Vec<_> = census.reasons.iter().collect();
    reasons.sort_by_key(|(_, (count, entries))| std::cmp::Reverse((entries.len(), *count)));
    for (reason, (count, entries)) in reasons {
        println!("{count} {} {reason}", entries.len());
    }
    println!("\nkeys of what loads");
    for key in &census.keys {
        println!("{key}");
    }
    Ok(())
}
