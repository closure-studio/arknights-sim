//! What asks or tells the manager of an environment. Without its environment each of these fails.
use super::{Site, one_of, target};
use crate::engine::{
    BattleController as B,
    BlackboardValue::Number,
    Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::{BattleSide, BuffData};
use crate::math::round_int;
use crate::parts::env::gems::{GEMS, Kind};
use crate::parts::env::lrdead;
use crate::parts::env::music::{Mood, Switch};
use crate::parts::env::paint::{Color, PAINT};
use crate::parts::env::pollute::POLLUTED;
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

pub(in crate::parts) mod avalanche;
pub(in crate::parts) mod carnival;
pub(in crate::parts) mod kingdom;
pub(in crate::parts) mod rush;
pub(in crate::parts) mod shadow;
pub(in crate::parts) mod shooting;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Rope {
    Count(Target, Comparison, i32),
    Collect(Target),
    Cut(Target),
    Finish(Target, Option<String>),
    Burn(Target, String, Burn),
}
#[derive(Debug)]
enum Burn {
    Damage(crate::entity::DamageType),
    Element(crate::entity::Element),
}
pub(in crate::parts) fn rope_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Rope::Count(
        target(o, "_targetType")?,
        Comparison::read(o, "_condType")?,
        o.int("_valueToCompare")?,
    )))
}
pub(in crate::parts) fn collect_rope(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Rope::Collect(target(o, "_targetType")?)))
}
pub(in crate::parts) fn cut_rope(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Rope::Cut(target(o, "_sourceType")?)))
}
pub(in crate::parts) fn finish_rope_shots(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Rope::Finish(
        target(o, "_targetType")?,
        super::optional_key(o, "_projectileKey")?,
    )))
}
pub(in crate::parts) fn burn_rope(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let source = target(o, "_sourceType")?;
    if o.bool("_isFixedEpDamage")? {
        o.ignore(Unused::Native, &["_damageType", "_damageKey"]);
        let element = one_of(
            o,
            "_elementDamageType",
            &crate::entity::ELEMENT_NAMES,
            Data("require an element"),
        )?;
        site.t.read_break(element, site.user)?;
        Ok(Box::new(Rope::Burn(
            source,
            o.string("_fixedEpDamageKey")?.into(),
            Burn::Element(element),
        )))
    } else {
        o.ignore(Unused::Native, &["_elementDamageType", "_fixedEpDamageKey"]);
        Ok(Box::new(Rope::Burn(
            source,
            o.string("_damageKey")?.into(),
            Burn::Damage(super::impact::damage_type(o)?),
        )))
    }
}
impl ActionNode for Rope {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let who = match self {
            Self::Count(who, ..)
            | Self::Collect(who)
            | Self::Cut(who)
            | Self::Finish(who, _)
            | Self::Burn(who, ..) => *who,
        };
        let Some(id) = b.action_target(s, who) else {
            return false;
        };
        let (key, damage) = match self {
            // 3165174, 31649D0
            Self::Count(_, op, value) => {
                return b.is_character(id)
                    && b.rope_count(id)
                        .is_some_and(|n| op.test(Fp::from(n), Fp::from(*value)));
            }
            Self::Collect(_) => return b.is_character(id) && b.collect_rope(id),
            // 3164698 / 31642F4
            Self::Cut(_) => return b.is_character(id) && b.cut_rope(id),
            Self::Finish(_, key) => {
                let key = b
                    .board(board)
                    .text(super::projectile::KEY)
                    .or(key.as_deref())
                    .unwrap_or_default()
                    .to_owned();
                return b.is_character(id) && b.finish_rope_shots(id, &key);
            }
            Self::Burn(_, key, kind) => (key, kind),
        };
        // 3164D70, 282FEA0, 2830260: both burns reuse the last collection.
        let Some(targets) = b.rope_targets() else {
            return false;
        };
        let value = b.fp(board, key, 0.);
        let scale = match damage {
            Burn::Damage(_) => b.fp(board, "atk_scale", 1.),
            Burn::Element(_) => Fp::from(1),
        };
        // Applying a modifier can finish a unit and mutate the manager.
        let targets = targets.to_vec();
        for to in targets {
            if !b.alive(to) {
                continue;
            }
            let mut hit = match *damage {
                Burn::Damage(kind) => {
                    let info = crate::engine::context::AttackInfo::new(value, kind, scale);
                    let mut hit = b.damage_by_atk(Some(id), to, info, false);
                    hit.attack_type = crate::entity::BUFF_ATTACK;
                    hit
                }
                Burn::Element(element) => {
                    let ep = b.unit(to).resisted_element(value.max(Fp::from(0)));
                    b.element_damage(ep, element, Some(id), to)
                }
            };
            b.apply_modifier(to, &mut hit, false);
        }
        true
    }
}

/// CreateNoSourceBuff 31C4F40, with which the scripts of environments add theirs.
#[derive(Debug)]
struct NoSource {
    owner: Target,
    derived: bool,
    data: Arc<BuffData>,
}
pub(in crate::parts) fn no_source(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let owner = target(o, "_buffOwner")?;
    let new = o.get("_buff")?.object()?;
    Ok(Box::new(NoSource {
        owner,
        derived: o.bool("_isDerivedBuff")?,
        data: super::buff::new_buff(o, new, owner, site)?,
    }))
}
impl ActionNode for NoSource {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(owner) = b.action_target(s, self.owner) else {
            return false;
        };
        let given = self.data.join(b.board(board));
        let new = b.create_buff((owner, None), &self.data, given, None, None);
        if let (true, Some(new), Some(parent)) = (self.derived, new, s.buff) {
            b.derive(new, parent, true);
        }
        true
    }
}

/// 3375C40–3375CB0 / 294103C. Env::read rejects the boss manager itself before play.
#[derive(Debug)]
struct Firewall;
pub(in crate::parts) fn firewall(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(
        Unused::Native,
        &["_radiationSourceType", "_createForAllWalls"],
    );
    Ok(Box::new(Firewall))
}
impl ActionNode for Firewall {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        assert!(
            b.env("env_v073_mainline17_boss_ctrl").is_none(),
            "Mainline17BossManager is not registered"
        );
        false
    }
}

/// 32F6578
#[derive(Debug)]
struct RallyPoint(Target, bool);
pub(in crate::parts) fn rally_point(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mode = o.bool("_checkIsInRallyPointMode")?;
    Ok(Box::new(RallyPoint(target(o, "_targetType")?, mode)))
}
impl ActionNode for RallyPoint {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        // get_inRallyPointMode 2BB8D60: the category of a deployed rally point is not the default.
        b.action_target(s, self.0)
            .is_some_and(|id| b.is_rally(id) && (!self.1 || b.character(id).category == 2))
    }
}

/// What tells the manager of an environment something, and fails only without that environment.
#[derive(Debug)]
enum Lrdead {
    /// Mainline14TriggerSkill 33673E8, whether by the boss.
    Skill(bool),
    /// Mainline14InformLrdeadDeath 3358D9C
    Died,
}
#[derive(Debug)]
struct TellLrdead(String, Lrdead);
pub(in crate::parts) fn lrdead_skill(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let what = Lrdead::Skill(o.bool("_isTriggeredByBoss")?);
    Ok(Box::new(TellLrdead(o.string("_evnSysKey")?.into(), what)))
}
pub(in crate::parts) fn lrdead_died(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = o.string("_evnSysKey")?.into();
    Ok(Box::new(TellLrdead(key, Lrdead::Died)))
}
impl ActionNode for TellLrdead {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        if b.env(&self.0).is_none() {
            return false;
        }
        match self.1 {
            Lrdead::Skill(by_boss) => lrdead::trigger(b, &self.0, by_boss),
            Lrdead::Died => lrdead::boss_died(b, &self.0),
        }
        true
    }
}

/// Act42SideShownMapHiddenArea 335A450
#[derive(Debug)]
struct ShowArea {
    system: String,
    prefix: String,
    index: String,
}
pub(in crate::parts) fn show_area(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(ShowArea {
        system: o.string("_envSysKey")?.into(),
        prefix: o.string("_areaPreStrKey")?.into(),
        index: o.string("_areaIndexKey")?.into(),
    }))
}
impl ActionNode for ShowArea {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        if self.prefix.is_empty() {
            return false;
        }
        let Some(index) = b.board(board).int(&self.index) else {
            return false;
        };
        let area = format!("{}{index}", self.prefix);
        crate::parts::env::show_area(b, &self.system, &area)
    }
}

/// Act29SideCheckCurrentAudioType 3332A74
#[derive(Debug)]
struct MusicIs(String, Mood);
pub(in crate::parts) fn music_is(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = o.string("_evnSysKey")?.into();
    let moods = [
        ("None", Mood::None),
        ("Enthusiastic", Mood::Enthusiastic),
        ("Depressed", Mood::Depressed),
    ];
    let mood = super::one_of(o, "_audioType", &moods, Data("require an AudioType"))?;
    Ok(Box::new(MusicIs(key, mood)))
}
impl ActionNode for MusicIs {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        b.mood(&self.0) == Some(self.1)
    }
}

/// Act29SideSwitchCurretnAudioType 3332D1C
#[derive(Debug)]
struct SwitchMusic {
    key: String,
    /// The entry of the board that names the mood.
    from: String,
    mutes: bool,
    opposite: bool,
    by_boss: bool,
    first: bool,
}
pub(in crate::parts) fn switch_music(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(SwitchMusic {
        key: o.string("_evnSysKey")?.into(),
        from: o.string("_typeKey")?.into(),
        mutes: o.bool("_muteAudio")?,
        opposite: o.bool("_switchToOposite")?,
        by_boss: o.bool("_isTriggeredByBoss")?,
        first: o.bool("_isFirstTime")?,
    }))
}
impl ActionNode for SwitchMusic {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let board = b.board(board);
        let time = Fp::from_float(board.number("duration").unwrap_or(0.));
        let named = match board.text(&self.from) {
            Some("enthusiastic") => Mood::Enthusiastic,
            Some("depressed") => Mood::Depressed,
            _ => Mood::None,
        };
        let change = match (self.mutes, self.opposite, self.by_boss) {
            (true, ..) => Switch::Mute,
            (_, true, false) => Switch::Turn,
            (_, opposite, _) => Switch::Boss {
                mood: (!opposite).then_some(named),
                first: self.first && !opposite,
                time,
            },
        };
        b.change_mood(&self.key, change)
    }
}

/// The Act27side nodes.
#[derive(Debug)]
enum Paint {
    Snapshot(Color),
    Root(Target, Color),
    /// Around the target, on the tiles of the board's `range_id`.
    Range(Target, Color),
    /// Nothing changes the color of these tiles any more.
    Bar(Target),
    /// Every ally tile becomes one of the enemy.
    Turn,
}
pub(in crate::parts) fn paint(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let rule = Data("require ALLY, ENEMY or NONE");
    let colors = [
        ("ALLY", Some(BattleSide::Ally)),
        ("ENEMY", Some(BattleSide::Enemy)),
        ("NONE", None),
    ];
    let color = one_of(o, "_sideType", &colors, rule)?;
    let of = target(o, "_sourceType")?;
    let range = o.bool("_useRangeId")?;
    Ok(Box::new(match (o.bool("_useTileInSnapShot")?, range) {
        (true, _) => Paint::Snapshot(color),
        (_, true) => Paint::Range(of, color),
        _ => Paint::Root(of, color),
    }))
}
pub(in crate::parts) fn bar_paint(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Paint::Bar(target(o, "_sourceType")?)))
}
pub(in crate::parts) fn turn_paint(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(Unused::Battle, &["_effectKey"]);
    Ok(Box::new(Paint::Turn))
}
#[derive(Debug)]
struct SummonToTiles {
    source: Target,
    range: String,
    count: i32,
    count_key: Option<String>,
}

pub(in crate::parts) fn mainline17(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let load = o.bool("_loadTileCntFromBlackboard")?;
    Ok(Box::new(SummonToTiles {
        source: target(o, "_sourceType")?,
        range: super::optional_key(o, "_rangeId")?.unwrap_or_default(),
        count: o.int("_tileCnt")?,
        count_key: super::optional_key(o, "_tileCntKey")?.filter(|_| load),
    }))
}

impl ActionNode for SummonToTiles {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 336B090
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some((me, manager)) = crate::parts::env::mainline17::manager(b) else {
            return false;
        };
        let Some(id) = b.action_target(s, self.source) else {
            return false;
        };
        let bb = board.map(|h| b.board(Some(h)));
        let range = bb.and_then(|bb| bb.text("range_id")).unwrap_or(&self.range);
        if range.is_empty() {
            return false;
        }
        let tiles = box_of(b, (b.grid(id), b.unit(id).direction), range);
        if tiles.is_empty() {
            return false;
        }
        let count = self
            .count_key
            .as_deref()
            .and_then(|k| bb?.int(k))
            .unwrap_or(self.count);
        count > 0 && manager.spawn_tiles(b, me, id, board, tiles, count as usize)
    }
}

/// FindTilesInBox 2AACC48
pub(in crate::parts) fn box_of(b: &B, (at, direction): (Grid, u8), range: &str) -> Vec<Grid> {
    if !b.game().unwrap().run.ranges.contains_key(range) {
        return Vec::new();
    }
    let mut tiles = b.footprint(range, at, direction);
    tiles.retain(|&at| b.on_map(at));
    tiles
}
impl ActionNode for Paint {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if b.env(PAINT).is_none() {
            return false;
        }
        let of = match *self {
            Self::Snapshot(color) => {
                let Some(at) = s.tile else { return false };
                b.paint_tile(at, color);
                return true;
            }
            Self::Root(of, _) | Self::Range(of, _) | Self::Bar(of) => of,
            Self::Turn => Target::BuffOwner,
        };
        let Some(id) = b.action_target(s, of) else {
            return false;
        };
        let range = b.board(board).text("range_id").map(str::to_owned);
        let from = (b.grid(id), b.unit(id).direction);
        match *self {
            Self::Snapshot(_) => unreachable!("it has no target"),
            Self::Root(_, color) => {
                if let Some(at) = b.root_tile(id) {
                    b.paint_tile(at, color);
                }
            }
            Self::Range(_, color) => {
                for at in range.map_or(Vec::new(), |range| box_of(b, from, &range)) {
                    b.paint_tile(at, color);
                }
            }
            Self::Bar(_) => {
                let Some(range) = range else { return false };
                for at in box_of(b, from, &range) {
                    b.bar_paint(at);
                }
            }
            Self::Turn => {
                for at in b.all_tiles() {
                    if b.tile_color(at) == Some(Some(BattleSide::Ally)) {
                        b.paint_tile(at, Some(BattleSide::Enemy));
                    }
                }
            }
        }
        true
    }
}

/// The Act31Side nodes, about the root tile of a unit.
#[derive(Debug)]
struct Water {
    of: Target,
    act: Act,
}
#[derive(Debug)]
enum Act {
    Holds(bool),
    Pump(String),
    Polluted,
    Compare {
        behind: bool,
        area: bool,
        op: Comparison,
        key: String,
        value: i32,
    },
    Assign {
        area: bool,
        ratio: bool,
        key: String,
    },
    Rebuild,
    Area(i32),
    Slowly {
        snapshot: bool,
        value: i32,
        /// How far it looks for water if there is none under the unit.
        radius: Option<f32>,
    },
}
fn water(o: &mut Object<'_>, act: Act) -> Node {
    let of = target(o, "_sourceType")?;
    Ok(Box::new(Water { of, act }))
}
/// Map.TryGetTargetBehindTile 29711A4 uses mapPosition, not the last registered tile.
fn behind(b: &B, id: crate::engine::InstanceId) -> Option<Grid> {
    if b.instance_uid(id) == 0 {
        return None;
    }
    let &(dy, dx) = crate::stage::map::FOUR.get(b.unit(id).direction as usize)?;
    let [x, y, _] = b.root_position(id);
    let tile = Grid::from_vector_position(x - dx as f32, y - dy as f32);
    b.on_map(tile).then_some(tile)
}
pub(in crate::parts) fn pump(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let range = o.string("_rangeId")?.to_owned();
    water(o, Act::Pump(range))
}
pub(in crate::parts) fn in_water(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let behind = o.bool("_checkSourceBehindTile")?;
    water(o, Act::Holds(behind))
}
pub(in crate::parts) fn in_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    water(o, Act::Polluted)
}
pub(in crate::parts) fn compare_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Compare {
        behind: o.bool("_checkSourceBehindTile")?,
        area: o.bool("_needAreaPV")?,
        op: Comparison::read(o, "_condType")?,
        key: o.string("_checkValueKey")?.into(),
        value: o.int("_checkValue")?,
    };
    water(o, act)
}
pub(in crate::parts) fn assign_pollution(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = Act::Assign {
        area: !o.bool("_assignTilePV")?,
        ratio: o.bool("_assignPVRatio")?,
        key: o.string("_polluteVKey")?.into(),
    };
    water(o, act)
}
pub(in crate::parts) fn rebuild_areas(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    water(o, Act::Rebuild)
}
pub(in crate::parts) fn pollute_area(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let value = o.int("_addPolluteV")?;
    water(o, Act::Area(value))
}
pub(in crate::parts) fn pollute(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let radius = o.float("_rangeRadius")?;
    let act = Act::Slowly {
        snapshot: o.bool("_useSnapshotTile")?,
        value: o.int("_addPolluteV")?,
        radius: o.bool("_needCheckTile")?.then_some(radius),
    };
    water(o, act)
}
impl ActionNode for Water {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.of) else {
            return false;
        };
        // 3161098: the manager already exists before 2944304 initializes its tiles.
        if b.env(POLLUTED).is_none() {
            return false;
        }
        let at = match self.act {
            // 3162054 / 31623A0: unlike a dry tile, a missing neighbour fails before comparing.
            Act::Holds(true) | Act::Compare { behind: true, .. } => {
                let Some(at) = behind(b, id) else {
                    return false;
                };
                Some(at)
            }
            // 3162EEC/2F94: a projectile's tile is mandatory even with a valid source.
            Act::Slowly { snapshot: true, .. } => {
                let Some(at) = s.tile else { return false };
                Some(at)
            }
            _ => b.root_tile(id),
        };
        let value = |area| at.and_then(|at| b.water_value(at, area));
        match &self.act {
            Act::Holds(_) => return value(false).is_some(),
            // 31614FC: water in the facing box, target pollution from behind.
            Act::Pump(default) => {
                let range = board
                    .and_then(|bb| b.board(Some(bb)).text("range_id"))
                    .unwrap_or(default);
                let mut tiles = box_of(b, (b.grid(id), b.unit(id).direction), range);
                tiles.retain(|&g| b.is_water(g));
                if tiles.is_empty() {
                    return false;
                }
                let Some(source) = behind(b, id) else {
                    return false;
                };
                b.flush_water(&tiles, b.water_value(source, true).unwrap_or(-1));
            }
            // 2946C04
            Act::Polluted => return value(true).is_some_and(|value| value > 0),
            Act::Compare {
                area,
                op,
                key,
                value: least,
                ..
            } => {
                let least = b.board(board).int(key).unwrap_or(*least);
                let value = value(*area).unwrap_or(-1);
                return op.test(Fp::from(value), Fp::from(least));
            }
            Act::Assign { area, ratio, key } => {
                let value =
                    value(*area).map_or(-1., |value| value as f32 / if *ratio { 100. } else { 1. });
                b.write(board, key, Number(value));
            }
            Act::Rebuild => match at {
                Some(at) => b.rebuild_pollution(at),
                None => return false,
            },
            Act::Area(value) => {
                let value = b.board(board).int("value").unwrap_or(*value);
                if let Some(at) = at {
                    b.pollute_area(at, value);
                }
            }
            Act::Slowly { value, radius, .. } => {
                let by = b.board(board).int("value").unwrap_or(*value);
                let radius = radius.map(|own| b.board(board).number("range_radius").unwrap_or(own));
                match (at.filter(|&at| b.is_water(at)), radius) {
                    (Some(at), _) => b.pollute_slowly(at, by),
                    (None, Some(radius)) => b.pollute_around(id, radius, by),
                    (None, None) => {}
                }
            }
        }
        true
    }
}

/// The Act35Side nodes, about the tile of a unit.
#[derive(Debug)]
struct Gems {
    of: Target,
    act: GemAct,
}
#[derive(Debug)]
enum GemAct {
    Raze,
    Count {
        links: bool,
        key: String,
        most: (String, i32),
    },
    On {
        links: bool,
    },
    /// Neither on a gem nor where enemies come from or go to.
    Off,
    /// Where a gem can be, as far as the kind of the tile goes.
    Fits,
    Plant(Kind),
    Cross(Kind),
    Link,
}
fn gem_target(o: &mut Object<'_>) -> Result<Target> {
    let key = o.get("_envSystemKey")?;
    key.require(key.string()? == GEMS, Data("require env_017_act35side"))?;
    target(o, "_targetType")
}
fn gem_kind(o: &mut Object<'_>) -> Result<Kind> {
    let kinds = [("Clear", Kind::Clear), ("Polluted", Kind::Polluted)];
    one_of(o, "_gemsType", &kinds, Data("require Clear or Polluted"))
}
fn gems(o: &mut Object<'_>, act: GemAct) -> Node {
    let of = gem_target(o)?;
    Ok(Box::new(Gems { of, act }))
}
pub(in crate::parts) fn raze_gems(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    gems(o, GemAct::Raze)
}
pub(in crate::parts) fn count_gems(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = GemAct::Count {
        links: !o.bool("_excludeLinkGems")?,
        key: o.string("_blackboardKey")?.into(),
        most: (o.string("_maxCountKey")?.into(), o.int("_maxCount")?),
    };
    gems(o, act)
}
pub(in crate::parts) fn on_gem(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = if o.bool("_checkNotOn")? {
        // 316608C counts every gem.
        o.ignore(Unused::Native, &["_excludeLinkGems"]);
        GemAct::Off
    } else {
        let links = !o.bool("_excludeLinkGems")?;
        GemAct::On { links }
    };
    gems(o, act)
}
pub(in crate::parts) fn off_barred_tiles(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    gems(o, GemAct::Fits)
}
pub(in crate::parts) fn plant_gem(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = GemAct::Plant(gem_kind(o)?);
    gems(o, act)
}
pub(in crate::parts) fn plant_cross(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let act = GemAct::Cross(gem_kind(o)?);
    gems(o, act)
}
pub(in crate::parts) fn plant_link(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    gems(o, GemAct::Link)
}
impl ActionNode for Gems {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.of) else {
            return false;
        };
        if b.env(GEMS).is_none() {
            return false;
        }
        let at = b.grid(id);
        match &self.act {
            GemAct::Raze => b.raze_gems(at, b.unit(id).direction),
            GemAct::Count { links, key, most } => {
                let count = b.gem_count(*links).unwrap_or(0) as i32;
                let most = b.board(board).int(&most.0).unwrap_or(most.1);
                let count = if most < 1 { count } else { count.min(most) };
                b.write(board, key, Number(count as f32));
            }
            GemAct::On { links } => return b.has_gem(at, *links) == Some(true),
            GemAct::Off => {
                let root = b.root_tile(id);
                return root.is_some_and(|root| !b.is_end_tile(root))
                    && b.has_gem(at, true) == Some(false);
            }
            GemAct::Fits => return !b.bars_gems(at),
            GemAct::Plant(kind) => {
                let done = b.plant_gem(at, *kind);
                if done {
                    b.settle_gem(at);
                }
                return done;
            }
            GemAct::Cross(kind) => {
                for way in [0, 3] {
                    b.plant_line(at, *kind, way);
                }
            }
            GemAct::Link => {
                b.plant_gem(at, Kind::Clear);
                b.settle_gem(at);
            }
        }
        true
    }
}

/// Act35SideSummonGemsInRange 31667B0
#[derive(Debug)]
struct PlantRange {
    /// Without one it is around the projectile.
    of: Option<Target>,
    kind: Kind,
    range: Around,
}
#[derive(Debug)]
enum Around {
    Square(f32),
    Box(String, u8),
}
pub(in crate::parts) fn plant_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let of = gem_target(o)?;
    let shot = o.bool("_useInProjectile")?;
    let kind = gem_kind(o)?;
    let range = if o.bool("_isCircleRange")? {
        o.ignore(Unused::Native, &["_rangeId", "direction"]);
        Around::Square(o.float("_rangeRadius")?)
    } else {
        o.ignore(Unused::Native, &["_rangeRadius"]);
        let ways = [("UP", 0), ("RIGHT", 1), ("DOWN", 2), ("LEFT", 3)];
        let rule = Data("require a cardinal direction");
        let way = one_of(o, "direction", &ways, rule)?;
        Around::Box(o.string("_rangeId")?.into(), way)
    };
    let of = (!shot).then_some(of);
    Ok(Box::new(PlantRange { of, kind, range }))
}
/// FindTilesInCircle 2AACF58 around a tile. Unlike the one around a position it takes the whole square.
fn square_of(b: &B, at: Grid, radius: f32) -> Vec<Grid> {
    let radius = radius.max(0.);
    let ends = |own: i32| round_int(own as f32 - radius)..=round_int(own as f32 + radius);
    let (rows, cols) = (ends(at.row), ends(at.col));
    let holds = |at: &Grid| rows.contains(&at.row) && cols.contains(&at.col);
    b.all_tiles().filter(holds).collect()
}
impl ActionNode for PlantRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let at = match self.of {
            Some(of) => b.action_target(s, of).map(|id| b.grid(id)),
            None => s.projectile.map(|shot| {
                let [x, y, _] = b.shot(shot).position;
                Grid::from_vector_position(x, y)
            }),
        };
        let Some(at) = at.filter(|_| b.env(GEMS).is_some()) else {
            return false;
        };
        let own = b.board(board);
        let tiles = match &self.range {
            Around::Square(radius) => {
                square_of(b, at, own.number("range_radius").unwrap_or(*radius))
            }
            Around::Box(range, way) => box_of(b, (at, *way), own.text("range_id").unwrap_or(range)),
        };
        if tiles.is_empty() {
            return false;
        }
        for at in tiles {
            b.plant_gem(at, self.kind);
        }
        b.settle_gems();
        true
    }
}
