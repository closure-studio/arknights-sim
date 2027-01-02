//! LogExtraBattleInfo 3192774, BattleLogger.LogExtraBattleInfo 27D0C70.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController, Fp,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::read::{Object, Result, Rule::Data, Unused};
use std::collections::BTreeMap;

// 26D0594 / 27D5DE8: one accumulator for the whole battle, not for the reporting unit.
#[derive(Clone, Default)]
struct ExtraStats(BTreeMap<String, i32>);

#[derive(Debug)]
enum Kind {
    Simple,
    Frame,
    Detailed,
    Attribute(&'static str),
    Skill,
    Wave(String),
    Key(String),
}

#[derive(Debug)]
struct LogExtra {
    kind: Kind,
    key: String,
    from_board: bool,
    host: bool,
    target: ActionTargetType,
    addition: i32,
    addition_key: Option<String>,
}

// 31957C8/3195830, 3195A60: SIMPLE keyed by the fixed frame, not play time.
pub(in crate::parts) fn frame(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(LogExtra {
        kind: Kind::Frame,
        key: optional_key(n, "_key")?.unwrap_or_default(),
        from_board: false,
        host: false,
        target: target(n, "_target")?,
        addition: 1,
        addition_key: None,
    }))
}

pub(in crate::parts) fn extra(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let field = n.get("_logType")?;
    let kind = match field.string()? {
        "SIMPLE" => Kind::Simple,
        "DETAILED" => Kind::Detailed,
        "CHARACTER_SKILL" => Kind::Skill,
        "ATTRIBUTE" => Kind::Attribute(one_of(
            n,
            "_attributeType",
            &[
                ("HP_RATIO", "HP_RATIO"),
                ("SP", "SP"),
                ("NONE", "NONE"),
                ("COST", "COST"),
            ],
            Data("require a LogAttributeType"),
        )?),
        name @ ("HIDDEN_WAVE_START" | "HIDDEN_WAVE_END") => Kind::Wave(name.into()),
        name @ ("NONE" | "PLAY_TIME" | "RUNE") => Kind::Key(name.into()),
        _ => return Err(field.reject(Data("require a LogType"))),
    };
    if !matches!(kind, Kind::Attribute(_)) {
        n.ignore(Unused::Native, &["_attributeType"]);
    }
    Ok(Box::new(LogExtra {
        kind,
        key: optional_key(n, "_key")?.unwrap_or_default(),
        from_board: n.bool("_loadKeyFromBlackBoard")?,
        host: n.bool("_countInHostIfToken")?,
        target: target(n, "_target")?,
        addition: n.int("_additionValue")?,
        addition_key: optional_key(n, "_additionValueKey")?,
    }))
}

// FP is not IFormattable: even {3:F4} calls FP.ToString (9077BC0, 99EE300), then Single G7.
fn fp_text(value: Fp) -> String {
    if value == Fp::from(0) {
        return "0".into();
    }
    let number = value.as_float();
    let exact = format!("{:.32e}", number.abs());
    let (mantissa, exponent) = exact.split_once('e').unwrap();
    let mut exponent = exponent.parse::<i32>().unwrap();
    // DoubleToNumber 922B498 rounds a trailing five up, not to even.
    let digits = mantissa.replace('.', "");
    let mut rounded = digits[..7].parse::<u32>().unwrap() + u32::from(digits.as_bytes()[7] >= b'5');
    if rounded == 10_000_000 {
        rounded /= 10;
        exponent += 1;
    }
    let mut text = rounded.to_string();
    // FormatGeneral 922F11C / 922F410.
    let scientific = !(-4..7).contains(&exponent);
    if scientific {
        text.insert(1, '.');
    } else if exponent < 0 {
        text = format!("0.{}{text}", "0".repeat((-exponent - 1) as usize));
    } else {
        text.insert(exponent as usize + 1, '.');
    }
    text.truncate(text.trim_end_matches('0').trim_end_matches('.').len());
    if scientific {
        text.push_str(&format!("E{exponent:+03}"));
    }
    if number < 0. {
        text.insert(0, '-');
    }
    text
}

fn count(b: &mut BattleController, name: String) -> &mut i32 {
    if b.mode_state.find::<ExtraStats>().is_none() {
        b.mode_state.add(ExtraStats::default());
    }
    b.mode_state
        .get_mut::<ExtraStats>()
        .0
        .entry(name)
        .or_default()
}

pub(in crate::parts) fn add(b: &mut BattleController, name: String, addition: i32) {
    let count = count(b, name);
    *count = count.wrapping_add(addition);
}

fn key<'a>(
    b: &'a BattleController,
    board: Option<&BoardRef>,
    from_board: bool,
    fallback: &'a str,
) -> &'a str {
    if from_board {
        b.board(board).text("key").unwrap_or(fallback)
    } else {
        fallback
    }
}

#[derive(Debug)]
struct LogExtraBattleInfoForTile(String);

pub(in crate::parts) fn tile(n: &mut Object<'_>) -> Result<Box<dyn ActionNode>> {
    let info = n.get("_infoType")?;
    info.require(
        info.string()? == "DYNAMIC_BUFF_TILE_MODE",
        Data("require DYNAMIC_BUFF_TILE_MODE"),
    )?;
    Ok(Box::new(LogExtraBattleInfoForTile(
        optional_key(n, "_key")?.unwrap_or_default(),
    )))
}

impl ActionNode for LogExtraBattleInfoForTile {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // 31952A8–31953EC: only DynamicBuffTileFixed, not every tile with modes.
        let Some(mode) = s
            .tile
            .filter(|&g| b.tile(g).class.is_fixed_dynamic())
            .and_then(|g| b.tile_mode(g))
        else {
            return false;
        };
        add(b, format!("SIMPLE,{},{}", self.0, mode as i32), 1);
        true
    }
}

#[derive(Debug)]
enum TimeLog {
    Buff(String),
    Play(ActionTargetType, String),
}

pub(in crate::parts) fn buff_time(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let info = n.get("_infoType")?;
    info.require(
        info.string()? == "EXISTING_TIME",
        Data("require EXISTING_TIME"),
    )?;
    let key = optional_key(n, "_key")?.unwrap_or_default();
    Ok(Box::new(TimeLog::Buff(format!(
        "PLAY_TIME,{key},existing_time"
    ))))
}

pub(in crate::parts) fn play_time(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(TimeLog::Play(
        target(n, "_target")?,
        optional_key(n, "_key")?.unwrap_or_default(),
    )))
}

impl ActionNode for TimeLog {
    fn allowed_source(&self) -> SourceType {
        match self {
            Self::Buff(_) => BUFF,
            Self::Play(..) => ALL,
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let millis = |t: Fp| (t * Fp::from(1000)).as_int();
        match self {
            // 3194E4C / 3194F84: LogType 7, accumulated across buff instances.
            Self::Buff(name) => {
                let Some(buff) = s.buff.and_then(|id| b.unit(id.target).buffs.state(id.uid)) else {
                    return false;
                };
                add(b, name.clone(), millis(buff.existing));
            }
            // 31954E4 / 3195728: the overwrite overload (27D4398).
            Self::Play(who, key) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let name = format!("PLAY_TIME,{},{key}", b.unit_key(id));
                *count(b, name) = millis(b.fixed_play_time());
            }
        }
        true
    }
}

#[derive(Debug)]
struct Global {
    prefix: String,
    key: String,
    from_board: bool,
    addition: i32,
}

fn prefix(n: &mut Object<'_>, reserve_unit: bool) -> Result<String> {
    let field = n.get("_logType")?;
    match field.string()? {
        // 3196840: only SIMPLE of WithNoTarget reserves an empty unit column.
        "SIMPLE" if reserve_unit => Ok("SIMPLE,,".into()),
        kind @ ("NONE" | "SIMPLE" | "DETAILED" | "ATTRIBUTE" | "CHARACTER_SKILL"
        | "HIDDEN_WAVE_START" | "HIDDEN_WAVE_END" | "PLAY_TIME" | "RUNE") => Ok(format!("{kind},")),
        _ => Err(field.reject(Data("require a LogType"))),
    }
}

// 3194700: the key already contains any unit column.
pub(in crate::parts) fn unsafe_log(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Global {
        prefix: prefix(n, false)?,
        key: optional_key(n, "_key")?.unwrap_or_default(),
        from_board: false,
        addition: 1,
    }))
}

pub(in crate::parts) fn global(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Global {
        prefix: prefix(n, true)?,
        key: optional_key(n, "_key")?.unwrap_or_default(),
        from_board: n.bool("_loadKeyFromBlackBoard")?,
        addition: n.int("_additionValue")?,
    }))
}
impl ActionNode for Global {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let name = self.prefix.clone() + key(b, board, self.from_board, &self.key);
        add(b, name, self.addition);
        true
    }
}

impl ActionNode for LogExtra {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let key = key(b, board, self.from_board, &self.key);
        let Some(mut id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.host {
            id = b.fetch_host(id).unwrap_or(id);
        }
        let name = match &self.kind {
            Kind::Frame => format!("SIMPLE,{},{}_{key}", b.unit_key(id), b.fixed_frame_cnt()),
            Kind::Simple => format!("SIMPLE,{},{key}", b.unit_key(id)),
            Kind::Detailed => format!("DETAILED,{},{},{key}", b.unit_key(id), b.instance_uid(id)),
            Kind::Attribute(attr) => {
                let unit = b.unit_key(id);
                match *attr {
                    "HP_RATIO" => format!(
                        "ATTRIBUTE,{unit},{attr},{}",
                        fp_text(crate::parts::target::sort::hp_ratio(b, id))
                    ),
                    "SP" => format!(
                        "ATTRIBUTE,{unit},{attr},{},{}",
                        b.instance_uid(id),
                        fp_text(b.unit(id).sp.value())
                    ),
                    _ => format!("ATTRIBUTE,{unit},{attr},0"),
                }
            }
            Kind::Skill => {
                let Some(source) = s
                    .source
                    .filter(|&src| b.is_character(src) && b.has_skill(src))
                else {
                    return false;
                };
                format!(
                    "CHARACTER_SKILL,{},{},{},{key}",
                    b.unit_key(source),
                    b.instance_uid(source),
                    b.skill(source).state.count
                )
            }
            Kind::Wave(kind) => {
                if !b.is_enemy(id) {
                    return false;
                }
                format!(
                    "{kind},{}",
                    b.enemy(id)
                        .options
                        .hidden_group
                        .as_deref()
                        .unwrap_or_default()
                )
            }
            Kind::Key(kind) => format!("{kind},{key}"),
        };
        let addition = self
            .addition_key
            .as_deref()
            .and_then(|k| b.board(board).int(k))
            .unwrap_or(self.addition);
        add(b, name, addition);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Blackboard, BlackboardValue, BuffEvent, Reason, edited_neighbours};
    use crate::entity::BuffTemplate;
    use crate::parts::{
        NODES,
        buff::BuffTable,
        node::{Subject, Templates, User},
    };
    use crate::read::{LoadError, Log, Table};
    use crate::stage::{
        AssetKind,
        prefab::shipped::{LEVEL_INPUTS, Shipped},
    };
    use serde_json::Value;
    use std::{path::Path, sync::LazyLock};

    fn template(
        key: &str,
        edit: impl FnOnce(&mut Value),
    ) -> std::result::Result<BuffTemplate, LoadError> {
        const FILE: &str = "data/gamedata/battle/buff_template_data.json";
        static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
        let file = Path::new(FILE);
        let root = Path::new("data/gamedata");
        Log::load(|log| {
            let mut row = TABLE.get(log, key)?.unwrap();
            edit(&mut row["eventToActions"]);
            let raw = BTreeMap::from([(key.to_owned(), row)]);
            let buffs = BuffTable::new(root);
            let breaks = BTreeMap::new();
            let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
            t.read(
                &[(key, Subject { own: true })],
                &Blackboard::default(),
                User {
                    log,
                    file,
                    path: key,
                },
            )?;
            Ok(t.read.remove(key).unwrap())
        })
    }

    #[test]
    fn durcar_time_accumulates_but_garage_overwrites_play_time() {
        use crate::parts::node::event_tests::{node, owner};
        let age = node(
            "enemy_durcar_suicide",
            "LogExtraBattleInfoForBuff",
            "_infoType",
        );
        let play = node(
            "garage_s[log]",
            "LogExtraBattleInfoForCurrentPlayTime",
            "_target",
        );
        let (mut b, id, _, mut s) = owner();
        let buff = s.buff.unwrap();
        let elapsed = b.unit(id).buffs.state(buff.uid).unwrap().existing;
        let age_ms = (elapsed * Fp::from(1000)).as_int();
        assert!(age_ms > 0);
        let play_key = format!("PLAY_TIME,{},last_cast", b.unit_key(id));
        for n in 1..=2 {
            assert!(b.run_actions(&age, None, BUFF, &mut s));
            assert!(b.run_actions(&play, None, BUFF, &mut s));
            let stats = &b.mode_state.get::<ExtraStats>().0;
            assert_eq!(
                stats["PLAY_TIME,enemy_1265_durcar,existing_time"],
                n * age_ms
            );
            assert_eq!(
                stats[&play_key],
                (b.fixed_play_time() * Fp::from(1000)).as_int()
            );
        }
        s.buff = None;
        assert!(!b.run_actions(&age, None, BUFF, &mut s));
        assert!(!b.run_actions(&play, None, BUFF, &mut s));
    }

    #[test]
    fn durcar_unsafe_uses_the_literal_key_even_without_a_target() {
        use crate::parts::node::event_tests::{checked_node, token_projectile::prefab_node};
        let mut row = prefab_node(
            AssetKind::Enemy,
            "enemy_1265_durcar",
            "LogExtraBattleInfoUnsafe",
        );
        let simple = checked_node(row.clone(), "_logType");
        row["_logType"] = serde_json::json!("DETAILED");
        let detailed = checked_node(row, "_logType");
        let mut b = BattleController::new(0);
        let mut s = b.snapshot();
        for list in [&simple, &simple, &detailed] {
            assert!(b.run_actions(list, None, BUFF, &mut s));
        }
        let stats = &b.mode_state.get::<ExtraStats>().0;
        assert_eq!(stats["SIMPLE,enemy_1265_durcar,kill_others"], 2);
        assert_eq!(stats["DETAILED,enemy_1265_durcar,kill_others"], 1);
    }

    #[test]
    fn b5_winfire_groups_only_the_same_fixed_frame() {
        let row = template("trap_winfrie_burn_log", |events| {
            events["ON_BUFF_START"].as_array_mut().unwrap().remove(0);
        })
        .unwrap();
        let list = &row.lists[&BuffEvent::BuffStart];
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        assert!(!b.run_actions(list, None, BUFF, &mut s));
        s.buff = b
            .add_buff(
                id,
                Some(id),
                crate::engine::Buff {
                    key: "test".into(),
                    lifetime: None,
                    modifiers: vec![],
                    flags: vec![],
                },
            )
            .unwrap();
        let key = |b: &BattleController| {
            format!(
                "SIMPLE,{},{}_burning_count",
                b.unit_key(id),
                b.fixed_frame_cnt()
            )
        };
        let first = key(&b);
        for _ in 0..2 {
            assert!(b.run_actions(list, None, BUFF, &mut s));
        }
        b.on_tick(|_, _| {});
        assert!(b.run_actions(list, None, BUFF, &mut s));
        let counts = &b.mode_state.get::<ExtraStats>().0;
        assert_eq!(counts[&first], 2);
        assert_eq!(counts[&key(&b)], 1);
    }

    #[test]
    fn crate_passive_counts_death_not_withdrawal_and_clones_keep_their_own_totals() {
        let passive = Shipped::open()
            .ability(AssetKind::Token, "trap_001_crate", "PassiveBuffAbility")
            .unwrap();
        let data = &passive.specs[0].meta.passive[0];
        let key = data.template.as_deref().unwrap();
        let loaded = template(key, |_| {}).unwrap();
        let list = loaded.lists[&BuffEvent::OwnerKilled].clone();
        let (mut b, id, _) = edited_neighbours(|run| {
            run.templates.insert(key.into(), loaded);
        });
        let board = data.join(&Blackboard::default());
        let buff = b
            .create_buff((id, Some(id)), data, board, None, None)
            .unwrap();
        let h = b.unit(id).buffs.board(buff.uid).unwrap().clone();
        let mut s = b.snapshot();
        assert!(!b.run_actions(&list, Some(&h), BUFF, &mut s));
        assert!(b.mode_state.find::<ExtraStats>().is_none());
        s.buff = Some(buff);
        assert!(b.run_actions(&list, Some(&h), BUFF, &mut s));
        let name = format!("SIMPLE,{},killed", b.unit_key(id));
        let mut other = b.clone();
        b.finish_me(id, Reason::HpZero);
        other.finish_me(id, Reason::Withdraw);
        assert_eq!(b.mode_state.get::<ExtraStats>().0[&name], 2);
        assert_eq!(other.mode_state.get::<ExtraStats>().0[&name], 1);
    }

    #[test]
    fn tile_logger_requires_a_fixed_dynamic_tile_even_from_a_buff() {
        let row = template("log_killed", |events| {
            events["ON_OWNER_KILLED"] = serde_json::json!([{
                "$type": "Torappu.Battle.Action.Nodes+LogExtraBattleInfoForTile",
                "_infoType": "DYNAMIC_BUFF_TILE_MODE", "_key": "from_buff"
            }]);
        })
        .unwrap();
        let list = &row.lists[&BuffEvent::OwnerKilled];
        assert_eq!(list.shared(0).allowed_source(), BUFF);
        let data = crate::stage::GameData::open(Path::new("data/gamedata")).unwrap();
        let stage = crate::stage::Stage::load(&data, "act16d5_02", &LEVEL_INPUTS).unwrap();
        let at = crate::stage::GridPosition { row: 4, col: 3 };
        let (mut b, _, _) = edited_neighbours(|run| {
            *run.stage.map.tile_mut(at) = stage.map.tile(at).clone();
        });
        let mut s = b.snapshot();
        assert!(!b.run_actions(list, None, BUFF, &mut s));
        assert_eq!(b.tile_mode(at), Some(1));
        s.tile = Some(at);
        assert!(!b.run_actions(list, None, BUFF, &mut s));
        assert!(b.mode_state.find::<ExtraStats>().is_none());
    }

    #[test]
    fn reed_settlement_counts_the_current_mode_once_per_tile() {
        use crate::engine::GameResult;
        use crate::stage::{GameData, Input, Run};
        let data = GameData::open(Path::new("data/gamedata")).unwrap();
        let run = Run::load(&data, "act22side_02", &LEVEL_INPUTS, &Input::default()).unwrap();
        let mut b = BattleController::new(0);
        b.start_game(run.into());
        let at = b
            .all_tiles()
            .find(|&g| &*b.tile(g).key == "tile_reedf")
            .unwrap();
        assert!(b.switch_tile(at, 2));
        let count = |b: &BattleController, key: &str| {
            b.mode_state
                .find::<ExtraStats>()
                .and_then(|s| s.0.get(key))
                .copied()
        };
        assert_eq!(count(&b, "SIMPLE,tile_reed_mode,0"), None);
        b.finish_game(GameResult::Lose, false, None);
        assert_eq!(count(&b, "SIMPLE,tile_reed_mode,0"), Some(10));
        assert_eq!(count(&b, "SIMPLE,tile_reed_mode,2"), Some(1));
    }

    #[test]
    fn melee_built_aggregates_without_a_target_and_only_reads_key_on_request() {
        let load = |kind: &str, read: bool| {
            template("common_char_melee_built", |events| {
                let start = &mut events["ON_BUFF_START"];
                let mut action = start[0]["_succeedNodes"][0]["_succeedNodes"][0].take();
                action["_loadKeyFromBlackBoard"] = read.into();
                action["_logType"] = kind.into();
                *start = Value::Array(vec![action]);
            })
        };
        let (mut b, _, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "key", BlackboardValue::String("test".into()));
        for (kind, read, name, n) in [
            ("SIMPLE", false, "SIMPLE,,melee_built", 1),
            ("SIMPLE", true, "SIMPLE,,test", 1),
            ("SIMPLE", false, "SIMPLE,,melee_built", 2),
            ("PLAY_TIME", true, "PLAY_TIME,test", 1),
        ] {
            let row = load(kind, read).unwrap();
            assert!(b.run_actions(&row.lists[&BuffEvent::BuffStart], Some(&h), BUFF, &mut s));
            assert_eq!(b.mode_state.get::<ExtraStats>().0[name], n);
        }
        assert!(
            load("UNKNOWN", false)
                .err()
                .unwrap()
                .to_string()
                .contains("_logType")
        );
    }

    #[test]
    fn log_keys_and_signed_increments_come_from_the_running_board() {
        let read = |field: &str, value: &str| {
            template("log_killed", |events| {
                events["ON_OWNER_KILLED"][0][field] = value.into();
            })
        };
        let row = read("_additionValueKey", "cnt").unwrap();
        let list = &row.lists[&BuffEvent::OwnerKilled];
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b
            .enabled_buffs(id, "moeshd_t_1[self]", crate::engine::By::Anyone)
            .next();
        let h = b.boards.insert(Blackboard::default());
        b.write(Some(&h), "key", BlackboardValue::String("test".into()));
        let name = format!("SIMPLE,{},test", b.unit_key(id));
        for (n, want) in [(0., 0), (3., 3), (-1.5, 1)] {
            b.write(Some(&h), "cnt", BlackboardValue::Number(n));
            assert!(b.run_actions(list, Some(&h), BUFF, &mut s));
            assert_eq!(b.mode_state.get::<ExtraStats>().0[&name], want);
        }
        let wave = template("log_hidden_wave[start_end]", |_| {}).unwrap();
        assert!(!b.run_actions(&wave.lists[&BuffEvent::BuffStart], Some(&h), BUFF, &mut s));
        assert_eq!(b.mode_state.get::<ExtraStats>().0.len(), 1);
        for field in ["_logType", "_target"] {
            let why = read(field, "INVALID").err().unwrap().to_string();
            assert!(
                why.contains(field) && why.contains("buff_template_data.json"),
                "{why}"
            );
        }
    }

    #[test]
    fn detailed_and_sp_keys_include_uid_but_hp_ratio_does_not() {
        use crate::engine::{By, Modifier, ObjectPtr};
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        let h = b.boards.insert(Blackboard::default());
        let unit = b.unit_key(id).to_owned();
        let uid = b.instance_uid(id);
        b.unit_mut(id).hp = b.unit(id).max_hp() / Fp::from(2);
        b.unit_mut(id).sp.max = 5;
        b.unit_mut(id).sp.set(Fp::from_float(2.5));
        s.modifier = Modifier::sp(Fp::from(1), None, ObjectPtr::new(&b, id));
        s.modifier.real_delta = Fp::from(1);
        for (key, event, name) in [
            (
                "wpnsts_log_born",
                BuffEvent::BuffStart,
                format!("DETAILED,{unit},{uid},"),
            ),
            (
                "log_hp_ratio",
                BuffEvent::OwnerFinish,
                format!("ATTRIBUTE,{unit},HP_RATIO,0.5"),
            ),
            (
                "enemy_cansld_log",
                BuffEvent::AppliedModifier,
                format!("ATTRIBUTE,{unit},SP,{uid},2.5"),
            ),
        ] {
            let row = template(key, |_| {}).unwrap();
            assert!(b.run_actions(&row.lists[&event], Some(&h), BUFF, &mut s));
            assert_eq!(b.mode_state.get::<ExtraStats>().0[&name], 1);
        }
    }

    #[test]
    fn attribute_key_uses_boxed_fp_not_four_fixed_places() {
        for (value, want) in [
            (0., "0"),
            (10., "10"),
            (0.50390625, "0.5039063"),
            (0.5, "0.5"),
            (1e7, "1E+07"),
        ] {
            assert_eq!(fp_text(Fp::from_float(value)), want);
        }
        assert_eq!(fp_text(Fp::from_raw(1)), "2.328306E-10");
    }
}
