//! What loads and what does not, with every reason: each stage row, each enemy prefab and each operator.
use arknights_sim::stage::{
    AssetKind, Failure, GameData, GridPosition, Input, LoadError, Member, Module, Operation,
    PrefabData, ReferenceProblem, Run, Stage,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;

/// The stage on which the operators are placed, and its tiles: two on the ground, two above it.
const STAGE: &str = "main_00-01";
const TILES: [(i32, i32); 4] = [(1, 1), (2, 2), (2, 1), (3, 3)];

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
        // Its path is that of the enemy, then the column.
        Failure::Admission { path, rule, .. } => {
            let column = path.splitn(3, ' ').nth(2).unwrap_or(path);
            format!("admission rule {rule}, {column}")
        }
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

/// Loads `member` on the first of the [`TILES`] that it can stand on.
fn deploy(data: &GameData, prefabs: &PrefabData, member: &Member) -> Result<(), LoadError> {
    let on = |(row, col)| {
        let operation = Operation {
            stamp: 1f32.to_bits(),
            op: 0,
            card: member.card,
            tile: GridPosition { row, col },
            direction: 1,
        };
        let input = Input {
            squad: vec![member.clone()],
            operations: vec![operation],
        };
        Run::load(data, STAGE, prefabs, &input).map(|_| ())
    };
    let misplaced = |error: &LoadError| {
        let mut failures = error.failures().iter();
        failures.any(|f| matches!(f, Failure::Refused { path, .. } if path == "operation.tile"))
    };
    let mut result = on(TILES[0]);
    for tile in &TILES[1..] {
        if !result.as_ref().is_err_and(misplaced) {
            break;
        }
        result = on(*tile);
    }
    result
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
    for id in data.stage_ids() {
        let stage = Stage::load(&data, id, &prefabs).map(|_| ());
        census.add("stage", id, format!("stage {id}"), stage);
    }
    for key in prefabs.enemy_keys() {
        let enemy = prefabs.admit_enemy(key);
        census.add("enemy", key, format!("admitted {key}"), enemy);
    }
    let characters = table(root, "excel/character_table.json")?;
    let modules = table(root, "excel/uniequip_table.json")?;
    let modules = modules["equipDict"].as_object().ok_or("equipDict")?;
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
        for member in all {
            let module = member
                .module
                .as_ref()
                .map(|m| format!("{} {}", m.id, m.level));
            let build = format!(
                "{character} E{} L{} P{} skill {} {} module {module:?}",
                member.phase, member.level, member.potential, member.skill, member.skill_level,
            );
            let result = deploy(&data, &prefabs, &member);
            census.add("operator", &build, build.clone(), result);
        }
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
