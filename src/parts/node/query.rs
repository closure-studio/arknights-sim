//! Nodes that query units and buffs, and those that write what they find.
use super::{BUFF_KEY, BuffKey, Site, change::attribute_field, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{
    BattleController, BlackboardValue, BuffId, By, Fp, InstanceId, ability::Channel,
};
use crate::entity::{Attribute, Operation};
use crate::parts::target::Comparison;
use crate::read::Rule::{Data, Projectiles};
use crate::read::{Fields, Object, Result, Unused};
use crate::stage::GridPosition;

#[derive(Debug)]
enum Root {
    Characters {
        keys: Vec<String>,
        all: bool,
    },
    Other {
        enemies: Vec<String>,
        tiles: Vec<String>,
        top: bool,
    },
}

#[derive(Debug)]
struct OnRoot(ActionTargetType, Root);

pub(in crate::parts) fn root(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let who = target(o, "_targetType")?;
    let test = if o.bool("_hasCharacter")? {
        o.ignore(
            Unused::Native,
            &[
                "_hasCertainEnemy",
                "_enemyKeys",
                "_checkTileKey",
                "_tileKeys",
                "_checkTargetTopBuiltInTile",
            ],
        );
        Root::Characters {
            keys: o.words("_characterKeys")?,
            all: o.bool("_checkAllCharactersOnTile")?,
        }
    } else {
        o.ignore(
            Unused::Native,
            &["_characterKeys", "_checkAllCharactersOnTile"],
        );
        let mut keys = |check, name| {
            if o.bool(check)? {
                let list = o.words(name)?;
                if list.is_empty() {
                    return Err(o.reject(name, Data("require keys for the enabled tile check")));
                }
                Ok(list)
            } else {
                o.ignore(Unused::Native, &[name]);
                Ok(Vec::new())
            }
        };
        Root::Other {
            enemies: keys("_hasCertainEnemy", "_enemyKeys")?,
            tiles: keys("_checkTileKey", "_tileKeys")?,
            top: o.bool("_checkTargetTopBuiltInTile")?,
        }
    };
    Ok(Box::new(OnRoot(who, test)))
}

impl ActionNode for OnRoot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32F8B2C / 29897F0: GetCharacter takes the first valid slot. No alive check.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        let Some(at) = b.root_tile(id) else {
            return false;
        };
        match &self.1 {
            Root::Characters { keys, all } => {
                let matches = |c| keys.is_empty() || keys.iter().any(|k| k == b.unit_key(c));
                if *all {
                    b.occupants(at).any(matches)
                } else {
                    b.bottom(at).is_some_and(matches)
                }
            }
            Root::Other {
                enemies,
                tiles,
                top,
            } => {
                !enemies.is_empty()
                    && b.enemies_on(at)
                        .iter()
                        .any(|&e| enemies.iter().any(|k| k == b.unit_key(e)))
                    || tiles.iter().any(|k| k == &*b.tile(at).key)
                    || *top && b.bottom(at) == Some(id)
            }
        }
    }
}

#[derive(Debug)]
enum Area {
    Circle(f32),
    Attack,
    Tiles(String),
    DefaultRange(String),
}

enum Coverage {
    Circle(crate::math::Vec2, Fp),
    Tiles(Vec<GridPosition>),
}

impl Area {
    fn resolve(
        &self,
        b: &BattleController,
        source: InstanceId,
        board: Option<&BoardRef>,
        custom: Option<&(String, i32)>,
    ) -> Option<Coverage> {
        let bb = b.board(board);
        let key = match self {
            Self::Circle(r) => {
                return Some(Coverage::Circle(
                    b.ability_position(source),
                    b.fp(board, "range_radius", *r),
                ));
            }
            Self::Tiles(k) => bb.text("range_id").unwrap_or(k),
            Self::Attack => {
                let a = b.channel(source, Channel::Attack)?;
                b.ability(&a).range.id.as_deref().unwrap_or_default()
            }
            // 32EC4D4: Character.defaultRangeId, not the current attack's range.
            Self::DefaultRange(k) if b.is_character(source) => {
                b.character_data(source).base_range.as_deref().unwrap_or(k)
            }
            Self::DefaultRange(k) => k,
        };
        let direction = match custom {
            Some((name, fallback)) => bb.int(name).unwrap_or(*fallback).rem_euclid(4) as u8,
            None => b.unit(source).direction,
        };
        Some(Coverage::tiles(b, source, key, direction))
    }
}

impl Coverage {
    fn tiles(b: &BattleController, source: InstanceId, key: &str, direction: u8) -> Self {
        Self::Tiles(if b.game().unwrap().run.ranges.contains_key(key) {
            b.footprint(key, b.grid(source), direction)
        } else {
            Vec::new()
        })
    }

    // MathUtil.CheckDistance 99EBEC8 / LitePhysicsUtil.CheckContainsPosition 2AABC50.
    fn contains(&self, b: &BattleController, id: InstanceId) -> bool {
        match self {
            Self::Circle((x, y), r) => {
                let (a, c) = b.ability_position(id);
                Fp::from_float((a - x) * (a - x) + (c - y) * (c - y)) <= *r * *r
            }
            Self::Tiles(tiles) => {
                tiles.contains(&b.grid(id))
                    || b.is_enemy(id)
                        && b.is_giant_boss(id)
                        && b.enemy(id).sub_tiles.iter().any(|t| tiles.contains(t))
            }
        }
    }
}

#[derive(Debug)]
struct TargetInRange {
    target: ActionTargetType,
    source: ActionTargetType,
    area: Area,
    direction: Option<(String, i32)>,
}

pub(in crate::parts) fn target_in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target_type = target(o, "_targetType")?;
    let source = target(o, "_soureceType")?;
    let (area, direction) = if o.bool("_checkRadius")? {
        o.ignore(
            Unused::Native,
            &[
                "_autoRange",
                "_rangeId",
                "_customDirection",
                "_directionKey",
                "_direction",
            ],
        );
        (Area::Circle(o.float("_rangeRadius")?), None)
    } else {
        o.ignore(Unused::Native, &["_rangeRadius"]);
        let id = o.word("_rangeId")?.unwrap_or_default();
        let area = if o.bool("_autoRange")? {
            Area::DefaultRange(id)
        } else {
            Area::Tiles(id)
        };
        let direction = if o.bool("_customDirection")? {
            let d = o.int("_direction")?;
            if !(0..4).contains(&d) {
                return Err(o.reject("_direction", Data("require a direction from 0 to 3")));
            }
            Some((o.string("_directionKey")?.into(), d))
        } else {
            o.ignore(Unused::Native, &["_directionKey", "_direction"]);
            None
        };
        (area, direction)
    };
    Ok(Box::new(TargetInRange {
        target: target_type,
        source,
        area,
        direction,
    }))
}

impl ActionNode for TargetInRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32EC1D4: the named source, regardless of whom the event belongs to.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(target), Some(source)) = (
            b.action_target(s, self.target),
            b.action_target(s, self.source),
        ) else {
            return false;
        };
        self.area
            .resolve(b, source, board, self.direction.as_ref())
            .is_some_and(|area| area.contains(b, target))
    }
}

#[derive(Debug)]
struct Highlands(ActionTargetType, Area, Comparison, i32);

pub(in crate::parts) fn highlands(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(Highlands(
        target(o, "m_sourceType")?,
        Area::Tiles(o.word("_rangeId")?.unwrap_or_default()),
        Comparison::read(o, "_condType")?,
        o.int("_checkCnt")?,
    )))
}
impl ActionNode for Highlands {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32EA414 sets the non-serialized height to HIGHLAND; 2AACC48 skips off-map cells.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(id), Some(_)) = (b.action_target(s, self.0), board) else {
            return false;
        };
        let Some(Coverage::Tiles(tiles)) = self.1.resolve(b, id, board, None) else {
            return false;
        };
        let n = tiles
            .into_iter()
            .filter(|&p| b.on_map(p) && b.tile(p).highland)
            .count();
        self.2.test(
            Fp::from(n as i32),
            Fp::from(b.board(board).int("cnt").unwrap_or(self.3)),
        )
    }
}

/// CheckHasUnitInRange 32E99FC: both geometry tests can be enabled together.
#[derive(Debug)]
struct UnitInRange {
    center: ActionTargetType,
    range: Option<(String, String)>,
    radius: Option<(String, Fp)>,
    sides: u8,
    buff: Option<String>,
    exclude: bool,
}

pub(in crate::parts) fn unit_in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let range = if o.bool("_checkRangeId")? {
        Some((
            o.word("_rangeIdKey")?.unwrap_or_else(|| "range_id".into()),
            o.word("_rangeId")?.unwrap_or_default(),
        ))
    } else {
        o.ignore(Unused::Native, &["_rangeIdKey", "_rangeId"]);
        None
    };
    let radius = if o.bool("_checkRadius")? {
        let mut raw = o.get("_radius")?.object()?;
        let value = Fp::from_raw(raw.get("_serializedValue")?.i64()?);
        raw.close();
        Some((
            o.word("_radiusKey")?
                .unwrap_or_else(|| "range_radius".into()),
            value,
        ))
    } else {
        o.ignore(Unused::Native, &["_radiusKey", "_radius"]);
        None
    };
    let sides = if o.bool("_checkSideType")? {
        o.mask("_targetSide", crate::parts::target::options::SIDES)? as u8
    } else {
        o.ignore(Unused::Native, &["_targetSide"]);
        crate::entity::BattleSide::ALL
    };
    let buff = if o.bool("_checkContainsBuff")? {
        o.word("_buffKey")?
    } else {
        o.ignore(Unused::Native, &["_buffKey"]);
        None
    };
    Ok(Box::new(UnitInRange {
        center: target(o, "_targetType")?,
        range,
        radius,
        sides,
        buff,
        exclude: o.bool("_excludeTarget")?,
    }))
}

impl ActionNode for UnitInRange {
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
        let Some(center) = b.action_target(s, self.center) else {
            return false;
        };
        let tiles = self.range.as_ref().map(|(key, default)| {
            let id = b.board(board).text(key).unwrap_or(default);
            Coverage::tiles(b, center, id, b.unit(center).direction)
        });
        let circle = self.radius.as_ref().map(|(key, default)| {
            let r = b.board(board).number(key).map_or(*default, Fp::from_float);
            Coverage::Circle(b.ability_position(center), r)
        });
        // 32E9D60 checks the raw side, not a mask relative to the center.
        b.tables().all().iter().any(|&id| {
            b.instance_uid(id) != 0
                && b.alive(id)
                && tiles.as_ref().is_none_or(|area| area.contains(b, id))
                && circle.as_ref().is_none_or(|area| area.contains(b, id))
                && self.sides & b.unit(id).side.bit() != 0
                && self
                    .buff
                    .as_ref()
                    .is_none_or(|key| b.enabled_buffs(id, key, By::Anyone).next().is_some())
                && (!self.exclude || b.instance_uid(id) != b.instance_uid(center))
        })
    }
}

#[derive(Debug)]
struct CharacterInRange {
    center: ActionTargetType,
    area: Area,
    global: bool,
    group: Option<String>,
    exclude_target: bool,
    exclude_tokens: bool,
}

pub(in crate::parts) fn character_in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let global = o.bool("_globalRange")?;
    let area = if o.bool("_checkRadius")? || global {
        o.ignore(Unused::Native, &["_rangeId"]);
        Area::Circle(o.float("_rangeRadius")?)
    } else {
        o.ignore(Unused::Native, &["_rangeRadius"]);
        Area::Tiles(o.word("_rangeId")?.unwrap_or_default())
    };
    let group = if o.bool("_filterByGroupId")? {
        Some(o.word("_filterGroupId")?.unwrap_or_default())
    } else {
        o.ignore(Unused::Native, &["_filterGroupId"]);
        None
    };
    Ok(Box::new(CharacterInRange {
        center: target(o, "_targetType")?,
        area,
        global,
        group,
        exclude_target: o.bool("_excludeTarget")?,
        exclude_tokens: o.bool("_excludeTrapAndToken")?,
    }))
}

impl ActionNode for CharacterInRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32E82F0: this scans the character table, not a side or a selector.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(center) = b.action_target(s, self.center) else {
            return false;
        };
        let Some(area) = self.area.resolve(b, center, board, None) else {
            return false;
        };
        b.tables().of_type(false).iter().any(|&id| {
            b.alive(id)
                && (self.global || area.contains(b, id))
                && self
                    .group
                    .as_ref()
                    .is_none_or(|tag| !tag.is_empty() && b.character_data(id).tags.contains(tag))
                && (!self.exclude_target || b.instance_uid(id) != b.instance_uid(center))
                && (!self.exclude_tokens || !b.character_data(id).is_token())
        })
    }
}

/// CheckOtherCharacterInRange 32EAA5C: whoever is of the side of the source, enemies too if it has changed sides.
#[derive(Debug)]
struct OtherInRange(ActionTargetType, String);

pub(in crate::parts) fn other_in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(OtherInRange(
        target(o, "_source")?,
        optional_key(o, "_rangeId")?.unwrap_or_default(),
    )))
}

impl ActionNode for OtherInRange {
    // 32EA9F4.
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(me) = b.action_target(s, self.0).filter(|&id| b.is_character(id)) else {
            return false;
        };
        let unit = b.unit(me);
        let area = Coverage::tiles(b, me, &self.1, unit.direction);
        b.tables()
            .of_side(unit.side)
            .iter()
            .any(|&id| id != me && b.alive(id) && area.contains(b, id))
    }
}

#[derive(Debug)]
struct InRange {
    source: ActionTargetType,
    area: Area,
    exclude_source: bool,
    check_id: bool,
    included: Vec<String>,
    excluded: Vec<String>,
    compare: Option<(Comparison, String)>,
    output: Option<String>,
}

pub(in crate::parts) fn in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let area = if o.bool("_checkRadius")? {
        o.ignore(Unused::Native, &["_useAttackRange", "_rangeId"]);
        Area::Circle(o.float("_rangeRadius")?)
    } else {
        o.ignore(Unused::Native, &["_rangeRadius"]);
        if o.bool("_useAttackRange")? {
            o.ignore(Unused::Native, &["_rangeId"]);
            Area::Attack
        } else {
            Area::Tiles(o.word("_rangeId")?.unwrap_or_default())
        }
    };
    let compare = if o.bool("_needCheckCount")? {
        Some((
            Comparison::read(o, "_condType")?,
            o.word("_countKey")?.unwrap_or_default(),
        ))
    } else {
        o.ignore(Unused::Native, &["_condType", "_countKey"]);
        None
    };
    let output = if o.bool("_assignToBB")? {
        o.word("_assignBBKey")?
    } else {
        o.ignore(Unused::Native, &["_assignBBKey"]);
        None
    };
    Ok(Box::new(InRange {
        source: target(o, "_soureceType")?,
        area,
        compare,
        output,
        exclude_source: o.bool("_excludeSource")?,
        check_id: o.bool("_checkId")?,
        included: o.words("_includedBuffIds")?,
        excluded: o.words("_excludedBuffIds")?,
    }))
}

impl ActionNode for InRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32E8B5C: the enemy table, without selector visibility, side or motion filters.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let bb = b.board(board);
        let threshold = self
            .compare
            .as_ref()
            .map(|(cmp, key)| (cmp, b.fp(board, key, 0.)));
        let enemy = bb.text("enemy_key").unwrap_or_default();
        let Some(area) = self.area.resolve(b, source, board, None) else {
            return false;
        };
        let mut count = 0;
        for &id in b.tables().of_type(true) {
            if self.exclude_source && id == source
                || self.check_id && b.unit_key(id) != enemy
                || !b.alive(id)
            {
                continue;
            }
            let has = |key: &String| b.enabled_buffs(id, key, By::Anyone).next().is_some();
            if !self.included.iter().all(has) || self.excluded.iter().any(has) {
                continue;
            }
            if area.contains(b, id) {
                if threshold.is_none() {
                    return true;
                }
                count += 1;
            }
        }
        if let Some(key) = &self.output {
            b.write(board, key, BlackboardValue::Number(count as f32));
        }
        threshold.is_some_and(|(cmp, n)| cmp.test(Fp::from(count), n))
    }
}

/// The source that the buffs must have with the flag `asks`.
fn source(node: &mut Object<'_>, asks: &str, name: &str) -> Result<Option<ActionTargetType>> {
    if node.bool(asks)? {
        return target(node, name).map(Some);
    }
    node.ignore(Unused::Native, &[name]);
    Ok(None)
}

/// Those of `source`, or of anyone without such a condition. There are none if it is gone.
fn known(
    battle: &BattleController,
    snapshot: &Snapshot,
    source: Option<ActionTargetType>,
) -> Option<By> {
    let Some(source) = source else {
        return Some(By::Anyone);
    };
    let source = battle.action_target(snapshot, source)?;
    Some(By::Only(Some(source)))
}

#[derive(Debug)]
enum BuffHolder {
    Target,
    Host,
    Blocker,
}

/// CheckContainsBuff 32D6680, CheckHostContainsBuff 32D7C44, CheckBlockerContainsBuff 32D5B08.
#[derive(Debug)]
struct CheckContainsBuff {
    host: bool,
    target: ActionTargetType,
    holder: BuffHolder,
    /// None for the one that the board names, which is all that counts then (32D67B4).
    keys: Option<Vec<String>>,
    /// `isAND`: it asks for all of them.
    all: bool,
    source: Option<ActionTargetType>,
}

pub(in crate::parts) fn check_contains(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let aim = target(node, "_targetType");
    let source = source(node, "_checkBuffSource", "_buffSourceType");
    let host = if let Ok(Some(_)) = source {
        node.bool("_checkSourceHost")?
    } else {
        node.ignore(Unused::Native, &["_checkSourceHost"]);
        false
    };
    let (keys, all) = if let Ok(true) = node.bool("_loadFromBlackboard") {
        node.ignore(Unused::Native, &["_buffKeys", "isAND"]);
        (Ok(None), Ok(true))
    } else {
        let keys = node.words("_buffKeys");
        (keys.map(Some), node.bool("isAND"))
    };
    Ok(Box::new(CheckContainsBuff {
        host,
        target: aim?,
        holder: BuffHolder::Target,
        keys: keys?,
        all: all?,
        source: source?,
    }))
}

pub(in crate::parts) fn host_contains(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(CheckContainsBuff {
        host: false,
        target: target(node, "_targetType")?,
        holder: BuffHolder::Host,
        keys: Some(node.words("_buffKeys")?),
        all: node.bool("isAND")?,
        source: None,
    }))
}

pub(in crate::parts) fn blocker_contains(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (keys, all) = if o.bool("_loadFromBlackboard")? {
        o.ignore(Unused::Native, &["_buffKeys", "_isAND"]);
        (None, false)
    } else {
        (Some(o.words("_buffKeys")?), o.bool("_isAND")?)
    };
    Ok(Box::new(CheckContainsBuff {
        host: false,
        target: target(o, "_targetType")?,
        holder: BuffHolder::Blocker,
        keys,
        all,
        source: source(o, "_checkBuffSource", "_buffSourceType")?,
    }))
}

impl ActionNode for CheckContainsBuff {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let holder = |id| match self.holder {
            BuffHolder::Target => Some(id),
            BuffHolder::Host => battle.host_of(id),
            BuffHolder::Blocker if battle.is_enemy(id) => battle.blocker(id),
            BuffHolder::Blocker => None,
        };
        let Some(target) = target.and_then(holder) else {
            return false;
        };
        // A source that is gone finds the buffs without one (2754DDC).
        let source = self.source.map(|own| battle.action_target(snapshot, own));
        let by = if self.host {
            let Some(host) = source.flatten().and_then(|id| battle.host_of(id)) else {
                return false;
            };
            By::Only(Some(host))
        } else {
            source.map_or(By::Anyone, By::Only)
        };
        let has = |key: &str| battle.enabled_buffs(target, key, by).next().is_some();
        match &self.keys {
            None => battle.board(board).text(BUFF_KEY).is_some_and(has),
            // 32D6790.
            Some(keys) if keys.is_empty() => false,
            Some(keys) if self.all => keys.iter().all(|key| has(key)),
            Some(keys) => keys.iter().any(|key| has(key)),
        }
    }
}

/// CompareType (cs 382031), as whether it holds for less, equal and greater (99EA598).
pub(crate) const COMPARE: [(&str, [bool; 3]); 5] = [
    ("LT", [true, false, false]),
    ("LE", [true, true, false]),
    ("GT", [false, false, true]),
    ("GE", [false, true, true]),
    ("EQUALS", [false, true, false]),
];

/// What a FilterByBuffStackCount counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counts {
    /// The stack of the first buff with the key.
    Stack,
    /// `_checkFromUnoverridableBuffCount`: the buffs with the key.
    Buffs,
    /// `_checkSnapshotBuff`: the stack of the buff that runs the node.
    Own,
}

/// FilterByBuffStackCount 32D8668.
#[derive(Debug)]
struct FilterByBuffStackCount {
    host: bool,
    target: ActionTargetType,
    key: Option<String>,
    counts: Counts,
    /// `_checkSnapshotBuff`, with which it needs a buff that runs it instead of a key (32D8888-938).
    within: bool,
    source: Option<ActionTargetType>,
    /// `_condType`.
    holds: [bool; 3],
    count: i32,
    /// `_stackCountKey`: the entry that takes the place of `count`, and is zero if it is not there.
    count_key: Option<String>,
    /// `_stackCountPeeling`.
    offset: i32,
}

pub(in crate::parts) fn filter_by_stack(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let host = node.bool("_checkTargetHost")?;
    let (target, key) = (target(node, "_targetType"), optional_key(node, "_buffKey"));
    let source = source(node, "_checkBuffSource", "_sourceType");
    let (count, count_key) = (
        node.int("_stackCount"),
        optional_key(node, "_stackCountKey"),
    );
    let offset = node.int("_stackCountPeeling");
    let rule = Data("require a member of CompareType");
    let holds = one_of(node, "_condType", &COMPARE, rule);
    let buffs = node.bool("_checkFromUnoverridableBuffCount");
    let within = node.bool("_checkSnapshotBuff")?;
    let counts = match (buffs?, within) {
        (true, _) => Counts::Buffs,
        (false, true) => Counts::Own,
        (false, false) => Counts::Stack,
    };
    Ok(Box::new(FilterByBuffStackCount {
        host,
        target: target?,
        key: key?,
        counts,
        within,
        source: source?,
        holds: holds?,
        count: count?,
        count_key: count_key?,
        offset: offset?,
    }))
}

impl ActionNode for FilterByBuffStackCount {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let target = if self.host {
            target.and_then(|id| battle.host_of(id))
        } else {
            target
        };
        let Some((target, by)) = target.zip(known(battle, snapshot, self.source)) else {
            return false;
        };
        let own = snapshot.buff.filter(|_| self.within);
        if self.within && own.is_none() || !self.within && self.key.is_none() {
            return false;
        }
        let limit = match &self.count_key {
            Some(key) => battle.board(board).int(key).unwrap_or(0),
            None => self.count,
        };
        let key = self.key.as_deref().unwrap_or_default();
        let count = match (self.counts, own) {
            (Counts::Own, Some(own)) => {
                let buffs = &battle.unit(own.target).buffs;
                buffs.stack(own.uid, false).unwrap_or(0)
            }
            (Counts::Buffs, _) => battle.enabled_buffs(target, key, by).count() as i32,
            _ => battle.stack_of(target, key, by, false),
        };
        self.holds[(count.cmp(&limit.wrapping_add(self.offset)) as i8 + 1) as usize]
    }
}

/// AssignBuffCountIntoBlackboard 31985B4.
#[derive(Debug)]
struct AssignBuffCountIntoBlackboard {
    target: ActionTargetType,
    key: Option<String>,
    source: Option<ActionTargetType>,
    /// `_useValidStackCount` of one with `_getStackCountFromFirstBuff`, which takes the stack of the first
    /// buff. Any other counts the buffs.
    stack: Option<bool>,
    /// `_stackCountKey`.
    to: String,
    /// `_stackCountPeeling`.
    offset: i32,
}

pub(in crate::parts) fn assign_count(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, own) = (target(node, "_targetType"), optional_key(node, "_buffKey"));
    let source = source(node, "_checkBuffSource", "_sourceType");
    let to = optional_key(node, "_stackCountKey").and_then(|to| {
        let missing = || node.reject("_stackCountKey", Data("require a key"));
        to.ok_or_else(missing)
    });
    let offset = node.int("_stackCountPeeling");
    // A message (31986F0).
    node.ignore(Unused::Battle, &["_showOverrideWarning"]);
    let valid = "_useValidStackCount";
    let stack = if let Ok(false) = node.bool("_getStackCountFromFirstBuff") {
        node.ignore(Unused::Native, &[valid]);
        Ok(None)
    } else {
        node.bool(valid).map(Some)
    };
    Ok(Box::new(AssignBuffCountIntoBlackboard {
        target: target?,
        key: own?,
        source: source?,
        stack: stack?,
        to: to?,
        offset: offset?,
    }))
}

impl ActionNode for AssignBuffCountIntoBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let (Some(target), Some(key)) = (target, &self.key) else {
            return false;
        };
        let Some(by) = known(battle, snapshot, self.source) else {
            return false;
        };
        let count = match self.stack {
            Some(valid) => battle.stack_of(target, key, by, valid),
            None => battle.enabled_buffs(target, key, by).count() as i32,
        };
        let sum = count.wrapping_add(self.offset) as f32;
        battle.write(board, &self.to, BlackboardValue::Number(sum));
        true
    }
}

/// What an AssignBuffBlackboard writes, and in place of what.
#[derive(Clone, Copy, Debug)]
enum Entry {
    /// `_assignString`.
    Text,
    /// With `_defaultValue`, and what makes one of the new and the old number.
    Number(f32, Mode),
}

/// AssignMode (cs 711961): what it keeps of the number that is there.
type Mode = fn(f32, f32) -> f32;
const MODES: [(&str, Mode); 3] = [
    ("OVERRIDE", |new, _| new),
    ("MIN", f32::min),
    ("MAX", f32::max),
];

/// Whose boards an AssignBuffBlackboard writes to.
#[derive(Clone, Copy, Debug)]
enum Boards {
    /// `_useCurBuffBB`: that of the list.
    List,
    /// `_assignFirstBuff`.
    First,
    All,
    /// `_includeDisableBuffs`: also of those that do not act.
    Unfinished,
}

/// AssignBuffBlackboard 319B154.
#[derive(Debug)]
struct AssignBuffBlackboard {
    target: ActionTargetType,
    /// `_blackboardKey`, without which it fails (319B2A8).
    to: Option<String>,
    /// `_valueKey`.
    value: Option<String>,
    entry: Entry,
    /// `_buffKeyAssignFrom`: the board of the first buff with this key has the value, not that of the list.
    from: Option<String>,
    key: BuffKey,
    /// `_checkAssignToBuffSource`.
    source: Option<ActionTargetType>,
    boards: Boards,
    /// `_assignToMainBuff`: it writes to that of the main buff first.
    main: bool,
}

pub(in crate::parts) fn assign_board(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let source = source(node, "_checkAssignToBuffSource", "_assignToBuffSourceType");
    let (to, value) = (
        optional_key(node, "_blackboardKey"),
        optional_key(node, "_valueKey"),
    );
    let from = optional_key(node, "_buffKeyAssignFrom");
    let key = BuffKey::read(node, "_buffKey", "_useBlackboardBuffKey");
    let main = node.bool("_assignToMainBuff");
    let (first, all) = ("_assignFirstBuff", "_includeDisableBuffs");
    let boards = if let Ok(true) = node.bool("_useCurBuffBB") {
        node.ignore(Unused::Native, &[first, all]);
        Ok(Boards::List)
    } else if let Ok(true) = node.bool(first) {
        node.ignore(Unused::Native, &[all]);
        Ok(Boards::First)
    } else {
        node.bool(all).map(|all| match all {
            true => Boards::Unfinished,
            false => Boards::All,
        })
    };
    let (absent, mode) = ("_defaultValue", "_assignMode");
    let entry = if let Ok(true) = node.bool("_assignString") {
        node.ignore(Unused::Native, &[absent, mode]);
        let rule = Projectiles("require another entry: a projectile is read by its first key");
        match &to {
            Ok(Some(to)) if to == super::projectile::KEY => {
                Err(node.reject("_blackboardKey", rule))
            }
            _ => Ok(Entry::Text),
        }
    } else {
        let rule = Data("require a member of AssignMode");
        let mode = one_of(node, mode, &MODES, rule);
        let absent = node.float(absent);
        absent.and_then(|absent| Ok(Entry::Number(absent, mode?)))
    };
    Ok(Box::new(AssignBuffBlackboard {
        target: target?,
        to: to?,
        value: value?,
        entry: entry?,
        from: from?,
        key: key?,
        source: source?,
        boards: boards?,
        main: main?,
    }))
}

impl AssignBuffBlackboard {
    /// _AssignBlackboard 319B784. A string that is not there is an empty one, and thus the number zero
    /// (4351CA0).
    fn assign(&self, battle: &mut BattleController, from: Option<&BoardRef>, to: &BoardRef) {
        let own = battle.board(from);
        let written = self.value.as_deref();
        let key = self.to.as_deref().expect("it has failed without one");
        let value = match self.entry {
            Entry::Text => {
                let text = written.and_then(|key| own.text(key)).map(str::to_owned);
                text.map_or(BlackboardValue::Number(0.), BlackboardValue::String)
            }
            Entry::Number(absent, mode) => {
                let new = written.and_then(|key| own.number(key)).unwrap_or(absent);
                let old = battle.board(Some(to)).number(key);
                BlackboardValue::Number(old.map_or(new, |old| mode(new, old)))
            }
        };
        battle.write(Some(to), key, value);
    }
}

fn board_of(battle: &BattleController, own: BuffId) -> Option<BoardRef> {
    battle.unit(own.target).buffs.board(own.uid).cloned()
}

#[derive(Debug)]
struct FromOthers {
    target: ActionTargetType,
    source: Option<ActionTargetType>,
    buff: String,
    key: String,
    to: String,
}

pub(in crate::parts) fn from_others(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(FromOthers {
        target: target(o, "_targetType")?,
        source: source(o, "_filterBuffSource", "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default(),
        key: o.word("_valueKey")?.unwrap_or_default(),
        to: o.word("_blackboardKey")?.unwrap_or_default(),
    }))
}

impl ActionNode for FromOthers {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 319BAE0 / 435253C: the first pair of either type, not the first numeric value.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.buff.is_empty() || self.key.is_empty() || self.to.is_empty() {
            return false;
        }
        let Some((id, by)) = b
            .action_target(s, self.target)
            .zip(known(b, s, self.source))
        else {
            return false;
        };
        let Some(from) = b
            .enabled_buffs(id, &self.buff, by)
            .next()
            .and_then(|own| board_of(b, own))
        else {
            return false;
        };
        if let Some(to) = s.buff.and_then(|own| board_of(b, own)) {
            let value = b.board(Some(&from)).get(&self.key).cloned();
            b.write(
                Some(&to),
                &self.to,
                value.unwrap_or(BlackboardValue::Number(0.)),
            );
        }
        true
    }
}

/// AssignBuffBlackboardFromAbility 319C70C.
#[derive(Debug)]
struct FromAbility {
    target: ActionTargetType,
    host: bool,
    /// None for that of the skill.
    ability: Option<String>,
    key: String,
    to: String,
}

pub(in crate::parts) fn from_ability(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let ability = if o.bool("_useSkillAbility")? {
        o.ignore(Unused::Native, &["_abilityName"]);
        None
    } else {
        Some(o.word("_abilityName")?.unwrap_or_default())
    };
    Ok(Box::new(FromAbility {
        target: target(o, "_targetType")?,
        host: o.bool("_useTargetHost")?,
        ability,
        key: o.string("_blackboardKeyInAbility")?.into(),
        to: o.string("_assignedBlackboardKey")?.into(),
    }))
}

impl ActionNode for FromAbility {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let mut target = b.action_target(s, self.target);
        if self.host {
            target = target.and_then(|id| b.fetch_host(id));
        }
        let ability = target.and_then(|id| match &self.ability {
            Some(name) => b.named_ability(id, name),
            None => b.has_skill(id).then(|| b.main_skill(id)),
        });
        let Some(from) = ability.map(|a| b.ability(&a).board.clone()) else {
            return false;
        };
        let Some(to) = s.buff.and_then(|own| board_of(b, own)) else {
            return false;
        };
        let value = b.board(Some(&from)).get(&self.key).cloned();
        b.write(
            Some(&to),
            &self.to,
            value.unwrap_or(BlackboardValue::Number(0.)),
        );
        true
    }
}

/// CheckBuffAttributeModifierChanged 3219C8C: whether the terms of a buff are no longer what its source would
/// give it now.
#[derive(Debug)]
struct TermsChanged {
    source: ActionTargetType,
    from: Attribute,
    of: Attribute,
    kind: Operation,
    derived: bool,
}

pub(in crate::parts) fn terms_changed(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let kinds = [
        ("ADDITION", Operation::Addition),
        ("MULTIPLIER", Operation::Multiplier),
        ("FINAL_ADDITION", Operation::FinalAddition),
        ("FINAL_SCALER", Operation::FinalScaler),
    ];
    Ok(Box::new(TermsChanged {
        source: target(o, "_sourceType")?,
        from: attribute_field(o.get("_sourceAttributeType")?)?,
        of: attribute_field(o.get("_buffAttributeType")?)?,
        kind: one_of(o, "_formulaType", &kinds, Data("require a FormulaItemType"))?,
        derived: o.bool("_useFirstDerivedBuff")?,
    }))
}

impl ActionNode for TermsChanged {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some((own, source)) = s.buff.zip(b.action_target(s, self.source)) else {
            return false;
        };
        let terms = |buff: BuffId| b.any_unit(buff.target)?.buffs.raw_terms(buff.uid, self.of);
        let terms = if self.derived {
            // 3219E48: the first that is still there; without one there is something to do.
            let buffs = &b.unit(own.target).buffs;
            let mut derived = (0..).map_while(|i| buffs.derived(own.uid, i));
            derived.find_map(terms)
        } else {
            terms(own)
        };
        let Some(mut terms) = terms else {
            return true;
        };
        let scale = b.fp(board, self.from.row().name, 0.);
        !terms
            .of(self.kind)
            .near(b.unit(source).get(self.from) * scale)
    }
}

#[derive(Debug)]
struct AddBoard {
    target: ActionTargetType,
    buff: String,
    key: String,
    addition: f32,
    delta: Option<String>,
    max: Option<String>,
    current_delta: bool,
    current_max: bool,
    minus: bool,
    same_source: bool,
}

pub(in crate::parts) fn add_board(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AddBoard {
        target: target(o, "_targetType")?,
        buff: o.word("_buffKey")?.unwrap_or_default(),
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        addition: o.float("_addition")?,
        delta: o.word("_additionKey")?,
        max: o.word("_maxValueKey")?,
        current_delta: o.bool("_useCurBuffBBWhenDoAddition")?,
        current_max: o.bool("_useCurBuffBBWhenCheckMaxValue")?,
        minus: o.bool("_isMinus")?,
        same_source: o.bool("_checkBuffSource")?,
    }))
}

impl ActionNode for AddBoard {
    fn allowed_source(&self) -> SourceType {
        if self.same_source { BUFF } else { ALL }
    }
    // 3199ED0: unlike FromOthers a missing giver falls back to the unfiltered first buff.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.buff.is_empty() || self.key.is_empty() {
            return false;
        }
        let by = if self.same_source {
            b.action_target(s, ActionTargetType::BuffSource)
                .map_or(By::Anyone, |id| By::Only(Some(id)))
        } else {
            By::Anyone
        };
        let Some(to) = b
            .enabled_buffs(id, &self.buff, by)
            .next()
            .and_then(|own| board_of(b, own))
        else {
            return false;
        };
        let read =
            |current: bool, key: &str| b.board(if current { board } else { Some(&to) }).number(key);
        let old = read(false, &self.key).unwrap_or(0.);
        let delta = self
            .delta
            .as_ref()
            .and_then(|k| read(self.current_delta, k))
            .unwrap_or(self.addition);
        let mut sum = old + if self.minus { -delta } else { delta };
        if let Some(k) = &self.max {
            sum = sum.min(read(self.current_max, k).unwrap_or(0.));
        }
        b.write(Some(&to), &self.key, BlackboardValue::Number(sum));
        true
    }
}

impl ActionNode for AssignBuffBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let target = target.filter(|_| self.to.is_some());
        let Some((target, by)) = target.zip(known(battle, snapshot, self.source)) else {
            return false;
        };
        let key = self.key.get(battle, board);
        let lists = matches!(self.boards, Boards::List);
        if key.is_none() && !lists && !self.main {
            return false;
        }
        let mut from = board.cloned();
        if let Some(own) = &self.from {
            let first = battle.enabled_buffs(target, own, By::Anyone).next();
            from = first.and_then(|first| board_of(battle, first));
            if from.is_none() {
                return false;
            }
        }
        let from = from.as_ref();
        if self.main {
            let Some(main) = snapshot.main_buff.and_then(|main| board_of(battle, main)) else {
                return false;
            };
            self.assign(battle, from, &main);
        }
        if lists {
            self.assign(battle, from, board.expect("a node that writes has a board"));
            return true;
        }
        let key = key.unwrap_or_default();
        let buffs: Vec<_> = match self.boards {
            Boards::First => battle.enabled_buffs(target, &key, by).take(1).collect(),
            Boards::Unfinished => battle.unfinished_buffs(target, &key, by).collect(),
            Boards::All | Boards::List => battle.enabled_buffs(target, &key, by).collect(),
        };
        let boards = buffs.iter().filter_map(|&own| board_of(battle, own));
        for to in boards.collect::<Vec<_>>() {
            self.assign(battle, from, &to);
        }
        !buffs.is_empty()
    }
}
