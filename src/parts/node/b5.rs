//! Package b5 action nodes.
use super::{Site, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, Fp, InstanceId, Modifier, ObjectPtr,
    OptionsData, TargetOptions,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::math::DIRECTIONS;
use crate::parts::COMPARE;
use crate::parts::node::live::compare;
use crate::parts::target::options::{BUILDABLE, PROFESSIONS, target_options};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};
use crate::stage::{GridPosition as Grid, map::FOUR};
use std::sync::Arc;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Read {
    Text(String),
    Float,
    Integer,
}

/// AssignAbilityBlackboard (Execute 31A7768).
#[derive(Debug)]
struct AssignAbilityBlackboard {
    target: Target,
    /// None for that of the skill.
    ability: Option<String>,
    key: String,
    read: Read,
    to: String,
}

pub(in crate::parts) fn assign_ability_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let ability = if node.bool("_useSkillAbility")? {
        node.ignore(Unused::Native, &["_abilityName"]);
        None
    } else {
        Some(optional_key(node, "_abilityName")?.unwrap_or_default())
    };
    let read = if node.bool("stringValue")? {
        node.ignore(Unused::Native, &["_floatValue"]);
        Read::Text(node.word("_defaultValue")?.unwrap_or_default())
    } else {
        node.ignore(Unused::Native, &["_defaultValue"]);
        if node.bool("_floatValue")? {
            Read::Float
        } else {
            Read::Integer
        }
    };
    Ok(Box::new(AssignAbilityBlackboard {
        target: target(node, "_targetType")?,
        ability,
        key: optional_key(node, "_blackboardKey")?.unwrap_or_default(),
        read,
        to: optional_key(node, "_targetBlackboardKey")?.unwrap_or_default(),
    }))
}

impl ActionNode for AssignAbilityBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let ability = target.and_then(|id| match &self.ability {
            None => battle.has_skill(id).then(|| battle.main_skill(id)),
            Some(name) => battle
                .any_unit(id)
                .filter(|_| !name.is_empty())
                .and_then(|_| battle.named_ability(id, name)),
        });
        let Some(ability) = ability.filter(|_| !self.key.is_empty() && !self.to.is_empty()) else {
            return false;
        };
        let from = battle.board(Some(&battle.ability(&ability).board));
        let value = match &self.read {
            Read::Text(default) => Value::String(from.text(&self.key).unwrap_or(default).into()),
            Read::Float => Value::Number(from.number(&self.key).unwrap_or(0.)),
            Read::Integer => Value::Number(from.int(&self.key).unwrap_or(0) as f32),
        };
        battle.write(board, &self.to, value);
        true
    }
}

/// AssignMapPositionToBlackboard (Execute 3335850).
#[derive(Debug)]
struct AssignMapPositionToBlackboard {
    target: Target,
    x: String,
    y: String,
}

pub(in crate::parts) fn assign_map_position_to_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(AssignMapPositionToBlackboard {
        target: target(node, "_targetType")?,
        x: node.string("_XKey")?.into(),
        y: node.string("_YKey")?.into(),
    }))
}

impl ActionNode for AssignMapPositionToBlackboard {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let (x, y) = battle.ability_position(id);
        battle.write(board, &self.x, Value::Number(x));
        battle.write(board, &self.y, Value::Number(y));
        true
    }
}

/// NightmareShowBuff (Execute 31C0678): what it sets on the unit is read by the HUD alone.
#[derive(Debug)]
struct NightmareShowBuff(Target);

pub(in crate::parts) fn nightmare_show_buff(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    node.ignore(Unused::Battle, &["_nightmareBuffKey", "_isSelf"]);
    Ok(Box::new(NightmareShowBuff(target(node, "_targetType")?)))
}

impl ActionNode for NightmareShowBuff {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.0);
        target.is_some_and(|id| battle.any_unit(id).is_some())
    }
}

/// CheckGamePlayedTime 32D10A8, by the names of `COMPARE`.
#[derive(Debug)]
struct PlayedTime([bool; 3]);

pub(in crate::parts) fn played_time(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(PlayedTime(comparison(node)?)))
}

fn comparison(node: &mut Object<'_>) -> Result<[bool; 3]> {
    let rule = Data("require CompareType");
    super::one_of(node, "_condType", &COMPARE, rule)
}

impl ActionNode for PlayedTime {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        _: &mut Snapshot,
    ) -> bool {
        let limit = battle.fp(board, "duration", 0.);
        compare(&self.0, battle.fixed_play_time(), limit)
    }
}

/// CheckSpecificEnemyCount 32E101C.
#[derive(Debug)]
struct EnemyCount {
    target: Target,
    id: Option<String>,
    limit: i32,
    key: Option<String>,
    compare: [bool; 3],
}

pub(in crate::parts) fn enemy_count(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(EnemyCount {
        target: target(node, "_targetType")?,
        id: optional_key(node, "_enemyId")?,
        limit: node.int("_limitAmount")?,
        key: optional_key(node, "_limitAmountKey")?,
        compare: comparison(node)?,
    }))
}

impl ActionNode for EnemyCount {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        // 32E1184: any unit will do, which is only there to have one.
        let target = battle.action_target(snapshot, self.target);
        let target = target.filter(|&id| battle.any_unit(id).is_some());
        let (Some(_), Some(own)) = (target, &self.id) else {
            return false;
        };
        let enemies = battle.tables().of_type(true).iter();
        let same = enemies.filter(|&&id| battle.alive(id) && battle.unit_key(id) == own);
        let count = same.count() as i32;
        // 32E1300: with a key the field has no say, not even for a missing entry.
        let limit = match &self.key {
            Some(key) => battle.board(board).int(key).unwrap_or(0),
            None => self.limit,
        };
        compare(&self.compare, Fp::from(count), Fp::from(limit))
    }
}

/// HealCurrentGiantBossViaMaxHpRatio 3260624.
#[derive(Debug)]
struct HealGiantBoss(bool);

pub(in crate::parts) fn heal_giant_boss(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(HealGiantBoss(node.bool("_canGeneralShield")?)))
}

impl ActionNode for HealGiantBoss {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        // _GetCurrentGiantBoss 3260838.
        let mut enemies = battle.tables().of_type(true).iter().copied();
        let Some(boss) = enemies.find(|&id| battle.alive(id) && battle.is_giant_boss(id)) else {
            return false;
        };
        let amount = battle.fp(board, "hp_ratio", 0.) * battle.unit(boss).max_hp();
        let source = snapshot.source.map(|id| ObjectPtr::new(battle, id));
        let mut heal = Modifier::heal(amount, source, ObjectPtr::new(battle, boss));
        if self.0 {
            heal.flags |= Modifier::HEAL_CAN_GENERAL_SHIELD;
        }
        battle.apply_modifier(boss, &mut heal, true)
    }
}

/// IfSourceFromEnemyDirection 32E3EC8.
#[derive(Debug)]
struct SourceFromDirection {
    source: Target,
    enemy: Target,
    direction: i32,
}

pub(in crate::parts) fn source_from_direction(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(SourceFromDirection {
        source: target(node, "_sourceType")?,
        enemy: target(node, "_targetType")?,
        direction: super::spatial::cardinal(node, true)?,
    }))
}

impl ActionNode for SourceFromDirection {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let enemy = battle.action_target(snapshot, self.enemy);
        let enemy = enemy.filter(|&id| battle.is_enemy(id));
        let (Some(source), Some(enemy)) = (battle.action_target(snapshot, self.source), enemy)
        else {
            return false;
        };
        let Some(root) = battle.root_tile(enemy) else {
            return false;
        };
        let at = battle.grid(source);
        let body = || std::iter::once(&root).chain(&battle.enemy(enemy).sub_tiles);
        // 32E40CC and 32E40F8 compare a row with the far edge, 32E4124 and 32E4154 a column with the near one.
        match battle
            .board(board)
            .int("direction")
            .unwrap_or(self.direction)
        {
            0 => body().all(|tile| tile.row < at.row),
            1 => body().any(|tile| tile.col < at.col),
            2 => body().all(|tile| tile.row > at.row),
            3 => body().any(|tile| tile.col > at.col),
            _ => false,
        }
    }
}

/// HasCharacterInCertainDirection 333FC6C.
#[derive(Debug)]
struct CharacterInDirection {
    target: Target,
    direction: i32,
    same_side: bool,
    without_traps: bool,
    locates: bool,
    includes_self: bool,
    professions: i32,
}

pub(in crate::parts) fn character_in_direction(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(CharacterInDirection {
        target: target(node, "_target")?,
        direction: super::spatial::cardinal(node, false)?,
        same_side: node.bool("_checkSameSide")?,
        without_traps: node.bool("_excludeTrapCategory")?,
        locates: node.bool("_considerLocateRange")?,
        includes_self: node.bool("_includeSelfPos")?,
        professions: node.mask("_filterProfession", PROFESSIONS)?,
    }))
}

impl CharacterInDirection {
    /// _HasCharacterInGrids 3340878 for one tile.
    fn accepts(&self, battle: &Battle, target: InstanceId, at: Grid) -> bool {
        let Some(id) = battle.bottom(at).filter(|&id| battle.alive(id)) else {
            return false;
        };
        (!self.same_side || battle.unit(id).side == battle.unit(target).side)
            && (!self.without_traps || battle.character(id).category != 2)
            // 3340AD8: without a profession nobody passes.
            && self.professions != 0
            && battle.profession(id) & !self.professions == 0
    }
}

impl ActionNode for CharacterInDirection {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let (row, col) = FOUR[self.direction as usize];
        let from = if self.locates && battle.is_enemy(id) && battle.enemy(id).locate.is_some() {
            // _CollectBorderTiles 33403D8: of each line only the tile that is farthest in the direction.
            let tiles = battle.located_tiles(id);
            let ahead = |a: &Grid, c: &Grid| {
                let (rows, cols) = (a.row - c.row, a.col - c.col);
                rows * col == cols * row && rows * row + cols * col > 0
            };
            let first = |tile: &&Grid| !tiles.iter().any(|other| ahead(other, tile));
            tiles.iter().filter(first).copied().collect()
        } else {
            vec![battle.grid(id)]
        };
        // GetGridPositionsAlongTheDirection 2BFE4C4.
        let skipped = i32::from(!self.includes_self);
        from.into_iter().any(|tile| {
            let step = |n| Grid {
                row: tile.row + n * row,
                col: tile.col + n * col,
            };
            let line = (skipped..).map(step);
            line.take_while(|&at| battle.on_map(at))
                .any(|at| self.accepts(battle, id, at))
        })
    }
}

/// FaceToDirectionViaMoreTargets 3348E8C.
#[derive(Debug)]
struct FaceToMore {
    owner: Target,
    options: Arc<OptionsData>,
    range: Option<String>,
    /// The mask of the positions that count, with `_checkBuildableType`.
    buildable: Option<i32>,
}

pub(in crate::parts) fn face_to_more(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mut options = None;
    node.below("_targetOptions", &mut |fields| {
        options = Some(target_options(fields)?);
        Ok(())
    })?;
    let buildable = if node.bool("_checkBuildableType")? {
        Some(node.mask("_buildableType", BUILDABLE)?)
    } else {
        node.ignore(Unused::Native, &["_buildableType"]);
        None
    };
    Ok(Box::new(FaceToMore {
        owner: target(node, "_ownerType")?,
        options: Arc::new(options.expect("it has been read")),
        range: node.nullable("_rangeId")?,
        buildable,
    }))
}

impl ActionNode for FaceToMore {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let owner = battle.action_target(snapshot, self.owner);
        let Some(id) = owner.filter(|&id| battle.any_unit(id).is_some()) else {
            return false;
        };
        let given = battle.board(board).text("range_id").map(str::to_owned);
        let Some(range) = given.or_else(|| self.range.clone()) else {
            return true;
        };
        let options = TargetOptions::bind(self.options.clone(), battle, id);
        let mut most = 0;
        for (direction, to) in DIRECTIONS.into_iter().enumerate() {
            let at = battle.grid(id);
            let mut found = battle.find_on_tiles(&range, at, direction as u8, &options);
            // 3349264: an enemy has no build condition and does not count.
            if let Some(mask) = self.buildable {
                found.retain(|&id| {
                    battle.is_character(id)
                        && battle.character(id).build_condition.buildable & mask > 0
                });
            }
            // 3349120: it turns for each direction that has more than all before it, not once at the end.
            if found.len() > most {
                most = found.len();
                battle.set_body_and_face_direction(id, to, false);
            }
        }
        true
    }
}

/// RecordAbilityRemainingTime 3300DC4.
#[derive(Debug)]
struct RecordRemaining {
    owner: Target,
    ability: String,
    key: Option<String>,
}

pub(in crate::parts) fn record_remaining(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(RecordRemaining {
        owner: target(node, "_ownerType")?,
        ability: node.string("_abilityName")?.into(),
        key: optional_key(node, "_recordKey")?,
    }))
}

impl ActionNode for RecordRemaining {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let owner = battle.action_target(snapshot, self.owner);
        let Some(id) = owner.filter(|&id| battle.any_unit(id).is_some()) else {
            return false;
        };
        if let Some(key) = &self.key {
            if let Some(ability) = battle.named_ability(id, &self.ability) {
                let left = battle.ability(&ability).cooldown.remaining;
                battle.write(board, key, Value::Number(left.as_float()));
            }
        }
        true
    }
}
