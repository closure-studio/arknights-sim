//! What a run needs beside what names it: from the names that a squad gives, along the references.
use super::GameData;
use super::prefab::{AssetKind, PrefabData};
use crate::engine::{Blackboard, BlackboardValue};
use crate::parts::buff::Request;
use crate::parts::node::{Subject, Templates, User, node_name};
use crate::parts::{NODES, find};
use crate::read::{Failure, Log, Result, every};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// What a run can need by what names it, used or not.
pub(super) struct Collected {
    /// The buff templates by name.
    pub templates: BTreeMap<String, Value>,
    /// The projectiles that something launches.
    shots: Vec<String>,
    /// The classes of the nodes, each with the template, projectile or else record where it is first.
    nodes: BTreeMap<String, String>,
}

/// The buff templates of these `requests`, those of the breaks of the elements and those that they create, each
/// once, by name, with those of the projectiles that these decoded records or actions and these `boards` name. One that
/// a table lacks is left out: whoever uses it reports that.
pub(super) fn templates<'a>(
    log: &Log,
    data: &GameData,
    requests: impl Iterator<Item = &'a Request>,
    prefabs: &PrefabData,
    launchers: impl Iterator<Item = Value>,
    boards: impl Iterator<Item = &'a Blackboard>,
) -> Result<Collected> {
    let mut found = BTreeMap::new();
    let mut wanted = Vec::new();
    let mut shots = Shots::new(prefabs);
    for request in requests {
        let board = match request {
            Request::Own(own) => {
                wanted.extend(own.template.clone());
                &own.board
            }
            Request::Entry { key, board, .. } => {
                shots.buff(log, data, key, &mut wanted)?;
                board
            }
        };
        shots.board(log, data, board, &mut wanted)?;
    }
    for record in launchers {
        shots.references(log, data, &record, &mut wanted)?;
        shots.launches(&record);
    }
    for board in boards {
        shots.board(log, data, board, &mut wanted)?;
    }
    shots.look_into(log, data, &mut wanted)?;
    // 3019378: an attack can create its element hit without requesting any buffs.
    if wanted.is_empty() && !shots.element {
        return Ok(shots.collected(found));
    }
    for key in data.breaks.values().flat_map(|row| &row.buffs) {
        shots.buff(log, data, key, &mut wanted)?;
    }
    while let Some(name) = wanted.pop() {
        if found.contains_key(&name) {
            continue;
        }
        let Some(template) = data.templates.get(log, &name)? else {
            continue;
        };
        shots.place = format!("template {name}");
        shots.references(log, data, &template, &mut wanted)?;
        shots.launches(&template);
        shots.look_into(log, data, &mut wanted)?;
        found.insert(name, template);
    }
    Ok(shots.collected(found))
}

impl Collected {
    /// Reports what a refused load lacks beside what refused it. A reader stops at its first fault, and nobody
    /// reads what only a refused part names. So each template and projectile is read here by itself, and of its
    /// faults only a class or event that nothing has counts: the others can come from the empty board. What only
    /// the modes in `allowed` lack keeps nothing from loading.
    pub fn inventory<'a>(
        &self,
        log: &Log,
        (data, prefabs): (&GameData, &PrefabData),
        file: &Path,
        allowed: impl Iterator<Item = &'a Failure>,
    ) {
        let found = Log::load::<()>(|log| {
            for (class, place) in &self.nodes {
                if find(NODES, class).is_none() {
                    log.report(Failure::Unregistered {
                        file: file.into(),
                        path: place.clone(),
                        class: class.clone(),
                    });
                }
            }
            let tables = (&data.buffs, &data.breaks);
            let mut t = Templates::new(NODES, &self.templates, tables, (&data.root, prefabs));
            let (board, path) = (Blackboard::default(), "inventory");
            let user = User { log, file, path };
            let templates = self.templates.keys();
            let read = templates.map(|name| t.read(&[(name, Subject { own: true })], &board, user));
            let read = every(read);
            let shots = self.shots.iter().map(|key| t.projectile(key, &board, user));
            read.and(every(shots)).map(|_| ())
        });
        if let Err(found) = found {
            log.report_missing(&found, allowed);
        }
    }
}

/// The projectiles that something launches, each once, and how many of them have been looked into.
struct Shots<'p> {
    prefabs: &'p PrefabData,
    buffs: std::collections::BTreeSet<String>,
    keys: Vec<String>,
    next: usize,
    element: bool,
    /// What is being looked through.
    place: String,
    nodes: BTreeMap<String, String>,
}
impl<'p> Shots<'p> {
    fn new(prefabs: &'p PrefabData) -> Self {
        Self {
            prefabs,
            buffs: Default::default(),
            keys: Vec::new(),
            next: 0,
            element: false,
            place: "record".into(),
            nodes: BTreeMap::new(),
        }
    }
    fn collected(self, templates: BTreeMap<String, Value>) -> Collected {
        Collected {
            templates,
            shots: self.keys,
            nodes: self.nodes,
        }
    }
    /// Adds the projectile `key`, if there is one.
    fn add(&mut self, key: &str) {
        let known = self.prefabs.contains(AssetKind::Projectile, key);
        if known && self.keys.iter().all(|own| own != key) {
            self.keys.push(key.to_owned());
        }
    }
    /// Adds every projectile that `value` names: fields of many names and the entries of boards do.
    fn launches(&mut self, value: &Value) {
        match value {
            Value::Object(members) => {
                if let Some(nodes) = nodes(members) {
                    self.launches(&nodes);
                }
                members.values().for_each(|value| self.launches(value));
            }
            Value::Array(values) => values.iter().for_each(|value| self.launches(value)),
            Value::String(text) => self.add(text),
            _ => {}
        }
    }
    /// Adds the templates of the buffs of the new ones to `names`, and what they launch in turn.
    fn look_into(&mut self, log: &Log, data: &GameData, names: &mut Vec<String>) -> Result<()> {
        while let Some(key) = self.keys.get(self.next) {
            let record = self.prefabs.value(log, AssetKind::Projectile, key)?;
            let record = self
                .prefabs
                .named(record.expect("only such keys are added"));
            self.place = format!("projectile {key}");
            self.next += 1;
            self.references(log, data, &record, names)?;
            self.launches(&record);
        }
        Ok(())
    }
    fn board(
        &mut self,
        log: &Log,
        data: &GameData,
        board: &Blackboard,
        names: &mut Vec<String>,
    ) -> Result<()> {
        for (key, value) in board.entries() {
            if let BlackboardValue::String(text) = value {
                self.add(text);
                if key.eq_ignore_ascii_case("buff_key") {
                    self.buff(log, data, text, names)?;
                }
            }
        }
        Ok(())
    }
    /// Adds the template of the buff `key` of the table to `names`, and what its board launches.
    fn buff(
        &mut self,
        log: &Log,
        data: &GameData,
        key: &str,
        names: &mut Vec<String>,
    ) -> Result<()> {
        // A table entry's own board can refer back to the same entry.
        if !self.buffs.insert(key.to_owned()) {
            return Ok(());
        }
        if let Some(entry) = data.buffs.raw(log, key)? {
            names.extend(entry["templateKey"].as_str().map(str::to_owned));
            self.references(log, data, &entry["blackboard"], names)?;
            self.launches(&entry);
        }
        Ok(())
    }
    /// Adds the templates of the buffs that `value` holds to `names`.
    fn references(
        &mut self,
        log: &Log,
        data: &GameData,
        value: &Value,
        names: &mut Vec<String>,
    ) -> Result<()> {
        let below: Vec<_> = match value {
            Value::Object(members) => {
                let text = |name| members.get(name).and_then(Value::as_str);
                let node = text("$type").filter(|t| t.starts_with("Torappu.Battle.Action.Nodes+"));
                if let Some(class) = node {
                    let place = self.nodes.entry(node_name(class).into());
                    place.or_insert_with(|| self.place.clone());
                }
                if let Some(nodes) = nodes(members) {
                    self.references(log, data, &nodes, names)?;
                }
                self.element |= members.get("_elementDamageType").is_some_and(|v| {
                    crate::entity::ELEMENT_NAMES
                        .iter()
                        .any(|&(name, kind)| *v == kind as i32 || *v == name)
                });
                // A prefab has a number for it.
                let listed = members.get("loadFromDB");
                let key = if listed.is_some_and(|on| *on == true || *on == 1) {
                    text("buffKey")
                } else if text("$type").map(crate::parts::node::node_name) == Some("CreateBuffById")
                {
                    // 31B4588 uses the literal when the board has no string.
                    text("_buffKey")
                } else if text("key").is_some_and(|k| k.eq_ignore_ascii_case("buff_key")) {
                    // Inline blackboard and EnsureBlackboardDefaultValue, respectively.
                    text("valueStr").or_else(|| text("valStr"))
                } else {
                    names.extend(text("templateKey").map(str::to_owned));
                    None
                };
                if let Some(key) = key {
                    self.buff(log, data, key, names)?;
                }
                // StealAttributeAbility has the names of its buffs in its code; the templates are the same for every
                // attribute.
                if members.contains_key("_stealOnceBBKey") {
                    for key in crate::parts::ability::steal::buffs("def") {
                        self.buff(log, data, &key, names)?;
                    }
                }
                members.values().collect()
            }
            Value::Array(values) => values.iter().collect(),
            _ => return Ok(()),
        };
        let mut below = below.into_iter();
        below.try_for_each(|value| self.references(log, data, value, names))
    }
}
/// The nodes of an ActionArray of a prefab.
fn nodes(members: &serde_json::Map<String, Value>) -> Option<Value> {
    serde_json::from_str(members.get("SerializedState")?.as_str()?).ok()
}

#[test]
fn the_unit_index_covers_effects_of_every_element_break() {
    use super::prefab::shipped::LEVEL_INPUTS;
    use std::iter::empty;

    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let buffs: Vec<_> = data
        .breaks
        .values()
        .flat_map(|row| &row.buffs)
        .map(|key| Request::Entry {
            key: key.clone(),
            board: Blackboard::default(),
            place: |_, _| {},
        })
        .collect();
    let raw = Log::load(|log| templates(log, &data, buffs.iter(), &LEVEL_INPUTS, empty(), empty()))
        .unwrap()
        .templates;
    let index = LEVEL_INPUTS.effects.as_ref().unwrap();
    let mut pending: Vec<_> = raw.values().collect();
    let mut keys = std::collections::BTreeSet::new();
    while let Some(node) = pending.pop() {
        match node {
            Value::Object(fields) => {
                if let Some(key) = fields.get("_effectKey") {
                    keys.insert(key.as_str().unwrap());
                }
                pending.extend(fields.values());
            }
            Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    keys.remove(""); // 31D9C40: a board supplies the effect of an empty key at runtime.
    assert!(!keys.is_empty());
    keys.retain(|key| !index.knows(key));
    assert!(keys.is_empty(), "missing effects: {keys:?}");
}

#[test]
fn pollution_collects_the_template_from_decoded_environment_actions() {
    use super::prefab::shipped::LEVEL_INPUTS;
    let key = "env_010_act31side_pollute";
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let record: Value = serde_json::from_str(
        LEVEL_INPUTS
            .asset_record(AssetKind::EnvSystem, key)
            .unwrap(),
    )
    .unwrap();
    let mut nodes: Value = serde_json::from_str(record[5][2][7][0].as_str().unwrap()).unwrap();
    let collect = |nodes: &Value| {
        Log::load(|log| {
            templates(
                log,
                &data,
                std::iter::empty(),
                &LEVEL_INPUTS,
                std::iter::once(nodes.clone()),
                std::iter::empty(),
            )
        })
        .unwrap()
        .templates
    };
    let found = collect(&nodes);
    for key in [
        "[env]effect_for_pollute",
        "[env]character_in_pollute",
        "[env]character_in_pollute[rally_first]",
    ] {
        assert!(found.contains_key(key), "{key}");
    }
    nodes[0]["_buff"]["templateKey"] = Value::from("missing_template");
    assert!(!collect(&nodes).contains_key("[env]effect_for_pollute"));
}

#[test]
fn only_grants_follow_buff_ids_including_board_fallbacks() {
    use super::prefab::shipped::LEVEL_INPUTS;
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let mut shots = Shots::new(&LEVEL_INPUTS);
    Log::load(|log| {
        let mut names = Vec::new();
        for (template, path) in [
            ("buff_yang", "/ON_BUFF_START/0/_succeedNodes/0"),
            ("enemy_erob_steal_energy", "/ON_BUFF_START/5/_conditionNode"),
        ] {
            let row = data.templates.get(log, template)?.unwrap();
            let node = row["eventToActions"].pointer(path).unwrap();
            shots.references(log, &data, node, &mut names)?;
            assert!(names.is_empty(), "{template}{path}");
        }
        let weak = data.templates.get(log, "weak[aura]")?.unwrap();
        shots.references(log, &data, &weak["eventToActions"], &mut names)?;
        assert_eq!(names, ["damage_scale[input]"]);
        let aura = data
            .templates
            .get(log, "act3autochess_bond_eff_doc[aura]")?
            .unwrap();
        let grant = &aura["eventToActions"]["ON_BUFF_TRIGGER"][1]["_succeedNodes"][2];
        shots.references(log, &data, grant, &mut names)?;
        assert_eq!(names.last().unwrap(), "damage_resistance");
        let inline = serde_json::json!({
            "blackboard": [{"key": "BUFF_KEY", "valueStr": "limit_bonus[def]"}],
            "_defaultSettings": [{"key": "buff_key", "valStr": "peak_performance[inf]"}]
        });
        shots.references(log, &data, &inline, &mut names)?;
        assert!(names.iter().any(|k| k == "limit_bonus[def]"));
        assert!(names.iter().any(|k| k == "peak_performance"));
        Ok(())
    })
    .unwrap();
}

#[test]
fn a_board_buff_key_brings_its_template_into_the_run() {
    use super::prefab::shipped::LEVEL_INPUTS;
    // sandbox_1_food_38 gives create_buff_by_id this board entry.
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let mut board = Blackboard::default();
    board.put(
        "Buff_Key",
        BlackboardValue::String("limit_bonus[def]".into()),
    );
    let raw = Log::load(|log| {
        templates(
            log,
            &data,
            [].iter(),
            &LEVEL_INPUTS,
            std::iter::empty(),
            [&board].into_iter(),
        )
    })
    .unwrap();
    assert!(raw.templates.contains_key("limit_bonus[def]"));
}

#[test]
fn tknogi_aura_triggers_the_db_buff_only_up_to_its_hp_threshold() {
    use crate::engine::{
        BattleController, BuffEvent, By, DamageType, Fp, Modifier, ObjectPtr, context::AttackInfo,
    };
    use crate::stage::{
        GridPosition, Input, Member, Operation, Run, prefab::shipped::LEVEL_INPUTS,
    };

    let ally = Member {
        card: 1,
        character: "char_281_popka".into(),
        phase: 0,
        level: 1,
        favor: 0,
        potential: 0,
        skill: -1,
        skill_level: 0,
        skin: None,
        module: None,
    };
    let support = Member {
        card: 2,
        character: "char_343_tknogi".into(),
        phase: 2,
        level: 80,
        potential: 5,
        ..ally.clone()
    };
    let deploy = |card, row| Operation {
        stamp: (card as f32 / 30.).to_bits(),
        op: 0,
        card,
        tile: GridPosition { row, col: 5 },
        direction: 2,
    };
    let input = Input {
        squad: vec![ally, support],
        operations: vec![deploy(1, 3), deploy(2, 4)],
    };
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let mut run = Run::load(&data, "main_01-01", &LEVEL_INPUTS, &input).unwrap();
    run.initial = run.cap;
    let mut b = BattleController::new(0);
    b.start_game(run.into());
    for _ in 0..30 {
        b.on_tick(|_, _| {});
    }
    let [target, source] = [0_usize, 1].map(|i| {
        b.operators()
            .find(|(id, _)| b.unit_key(*id) == input.squad[i].character)
            .unwrap()
            .0
    });
    let by = By::Only(Some(source));
    let aura = b.enabled_buffs(target, "tknogi_t_1", by).next().unwrap();
    let board = b.board(b.unit(target).buffs.board(aura.uid));
    let at = b.unit(target).max_hp() * Fp::from_float(board.number("hp_ratio").unwrap());
    let resistance = Fp::from_float(board.number("damage_resistance").unwrap());
    let one = Fp::from(1);
    let info = AttackInfo::new(one, DamageType::Physical, one);
    for (hp, protected) in [(at, true), (at + one, false)] {
        b.unit_mut(target).hp = hp;
        assert!(b.trigger_buffs(target, &["tknogi_t_1".into()], None, (false, false)));
        let child = b.enabled_buffs(target, "damage_resistance", by).next();
        assert_eq!(child.is_some(), protected);
        assert_eq!(b.unit(target).buffs.derived(aura.uid, 0), child);
        let mut hit = Modifier::damage(one, &info, None, ObjectPtr::new(&b, target));
        b.raise_modifier(BuffEvent::TakeDamage, target, &mut hit);
        assert_eq!(hit.value(), if protected { one - resistance } else { one });
    }
}

#[test]
fn a_refused_load_is_told_every_class_that_its_templates_lack() {
    use super::prefab::shipped::LEVEL_INPUTS;
    let data = GameData::open(Path::new("data/gamedata")).unwrap();
    let node = |class: &str| format!("Torappu.Battle.Action.Nodes+{class}, Assembly-CSharp");
    let template = serde_json::json!({
        "templateKey": "own", "effectKey": "", "onEventPriority": "DEFAULT",
        "eventToActions": {"ON_BUFF_START": [
            {"$type": node("Outer"), "_succeedNodes": [{"$type": node("Inner")}]},
            {"$type": node("Known")},
            {"$type": node("Allowed")},
        ]}
    });
    let mut shots = Shots::new(&LEVEL_INPUTS);
    let refused = |class: &str| Failure::Unregistered {
        file: "file".into(),
        path: "mode".into(),
        class: class.into(),
    };
    let error = Log::load::<()>(|log| {
        shots.references(log, &data, &template, &mut Vec::new())?;
        let raw = shots.collected([("own".to_owned(), template)].into());
        let first = log.report(refused("Known"));
        let allowed = refused("Allowed");
        let from = (&data, &*LEVEL_INPUTS);
        raw.inventory(log, from, Path::new("file"), std::iter::once(&allowed));
        Err(first)
    })
    .unwrap_err();
    let classes = error.failures().iter().map(|failure| match failure {
        Failure::Unregistered { class, .. } => class.as_str(),
        other => panic!("{other}"),
    });
    assert_eq!(classes.collect::<Vec<_>>(), ["Known", "Inner", "Outer"]);
}
