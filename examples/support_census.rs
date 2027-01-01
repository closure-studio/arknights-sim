//! What loads and what does not, with every reason: each stage row, each enemy prefab and each operator, or
//! instead each recording of a directory.
#[allow(dead_code)] // `batch` is for the other examples.
mod trace_files;

use arknights_sim::each;
use arknights_sim::stage::{
    AssetKind, Failure, GameData, Input, LoadError, Member, Module, PrefabData, ReferenceProblem,
    Run, Stage,
};
use arknights_sim::trace::{self, Header};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::path::Path;

/// The ordinary deck used to load a reserve; terrain is checked at deployment (2BEEE90).
const STAGE: &str = "main_00-01";

/// The card of the first operator of a player. The card of a token is made from the number in it.
const CARD: u32 = 0x8000_0001;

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

impl Census {
    /// Each reason with the number of its entries and of those that have no other, the most first.
    fn shared(&self) -> Vec<(&str, usize, usize)> {
        let mut causes: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in self.reasons.values().flat_map(|(_, entries)| entries) {
            *causes.entry(entry).or_default() += 1;
        }
        let rows = self.reasons.iter().map(|(reason, (_, entries))| {
            let alone = entries.iter().filter(|own| causes[own.as_str()] == 1);
            (reason.as_str(), entries.len(), alone.count())
        });
        let mut rows: Vec<_> = rows.collect();
        rows.sort_by_key(|&(_, all, alone)| std::cmp::Reverse((all, alone)));
        rows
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

/// Each recording in `dir`, then by reason how many it keeps from loading and how many of these nothing else does.
fn recordings(data: &GameData, prefabs: &PrefabData, dir: &Path) -> Result<(), Box<dyn Error>> {
    let (paths, errors) = trace_files::files(dir);
    if errors != 0 || paths.is_empty() {
        return Err(format!("{}: require a directory of recordings", dir.display()).into());
    }
    let paths: Vec<_> = paths.into_iter().collect();
    let results = each(&paths, |path| {
        let header = Header::open(&dir.join(path)).map_err(|e| e.to_string())?;
        Ok::<_, String>(trace::load(&header, data, prefabs).map(|_| ()))
    });
    let mut census = Census::default();
    for (path, result) in paths.iter().zip(results) {
        let name = path.display().to_string();
        let result = result.map_err(|e| format!("{name}: {e}"))?;
        census.add("recording", &name, name.clone(), result);
    }
    let (loaded, all) = census.counts["recording"];
    println!("\nrecording: {loaded} of {all} load");
    println!("\nreasons (recordings, recordings with no other reason)");
    for (reason, all, alone) in census.shared() {
        println!("{all} {alone} {reason}");
    }
    Ok(())
}

/// The phase and level that something takes.
type Need = (usize, i32);

fn unlock(condition: &Value) -> Option<Need> {
    let level = condition["level"].as_i64()?;
    Some((condition["phase"].as_u64()? as usize, level as i32))
}

/// Every level of every skill (index, level), with what it takes: levels 2 to 7 are shared by the
/// skills, and those above are the masteries of each.
fn ranks(row: &Value) -> Option<Vec<((i32, i32), Need)>> {
    let shared = row["allSkillLvlup"].as_array()?;
    let mut all = Vec::new();
    for (skill, slot) in row["skills"].as_array()?.iter().enumerate() {
        let mut need = unlock(&slot["unlockCond"])?;
        all.push(((skill as i32, 1), need));
        let ups = shared.iter().chain(slot["levelUpCostCond"].as_array()?);
        for (rank, up) in (2..).zip(ups) {
            need = need.max(unlock(&up["unlockCond"])?);
            all.push(((skill as i32, rank), need));
        }
    }
    Some(all)
}

/// A module at one level, with what it takes.
type Fitted = (Module, Need);

/// Every level of a module. One without battle data has only the first.
fn fitted(id: &str, row: &Value, battle: &Value) -> Option<Vec<Fitted>> {
    let phase = row["unlockEvolvePhase"].as_u64()? as usize;
    let need = (phase, row["unlockLevel"].as_i64()? as i32);
    let count = battle["phases"].as_array().map_or(1, Vec::len) as i32;
    let one = |level: i32| {
        let id = id.to_owned();
        (Module { id, level }, need)
    };
    Some((1..=count).map(one).collect())
}

/// The configurations of an operator that a player can bring, from its row and its modules: in each phase
/// every level of every skill at the last level and the first, and every level of every module.
fn builds(character: &str, row: &Value, modules: &[Fitted]) -> Option<Vec<Member>> {
    let ranks = ranks(row)?;
    // Some have no potential to raise.
    let top = row["maxPotentialLevel"].as_u64()? as u32;
    let mut all = Vec::new();
    for (phase, data) in row["phases"].as_array()?.iter().enumerate() {
        let last = data["maxLevel"].as_i64()? as i32;
        // An operator goes without a skill only while it has none unlocked (35BD8A0).
        let picks = |level| {
            let open = ranks.iter().filter(|(_, need)| *need <= (phase, level));
            let mut open: Vec<_> = open.map(|&(pick, _)| pick).collect();
            if open.is_empty() {
                open.push((-1, 0));
            }
            open
        };
        let mut add = |level, potential, (skill, skill_level), module| {
            all.push(Member {
                card: CARD,
                character: character.into(),
                phase,
                level,
                favor: 0,
                potential,
                skill,
                skill_level,
                skin: None,
                module,
            });
        };
        for pick in picks(last) {
            add(last, top, pick, None);
        }
        let mut first = picks(1);
        first.retain(|(_, rank)| [0, 1, 7, 9].contains(rank));
        for pick in first {
            add(1, 0, pick, None);
        }
        let mut with = picks(last);
        with.retain(|(_, rank)| [0, 1, 7, 10].contains(rank));
        for (module, _) in modules.iter().filter(|(_, need)| *need <= (phase, last)) {
            for &pick in &with {
                add(last, top, pick, Some(module.clone()));
            }
        }
    }
    Some(all)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let (root, dir, replays) = match args.as_slice() {
        [root, dir] => (root, dir, None),
        [root, dir, replays] => (root, dir, Some(replays)),
        _ => {
            return Err(
                "usage: support_census <data root> <prefab data dir> [recordings dir]".into(),
            );
        }
    };
    let root = Path::new(root);
    let data = GameData::open(root)?;
    let prefabs = PrefabData::open(Path::new(dir))?;
    if let Some(replays) = replays {
        return recordings(&data, &prefabs, Path::new(replays));
    }
    let mut census = Census::default();
    let rows = table(root, "excel/stage_table.json")?;
    let ids: Vec<_> = data.stage_ids().collect();
    let stages = each(&ids, |id| Stage::load(&data, id, &prefabs).map(|_| ()));
    for (id, stage) in ids.into_iter().zip(stages) {
        // A row that only tells a story has no battle to load.
        let story = rows["stages"][id]["isStoryOnly"] == true;
        let kind = if story { "story" } else { "stage" };
        census.add(kind, id, format!("stage {id}"), stage);
    }
    let keys: Vec<_> = prefabs.enemy_keys().collect();
    let enemies = each(&keys, |key| prefabs.admit_enemy(key));
    for (key, enemy) in keys.into_iter().zip(enemies) {
        census.add("enemy", key, format!("admitted {key}"), enemy);
    }
    let rows = table(root, "levels/enemydata/enemy_database.json")?;
    let mut levels = Vec::new();
    for row in rows["enemies"].as_array().ok_or("enemies")? {
        let id = row["key"].as_str().ok_or("enemies[].key")?;
        for level in row["value"].as_array().ok_or("enemies[].value")? {
            let level = level["level"].as_i64().ok_or("enemies[].value[].level")?;
            levels.push((id, level as i32));
        }
    }
    levels.sort_unstable();
    let enemies = each(&levels, |&(id, level)| data.load_enemy(&prefabs, id, level));
    for ((id, level), enemy) in levels.into_iter().zip(enemies) {
        let name = match level {
            0 => id.to_owned(),
            _ => format!("{id} level {level}"),
        };
        census.add("enemy data", &name, format!("loaded {name}"), enemy);
    }
    let characters = table(root, "excel/character_table.json")?;
    // The other forms of an operator.
    let forms = table(root, "excel/char_patch_table.json")?;
    let forms = forms["patchChars"].as_object().ok_or("patchChars")?;
    let modules = table(root, "excel/uniequip_table.json")?;
    let modules = modules["equipDict"].as_object().ok_or("equipDict")?;
    let battle = table(root, "excel/battle_equip_table.json")?;
    let mut operators = Vec::new();
    let characters = characters.as_object().ok_or("character_table")?;
    for (character, row) in characters.iter().chain(forms) {
        // The others are tokens and traps, which no squad has.
        if !character.starts_with("char_") {
            continue;
        }
        // A module of one form names it, and `charId` is then that of the first.
        let owner = |m: &Value| m["tmplId"].as_str().or(m["charId"].as_str()) == Some(character);
        let own = modules.iter().filter(|(_, m)| owner(m));
        let own: Option<Vec<_>> = own.map(|(id, m)| fitted(id, m, &battle[id])).collect();
        let own = own.ok_or_else(|| format!("{character}: modules"))?.concat();
        let mut all =
            builds(character, row, &own).ok_or_else(|| format!("{character}: unlocks"))?;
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_reason_counts_the_entries_that_it_alone_refuses() {
        let entries = |names: &[&str]| (1, names.iter().map(|own| own.to_string()).collect());
        let census = Census {
            reasons: [
                ("x".to_owned(), entries(&["a", "b"])),
                ("y".to_owned(), entries(&["b"])),
            ]
            .into(),
            ..Census::default()
        };
        assert_eq!(census.shared(), [("x", 2, 1), ("y", 1, 0)]);
    }

    fn at(phase: i32, level: i32) -> Value {
        json!({ "unlockCond": { "phase": phase, "level": level } })
    }

    #[test]
    fn a_player_brings_only_what_is_unlocked() {
        let phases = json!([{ "maxLevel": 50 }, { "maxLevel": 80 }, { "maxLevel": 90 }]);
        let skill = |phase| {
            let mut skill = at(phase, 1);
            skill["levelUpCostCond"] = json!([at(2, 1), at(2, 1), at(2, 1)]);
            skill
        };
        let shared = json!([at(0, 1), at(0, 1), at(0, 1), at(1, 1), at(1, 1), at(1, 1)]);
        let row = json!({
            "maxPotentialLevel": 5, "phases": phases,
            "skills": [skill(0), skill(2)], "allSkillLvlup": shared
        });
        let module = json!({ "unlockEvolvePhase": 2, "unlockLevel": 60 });
        let module = fitted("m", &module, &json!({ "phases": [{}, {}, {}] })).unwrap();
        let all = builds("c", &row, &module).unwrap();
        let top = |phase, skill| {
            let own = all.iter().filter(|m| (m.phase, m.skill) == (phase, skill));
            own.map(|m| m.skill_level).max()
        };
        assert_eq!(
            [0, 1, 2].map(|phase| top(phase, 0)),
            [Some(4), Some(7), Some(10)]
        );
        assert_eq!([0, 1, 2].map(|phase| top(phase, 1)), [None, None, Some(10)]);
        assert!(all.iter().all(|m| m.skill >= 0));
        assert_eq!(all.iter().map(|m| m.potential).max(), Some(5));
        let with: Vec<_> = all.iter().filter(|m| m.module.is_some()).collect();
        assert!(with.iter().all(|m| (m.phase, m.level) == (2, 90)));

        let none = json!({
            "maxPotentialLevel": 0, "phases": [{ "maxLevel": 30 }],
            "skills": [], "allSkillLvlup": []
        });
        let all = builds("c", &none, &[]).unwrap();
        assert!(!all.is_empty() && all.iter().all(|m| (m.skill, m.potential) == (-1, 0)));
    }
}
