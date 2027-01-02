//! Package a1 action nodes.
use super::{BuffKey, Site, one_of, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, By, Fp,
    action::{ALL, ActionNode, BUFF, BoardRef, FROM_PROJECTILE, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;

/// AddExcludeCharacterToDynamicBuffTile (Execute 333834C, allowedSource 33382E4).
#[derive(Debug)]
struct AddExcludeCharacterToDynamicBuffTile(Target);

pub(in crate::parts) fn add_exclude_character_to_dynamic_buff_tile(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(AddExcludeCharacterToDynamicBuffTile(target(
        node,
        "_targetType",
    )?)))
}

impl ActionNode for AddExcludeCharacterToDynamicBuffTile {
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
        let Some(id) = battle
            .action_target(snapshot, self.0)
            .filter(|&id| battle.is_character(id) && battle.alive(id))
        else {
            return false;
        };
        let Some(root) = battle.root_tile(id) else {
            return false;
        };
        crate::parts::tile::live::add_exclude_character(battle, root, id)
    }
}

/// AssignBuffStackCntToBlackboard (Execute 31C547C, allowedSource 31C5414).
#[derive(Debug)]
struct AssignBuffStackCntToBlackboard {
    owner: Target,
    use_snapshot_buff: bool,
    buff_key: String,
    source: Option<Target>,
    assign_to_buff: Option<String>,
    blackboard_key: Option<String>,
}

pub(in crate::parts) fn assign_buff_stack_cnt_to_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let owner = target(node, "_buffOwner")?;
    let use_snapshot_buff = node.bool("_useSnapshotBuff")?;
    let buff_key = if use_snapshot_buff {
        node.ignore(Unused::Native, &["_buffKey"]);
        String::new()
    } else {
        optional_key(node, "_buffKey")?.unwrap_or_default()
    };
    let source = if node.bool("_checkBuffCntSource")? {
        Some(target(node, "_buffCntSource")?)
    } else {
        node.ignore(Unused::Native, &["_buffCntSource"]);
        None
    };
    let assign_to_buff = if node.bool("_assignToSnapshot")? {
        node.ignore(Unused::Native, &["_buffToAssignKey"]);
        None
    } else {
        Some(optional_key(node, "_buffToAssignKey")?.unwrap_or_default())
    };
    let blackboard_key = optional_key(node, "_blackboardKey")?;
    Ok(Box::new(AssignBuffStackCntToBlackboard {
        owner,
        use_snapshot_buff,
        buff_key,
        source,
        assign_to_buff,
        blackboard_key,
    }))
}

impl ActionNode for AssignBuffStackCntToBlackboard {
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
        let Some(owner) = battle.action_target(snapshot, self.owner) else {
            return false;
        };
        let by = match self.source {
            Some(who) => {
                let Some(src) = battle.action_target(snapshot, who) else {
                    return false;
                };
                By::Only(Some(src))
            }
            None => By::Anyone,
        };
        if self.use_snapshot_buff && snapshot.buff.is_none() {
            return false;
        }
        let Some(key) = self.blackboard_key.as_deref() else {
            return false;
        };
        let count = if self.use_snapshot_buff {
            let own = snapshot.buff.unwrap();
            battle
                .unit(own.target)
                .buffs
                .stack(own.uid, false)
                .unwrap_or(0)
        } else {
            battle.stack_of(owner, &self.buff_key, by, false)
        };
        let target_board = if let Some(buff_key) = self.assign_to_buff.as_deref() {
            let Some(found) = battle.enabled_buffs(owner, buff_key, By::Anyone).next() else {
                return false;
            };
            let Some(h) = battle.unit(found.target).buffs.board(found.uid).cloned() else {
                return false;
            };
            Some(h)
        } else {
            None
        };
        let dest = target_board.as_ref().or(board);
        battle.write(dest, key, Value::Number(count as f32));
        true
    }
}

/// AssignCharacterSharedBBToBlackboard (Execute 31A620C, allowedSource 31A60D8).
#[derive(Debug)]
struct AssignCharacterSharedBBToBlackboard {
    character: Target,
    source_bb_key: Option<String>,
    source_key_from_bb_key: Option<String>,
    target_bb_key: Option<String>,
}

pub(in crate::parts) fn assign_character_shared_bb_to_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let character = target(node, "_character")?;
    let source_bb_key = optional_key(node, "_sourceBBKey")?;
    let source_key_from_bb_key = optional_key(node, "_sourceKeyFromBBKey")?;
    let target_bb_key = optional_key(node, "_targetBBKey")?;
    Ok(Box::new(AssignCharacterSharedBBToBlackboard {
        character,
        source_bb_key,
        source_key_from_bb_key,
        target_bb_key,
    }))
}

impl ActionNode for AssignCharacterSharedBBToBlackboard {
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
        let Some(id) = battle
            .action_target(snapshot, self.character)
            .filter(|&id| battle.is_character(id))
        else {
            return false;
        };
        let Some(target_key) = self.target_bb_key.as_deref() else {
            return false;
        };
        let resolved = self
            .source_key_from_bb_key
            .as_deref()
            .and_then(|k| battle.board(board).text(k))
            .or(self.source_bb_key.as_deref())
            .filter(|k| !k.is_empty());
        let Some(source_key) = resolved else {
            return false;
        };
        let Some(value) = battle.shared(id).board.number(source_key) else {
            return false;
        };
        battle.write(board, target_key, Value::Number(value));
        true
    }
}

/// AssignCurrentModeToBlackboard (Execute 319703C, allowedSource 3196FD4).
#[derive(Debug)]
struct AssignCurrentModeToBlackboard {
    key: String,
    target: Target,
}

pub(in crate::parts) fn assign_current_mode_to_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let key = node
        .get("_blackbaordKey")?
        .nullable_string()?
        .unwrap_or_default()
        .to_owned();
    let target = target(node, "_targetType")?;
    Ok(Box::new(AssignCurrentModeToBlackboard { key, target }))
}

impl ActionNode for AssignCurrentModeToBlackboard {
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
        let mode = battle.unit(id).mode_index() as f32;
        battle.write(board, &self.key, Value::Number(mode));
        true
    }
}

/// AssignHostBlackboardToBuffBlackboard (Execute 31A0F60, allowedSource 31A0E1C).
#[derive(Debug)]
struct AssignHostBlackboardToBuffBlackboard {
    host_target: Target,
    host_buff_key: Option<String>,
    from_key: Option<String>,
    to_key: Option<String>,
    default_value: f32,
}

pub(in crate::parts) fn assign_host_blackboard_to_buff_blackboard(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let host_target = target(node, "_hostTargetType")?;
    let host_buff_key = optional_key(node, "_hostBuffKey")?;
    let from_key = optional_key(node, "_fromBlackboardKey")?;
    let to_key = optional_key(node, "_toBlackboardKey")?;
    let default_value = node.float("_defaultValue")?;
    Ok(Box::new(AssignHostBlackboardToBuffBlackboard {
        host_target,
        host_buff_key,
        from_key,
        to_key,
        default_value,
    }))
}

impl ActionNode for AssignHostBlackboardToBuffBlackboard {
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
        let (Some(from_key), Some(to_key), Some(host_buff_key)) = (
            self.from_key.as_deref(),
            self.to_key.as_deref(),
            self.host_buff_key.as_deref(),
        ) else {
            return false;
        };
        let Some(board) = board else {
            return false;
        };
        let Some(id) = battle.action_target(snapshot, self.host_target) else {
            return false;
        };
        let Some(host) = battle.fetch_host(id) else {
            return false;
        };
        let Some(buff) = battle.enabled_buffs(host, host_buff_key, By::Anyone).next() else {
            return false;
        };
        let value = battle
            .unit(buff.target)
            .buffs
            .board(buff.uid)
            .and_then(|h| battle.board(Some(h)).number(from_key))
            .unwrap_or(self.default_value);
        battle.write(Some(board), to_key, Value::Number(value));
        true
    }
}

/// CheckCharacterIsMannuallySpawned (Execute 32D9A74, allowedSource 32D9A0C).
#[derive(Debug)]
struct CheckCharacterIsManuallySpawned(Target);

pub(in crate::parts) fn check_character_is_manually_spawned(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(CheckCharacterIsManuallySpawned(target(
        node,
        "_ownerType",
    )?)))
}

impl ActionNode for CheckCharacterIsManuallySpawned {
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
        battle
            .action_target(snapshot, self.0)
            .filter(|&id| battle.is_character(id))
            .is_some_and(|id| battle.character(id).manual)
    }
}

/// FinishTokenBuffsById (Execute 31C3D20, allowedSource 31C3CB8).
#[derive(Debug)]
struct FinishTokenBuffsById {
    source: Target,
    key: BuffKey,
    dec_cnt_if_stack: bool,
    update_override_map: bool,
}

pub(in crate::parts) fn finish_token_buffs_by_id(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let source = target(node, "_sourceType")?;
    let key = BuffKey::read(node, "_buffKey", "_loadFromBlackboard")?;
    let dec_cnt_if_stack = node.bool("_decCntIfStack")?;
    let update_override_map = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishTokenBuffsById {
        source,
        key,
        dec_cnt_if_stack,
        update_override_map,
    }))
}

impl ActionNode for FinishTokenBuffsById {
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
        let Some(id) = battle
            .action_target(snapshot, self.source)
            .filter(|&id| battle.is_character(id))
        else {
            return false;
        };
        let key = self.key.get(battle, board);
        let tokens: Vec<_> = battle.token_or_host(id).take(128).collect();
        if let Some(key) = key {
            for token in tokens {
                if self.dec_cnt_if_stack {
                    battle.unstack_buffs(token, &key, None, (1, self.update_override_map));
                } else {
                    battle.remove_buffs(token, &key, None);
                }
            }
        }
        true
    }
}

/// CheckCharacterSkillType (Execute 32EDA08, allowedSource 32ED9A0).
#[derive(Debug)]
struct CheckCharacterSkillType {
    skill_type: i32,
    target: Target,
}

pub(in crate::parts) fn check_character_skill_type(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let skill_type = one_of(
        node,
        "_skillType",
        &[("PASSIVE", 0), ("MANUAL", 1), ("AUTO", 2)],
        Data("require a SkillType"),
    )?;
    let target = target(node, "_targetType")?;
    Ok(Box::new(CheckCharacterSkillType { skill_type, target }))
}

impl ActionNode for CheckCharacterSkillType {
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
        battle
            .action_target(snapshot, self.target)
            .filter(|&id| battle.is_character(id) && battle.has_skill(id))
            .is_some_and(|id| battle.skill(id).kind as i32 == self.skill_type)
    }
}

/// CheckDistanceToProjectileCenter (Execute 327DAFC, allowedSource 327DA94).
#[derive(Debug)]
struct CheckDistanceToProjectileCenter {
    target: Target,
    cond: Comparison,
    dist_key: Option<String>,
    use_buff_projectile: bool,
}

pub(in crate::parts) fn check_distance_to_projectile_center(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let target = target(node, "_targetType")?;
    let cond = Comparison::read(node, "_condType")?;
    let dist_key = optional_key(node, "_distBbKey")?;
    let use_buff_projectile = node.bool("_useBuffProjectile")?;
    Ok(Box::new(CheckDistanceToProjectileCenter {
        target,
        cond,
        dist_key,
        use_buff_projectile,
    }))
}

impl ActionNode for CheckDistanceToProjectileCenter {
    fn allowed_source(&self) -> SourceType {
        FROM_PROJECTILE
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let proj = if self.use_buff_projectile {
            snapshot
                .buff
                .and_then(|own| battle.unit(own.target).buffs.state(own.uid)?.projectile)
                .and_then(|p| p.lock(battle))
        } else {
            snapshot.projectile
        };
        let Some(proj) = proj else {
            return false;
        };
        let limit = board
            .and_then(|h| {
                self.dist_key
                    .as_deref()
                    .and_then(|k| battle.board(Some(h)).number(k))
            })
            .unwrap_or(-1.0);
        let [px, py, _] = battle.shot(proj).position;
        let (tx, ty) = battle.ability_position(target);
        let dx = px - tx;
        let dy = py - ty;
        let dist = (dx * dx + dy * dy).sqrt();
        self.cond.test(Fp::from_float(dist), Fp::from_float(limit))
    }
}

/// CheckFaceLOrR (Execute 32DE054, allowedSource 32DDFEC).
#[derive(Debug)]
struct CheckFaceLOrR {
    target: Target,
    direction: i32,
}

pub(in crate::parts) fn check_face_l_or_r(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let target = target(node, "_target")?;
    let direction = one_of(
        node,
        "_direction",
        &[("UP", 0), ("RIGHT", 1), ("DOWN", 2), ("LEFT", 3)],
        Data("require a cardinal direction"),
    )?;
    Ok(Box::new(CheckFaceLOrR { target, direction }))
}

impl ActionNode for CheckFaceLOrR {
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
        battle
            .action_target(snapshot, self.target)
            .is_some_and(|id| {
                // CharacterAnimator::get_faceLOrR (26A4C0C) / UnitAnimator::get_faceLOrR (26F13C0).
                let face = if battle.unit(id).left { 3 } else { 1 };
                face == self.direction
            })
    }
}

/// DamageScaleAccordingToHpRatio (Execute 322BA68, CalculateFinalValue 322BCA0, allowedSource 322BA00).
#[derive(Debug)]
struct DamageScaleAccordingToHpRatio {
    mask: Option<u32>,
    ways: u8,
    min_hp_ratio: f32,
    max_hp_ratio: f32,
    min_addon_key: Option<String>,
    max_addon_key: Option<String>,
    hp_ratio_source: Target,
}

pub(in crate::parts) fn damage_scale_according_to_hp_ratio(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    let mask = super::modifier::damage_mask(node)?;
    let ways = super::modifier::way_mask(node)?;
    let min_hp_ratio = node.float("_minHpRatio")?;
    let max_hp_ratio = node.float("_maxHpRatio")?;
    let min_addon_key = optional_key(node, "_minAddOnScaleKey")?;
    let max_addon_key = optional_key(node, "_maxAddOnScaleKey")?;
    let hp_ratio_source = target(node, "_hpRatioSource")?;
    Ok(Box::new(DamageScaleAccordingToHpRatio {
        mask,
        ways,
        min_hp_ratio,
        max_hp_ratio,
        min_addon_key,
        max_addon_key,
        hp_ratio_source,
    }))
}

impl ActionNode for DamageScaleAccordingToHpRatio {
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
        let m = &snapshot.modifier;
        if (m.is_cancelled() && m.is_damage())
            || self
                .mask
                .is_some_and(|mask| !super::modifier::within(mask, m.damage))
            || m.apply_way & !self.ways != 0
        {
            return false;
        }
        let Some(hp_ratio) = super::condition::hp_ratio(battle, snapshot, self.hp_ratio_source)
        else {
            return false;
        };
        let min_hp = battle.fp(board, "min_hp_ratio", self.min_hp_ratio);
        let max_hp = battle.fp(board, "max_hp_ratio", self.max_hp_ratio);
        let min_addon = self
            .min_addon_key
            .as_deref()
            .map_or(Fp::from(0), |k| battle.fp(board, k, 0.));
        let max_addon = self
            .max_addon_key
            .as_deref()
            .map_or(Fp::from(0), |k| battle.fp(board, k, 0.));
        // MathUtil.InverseLerp (99E9AE0), Clamp01, TSMath.Lerp (99F1AD8).
        let t = if min_hp == max_hp {
            Fp::from(0)
        } else {
            ((hp_ratio - min_hp) / (max_hp - min_hp)).clamp(Fp::from(0), Fp::from(1))
        };
        let scale = Fp::from(1) + min_addon + (max_addon - min_addon) * t;
        snapshot
            .modifier
            .set_value(snapshot.modifier.value() * scale);
        true
    }
}

/// FilterChargeTimes (Execute 33578D8, allowedSource 3357870).
#[derive(Debug)]
struct FilterChargeTimes {
    target: Target,
    times: i32,
    is_ex: bool,
    compare: Comparison,
}

pub(in crate::parts) fn filter_charge_times(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let target = target(node, "_targetType")?;
    let times = node.int("_times")?;
    let is_ex = node.bool("_isExCharge")?;
    let compare = Comparison::read(node, "_compareType")?;
    Ok(Box::new(FilterChargeTimes {
        target,
        times,
        is_ex,
        compare,
    }))
}

impl ActionNode for FilterChargeTimes {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle
            .action_target(snapshot, self.target)
            .filter(|&id| battle.is_character(id))
        else {
            return false;
        };
        let Some(trait_ab) = battle.own_trait_ability(id) else {
            return false;
        };
        let times = battle.board(board).int("times").unwrap_or(self.times);
        let Some(count) =
            crate::parts::ability::charge::charge_times(battle, &trait_ab, self.is_ex)
        else {
            return false;
        };
        self.compare.test(Fp::from(count), Fp::from(times))
    }
}

/// CharSkillManualTriggerCountEvent (Execute 3365F80, allowedSource 3365F18).
#[derive(Debug)]
struct CharSkillManualTriggerCountEvent(Target);

pub(in crate::parts) fn char_skill_manual_trigger_count_event(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Node {
    Ok(Box::new(CharSkillManualTriggerCountEvent(target(
        node,
        "_targetType",
    )?)))
}

impl ActionNode for CharSkillManualTriggerCountEvent {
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
        let Some(id) = battle
            .action_target(snapshot, self.0)
            .filter(|&id| battle.is_character(id) && battle.has_skill(id))
        else {
            return false;
        };
        crate::parts::skill::Ammunition::manual_trigger_count_event(battle, id);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::{BuffTable, Field, Log, Templates, User};
    use crate::engine::{
        Blackboard, BlackboardValue as V, Buff, By, Fp, ObjectPtr,
        action::{ActionList, BUFF},
        edited_neighbours,
    };
    use crate::parts::NODES;
    use crate::read::Table;
    use crate::stage::prefab::shipped::{LEVEL_INPUTS, pick};
    use serde_json::Value as Json;
    use std::{collections::BTreeMap, path::Path, sync::LazyLock};

    const FILE: &str = "data/gamedata/battle/buff_template_data.json";

    fn row(key: &str, name: &str) -> Json {
        static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
        let raw = Log::load(|log| TABLE.get(log, key)).unwrap().unwrap();
        pick(&raw, name)
            .unwrap_or_else(|| panic!("{name} in {key}"))
            .clone()
    }

    fn load(nodes: &[Json]) -> ActionList {
        let file = Path::new(FILE);
        let root = Path::new("data/gamedata");
        let buffs = BuffTable::new(root);
        let raw = BTreeMap::new();
        let breaks = BTreeMap::new();
        let mut t = Templates::new(NODES, &raw, (&buffs, &breaks), (root, &LEVEL_INPUTS));
        Log::load(|log| {
            t.ability_actions(
                Field::root(log, file, &Json::Array(nodes.to_vec())),
                &Blackboard::default(),
                User {
                    log,
                    file,
                    path: "actions",
                },
            )
        })
        .unwrap()
    }

    #[test]
    fn a1_add_exclude_character_requires_reset_tile() {
        let list = load(&[row(
            "chen3_s2[try_resapwn]",
            "AddExcludeCharacterToDynamicBuffTile",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.source = Some(id);
        // Plain tile has no ResetTileWhenCharacterLeave -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        // Missing source -> false.
        s.source = None;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_assign_buff_stack_cnt_reads_stack_and_writes_target_board() {
        let to_snap = load(&[row(
            "morphs_s_1_token[check]",
            "AssignBuffStackCntToBlackboard",
        )]);
        let to_buff = load(&[row(
            "sbell2_t1[enemy_enter]",
            "AssignBuffStackCntToBlackboard",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        let board = b.boards.insert(Blackboard::default());
        // No matching buff yet -> writes 0.
        assert!(b.run_actions(&to_snap, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).number("s1_extra_cnt"), Some(0.));
        // Add a stackable buff with key morphs_t_1[upgrade].
        let buff = Buff {
            key: "morphs_t_1[upgrade]".into(),
            lifetime: None,
            modifiers: vec![],
            flags: vec![],
        };
        let _ = b.add_buff(id, Some(id), buff).unwrap().unwrap();
        assert!(b.run_actions(&to_snap, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).number("s1_extra_cnt"), Some(1.));
        // Target buff missing -> false (counterexample).
        assert!(!b.run_actions(&to_buff, Some(&board), BUFF, &mut s));
    }

    #[test]
    fn a1_assign_character_shared_bb_copies_float_or_fails_if_missing() {
        let list = load(&[row(
            "act1vautochess_band14_buff",
            "AssignCharacterSharedBBToBlackboard",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        let board = b.boards.insert(Blackboard::default());
        // Counterexample: key absent in sharedData -> false.
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        b.shared_data(id).put("band_14_cnt", V::Number(3.5));
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).number("cnt"), Some(3.5));
    }

    #[test]
    fn a1_assign_current_mode_writes_mode_index() {
        let list = load(&[row(
            "closur_ourbase_t_1[listener]",
            "AssignCurrentModeToBlackboard",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        let board = b.boards.insert(Blackboard::default());
        // Counterexample: no buff owner -> false.
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(b.board(Some(&board)).number("tmp"), Some(0.));
    }

    #[test]
    fn a1_assign_host_blackboard_requires_host_and_buff() {
        let list = load(&[row(
            "prosts[atk_up]",
            "AssignHostBlackboardToBuffBlackboard",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        let board = b.boards.insert(Blackboard::default());
        // Counterexample: non-token character has no host -> false.
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        // Missing board -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_check_character_is_manually_spawned_reads_manual_flag() {
        let list = load(&[row(
            "[g]character_extra_cost",
            "CheckCharacterIsMannuallySpawned",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        b.character_mut(id).manual = true;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        // Counterexample: manual = false -> false.
        b.character_mut(id).manual = false;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_finish_token_buffs_by_id_checks_character_owner() {
        let list = load(&[row("mlyss_s_3[buff]", "FinishTokenBuffsById")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        // Counterexample: missing buff owner -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        // Character owner with 0 tokens -> true.
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        assert!(b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_check_character_skill_type_needs_a_skill() {
        let list = load(&[row(
            "atk_up_on_manual_skill_start[listener]",
            "CheckCharacterSkillType",
        )]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        // Counterexample: no buff owner -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        // Nor without a skill.
        assert!(!b.has_skill(id));
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_check_distance_to_projectile_center_requires_projectile() {
        let list = load(&[row("lemuen_s3_attack", "CheckDistanceToProjectileCenter")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.target = Some(id);
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "dist_1", V::Number(5.0));
        // Counterexample: buff has no sourceProjectile -> false.
        assert!(!b.run_actions(
            &list,
            Some(&board),
            crate::engine::action::FROM_PROJECTILE,
            &mut s
        ));
    }

    #[test]
    fn a1_check_face_l_or_r_reads_logical_left() {
        let list = load(&[row("aglna2_s_3[mode]", "CheckFaceLOrR")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        b.unit_mut(id).left = false;
        assert!(b.run_actions(&list, None, BUFF, &mut s));
        // Counterexample: facing left does not match RIGHT -> false.
        b.unit_mut(id).left = true;
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_damage_scale_according_to_hp_ratio_scales_modifier() {
        let list = load(&[row("demetr_t1[dmg_inc]", "DamageScaleAccordingToHpRatio")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        s.modifier.set_value(Fp::from(100));
        let board = b.boards.insert(Blackboard::default());
        b.write(Some(&board), "min_add_on_scale", V::Number(0.25));
        b.write(Some(&board), "max_add_on_scale", V::Number(0.5));
        // Counterexample: missing modifier target -> false.
        assert!(!b.run_actions(&list, Some(&board), BUFF, &mut s));
        let max_hp = b.unit(id).max_hp();
        b.unit_mut(id).hp = max_hp;
        s.modifier.target = Some(ObjectPtr::new(&b, id));
        // Full HP (hpRatio = 1.0) -> 1 + 0.5 = 1.5x -> 150.
        assert!(b.run_actions(&list, Some(&board), BUFF, &mut s));
        assert_eq!(s.modifier.value(), Fp::from(150));
    }

    #[test]
    fn a1_filter_charge_times_rejects_non_charge_trait() {
        let list = load(&[row("ebnhlz_e_003_trait", "FilterChargeTimes")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        // Counterexample: no buff owner -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        // Operator without chargeable trait -> false.
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_create_card_buff_with_select_order_needs_a_buff_and_a_card() {
        let list = load(&[row("makiri_e_002[tr]", "CreateCardBuffWithSelectOrder")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        // Counterexample: missing snapshot.buff -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        // Both operators are deployed, so no card is shown.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
    }

    #[test]
    fn a1_char_skill_manual_trigger_count_event_checks_skill() {
        let list = load(&[row("mcnist_s_2_shield", "CharSkillManualTriggerCountEvent")]);
        let (mut b, id, _) = edited_neighbours(|_| {});
        let mut s = b.snapshot();
        // Counterexample: no buff source -> false.
        assert!(!b.run_actions(&list, None, BUFF, &mut s));
        s.buff = b.enabled_buffs(id, "moeshd_t_1[self]", By::Anyone).next();
        // Character with skill -> true (even when skill is not CastSkillWithLimitTimes).
        assert_eq!(b.run_actions(&list, None, BUFF, &mut s), b.has_skill(id));
    }
}
