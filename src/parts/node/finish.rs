//! Nodes that end the buffs of a unit by their key, their source or what they do.
use super::{BuffKey, Site, flag, optional_key, target};
use crate::engine::BattleController;
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::entity::{BattleSide, Flag};
use crate::read::{Fields, Object, Result, Unused};

/// Which buffs with its key a FinishBuffsById ends, and how.
#[derive(Debug)]
enum Takes {
    /// Without `_decCntIfStack`.
    Whole,
    /// `_decCntIfStack`: only so many of the stack of each, `_decCnt` or what the board has under
    /// `_decCntKey`. The bool is `_updateOverrideMap`.
    Stacked(i32, Option<String>, bool),
    /// `_checkBuffSource`: those of this source, and with `_alsoClearNullSource` those whose source is
    /// gone.
    Of(ActionTargetType, bool),
}

/// Which units FinishBuffsById visits.
#[derive(Debug)]
enum Scope {
    One(ActionTargetType, bool),
    Blockee(ActionTargetType, bool),
    /// UnitManager.characters: whoever is on the side of the operators (333958C).
    Characters,
    /// UnitManager.enemies: whoever is on the side of the enemies (333995C).
    Enemies,
}

/// FinishBuffsById 31AFA40, FinishBuffsOfEveryCharacterById 333958C,
/// FinishBuffsOfEveryEnemyById 333995C.
#[derive(Debug)]
struct FinishBuffsById {
    scope: Scope,
    key: BuffKey,
    takes: Takes,
    /// `_excludeThisBuff`: not the one that runs the node.
    spares: bool,
}

pub(in crate::parts) fn finish_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = BuffKey::read(node, "_buffKey", "_loadFromBlackboard");
    let aim = target(node, "_targetType");
    let host = node.bool("_finishHostBuff")?;
    let (of, stacks) = (node.bool("_checkBuffSource"), node.bool("_decCntIfStack"));
    let (by_source, by_count) = (
        ["_sourceType", "_alsoClearNullSource"],
        ["_decCnt", "_decCntKey", "_updateOverrideMap"],
    );
    let mut spares = Ok(false);
    let takes = if let Ok(true) = of {
        // 31AFC5C.
        node.ignore(Unused::Native, &by_count);
        node.ignore(Unused::Native, &["_excludeThisBuff"]);
        let [source, orphans] = by_source;
        let (source, orphans) = (target(node, source), node.bool(orphans));
        source.and_then(|source| Ok(Takes::Of(source, orphans?)))
    } else {
        node.ignore(Unused::Native, &by_source);
        spares = node.bool("_excludeThisBuff");
        if let Ok(true) = stacks {
            let [count, key, updates] = by_count;
            let (count, key) = (node.int(count), optional_key(node, key));
            let updates = node.bool(updates);
            count.and_then(|count| Ok(Takes::Stacked(count, key?, updates?)))
        } else {
            // 27B8168: the next one of a group acts at once.
            node.ignore(Unused::Native, &by_count);
            Ok(Takes::Whole)
        }
    };
    of.and(stacks)?;
    Ok(Box::new(FinishBuffsById {
        scope: Scope::One(aim?, host),
        key: key?,
        takes: takes?,
        spares: spares?,
    }))
}

/// FinishBuffsByIdFromBlockee 31B0378.
pub(in crate::parts) fn blockee(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let takes = if o.bool("_decCntIfStack")? {
        Takes::Stacked(1, None, o.bool("_updateOverrideMap")?)
    } else {
        o.ignore(Unused::Native, &["_updateOverrideMap"]);
        Takes::Whole
    };
    Ok(Box::new(FinishBuffsById {
        scope: Scope::Blockee(
            target(o, "_targetType")?,
            o.bool("_considerEnemyAsBlocker")?,
        ),
        key: BuffKey::read(o, "_buffKey", "_loadFromBlackboard")?,
        takes,
        spares: false,
    }))
}

pub(in crate::parts) fn every_character(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let takes = if node.bool("_checkBuffSource")? {
        node.ignore(Unused::Native, &["_decCntIfStack", "_updateOverrideMap"]);
        Takes::Of(
            target(node, "_sourceType")?,
            node.bool("_alsoClearNullSource")?,
        )
    } else {
        node.ignore(Unused::Native, &["_sourceType", "_alsoClearNullSource"]);
        if node.bool("_decCntIfStack")? {
            Takes::Stacked(1, None, node.bool("_updateOverrideMap")?)
        } else {
            node.ignore(Unused::Native, &["_updateOverrideMap"]);
            Takes::Whole
        }
    };
    Ok(Box::new(FinishBuffsById {
        scope: Scope::Characters,
        key: BuffKey::read(node, "_buffKey", "_loadFromBlackboard")?,
        takes,
        spares: false,
    }))
}

/// FinishBuffsOfEveryEnemyById 333995C.
pub(in crate::parts) fn every_enemy(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (key, takes) = if node.bool("_checkBuffSource")? {
        // 3339B38: uses literal _buffKey and alsoClearNullSource = true.
        node.ignore(
            Unused::Native,
            &[
                "_loadFromBlackboard",
                "_decCntIfStack",
                "_updateOverrideMap",
            ],
        );
        (
            BuffKey {
                own: optional_key(node, "_buffKey")?,
                from_board: false,
            },
            Takes::Of(target(node, "_source")?, true),
        )
    } else {
        node.ignore(Unused::Native, &["_source"]);
        let key = BuffKey::read(node, "_buffKey", "_loadFromBlackboard")?;
        let takes = if node.bool("_decCntIfStack")? {
            Takes::Stacked(1, None, node.bool("_updateOverrideMap")?)
        } else {
            node.ignore(Unused::Native, &["_updateOverrideMap"]);
            Takes::Whole
        };
        (key, takes)
    };
    Ok(Box::new(FinishBuffsById {
        scope: Scope::Enemies,
        key,
        takes,
        spares: false,
    }))
}

impl ActionNode for FinishBuffsById {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// Only the blockee variant fails for a missing target (31B04C0).
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let key = self.key.get(battle, board);
        let except = snapshot.buff.filter(|_| self.spares);
        let remove = |battle: &mut BattleController, target| {
            match (&self.takes, key.as_deref()) {
                (&Takes::Of(source, orphans), key) => {
                    let Some(source) = battle.action_target(snapshot, source) else {
                        return false;
                    };
                    battle.remove_buffs_of(target, Some(source), key, orphans);
                }
                (_, None) => {}
                (Takes::Whole, Some(key)) => {
                    battle.remove_buffs(target, key, except);
                }
                (Takes::Stacked(count, counted, updates), Some(key)) => {
                    let written = counted.as_deref().and_then(|k| battle.board(board).int(k));
                    battle.unstack_buffs(
                        target,
                        key,
                        except,
                        (written.unwrap_or(*count), *updates),
                    );
                }
            }
            true
        };
        match self.scope {
            Scope::One(aim, host) => {
                let Some(target) = battle.action_target(snapshot, aim) else {
                    return true;
                };
                if host {
                    let Some(host) = battle.host_of(target) else {
                        return false;
                    };
                    remove(battle, host);
                } else {
                    remove(battle, target);
                }
            }
            Scope::Blockee(aim, consider_enemy) => {
                let Some(id) = battle.action_target(snapshot, aim) else {
                    return false;
                };
                if battle.is_enemy(id) {
                    if let Some(blocker) = battle.blocker(id) {
                        remove(battle, blocker);
                    }
                    if !consider_enemy {
                        return true;
                    }
                } else if !battle.is_character(id) {
                    return true;
                }
                // 31B0720 / 31B0830: removal can change the list.
                let mut index = 0;
                while let Some(&enemy) = battle.blocked_by(id).get(index) {
                    remove(battle, enemy);
                    index += 1;
                }
            }
            Scope::Characters | Scope::Enemies => {
                let side = match self.scope {
                    Scope::Enemies => BattleSide::Enemy,
                    _ => BattleSide::Ally,
                };
                // UnorderedArray.Enumerator.MoveNext 8DB7CC4 begins with the last one.
                let units = battle.tables().of_side(side).to_vec();
                // 333974C / 3339B1C: a missing source stops or skips every unit and still succeeds.
                for id in units.into_iter().rev() {
                    if !remove(battle, id) {
                        break;
                    }
                }
            }
        }
        true
    }
}

#[derive(Debug)]
struct FinishSeveral {
    target: ActionTargetType,
    keys: Vec<String>,
    decrement: bool,
    update: bool,
}

pub(in crate::parts) fn several(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(FinishSeveral {
        target: target(o, "_targetType")?,
        keys: o.words("_buffKeys")?,
        decrement: o.bool("_decCntIfStack")?,
        update: o.bool("_updateOverrideMap")?,
    }))
}

impl ActionNode for FinishSeveral {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 31B0120 / 31B0254: resolve once before removal callbacks, even for repeated keys.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if let Some(id) = b.action_target(s, self.target) {
            for key in &self.keys {
                if self.decrement {
                    b.unstack_buffs(id, key, None, (1, self.update));
                } else {
                    b.remove_buffs(id, key, None);
                }
            }
        }
        true
    }
}

/// FinishOneBuffById 31AF734.
#[derive(Debug)]
struct FinishOneBuffById {
    target: ActionTargetType,
    key: BuffKey,
    /// `_checkBuffFinished`: it passes over one that has ended.
    skips: bool,
}

pub(in crate::parts) fn finish_one(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let key = BuffKey::read(node, "_buffKey", "_loadFromBlackboard");
    let skips = node.bool("_checkBuffFinished")?;
    Ok(Box::new(FinishOneBuffById {
        target: target?,
        key: key?,
        skips,
    }))
}

impl ActionNode for FinishOneBuffById {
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
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        if let Some(key) = self.key.get(battle, board) {
            battle.remove_one_buff(target, &key, self.skips);
        }
        true
    }
}

/// FinishBuffsByIdByBuffSource 31B0950.
#[derive(Debug)]
struct FinishBuffsByIdByBuffSource {
    host: bool,
    target: ActionTargetType,
    key: Option<String>,
    source: ActionTargetType,
    /// `_alsoClearNullSource`: also those whose source is gone.
    orphans: bool,
    /// `_alsoClearWhenSourceIsNull`: with its own source gone it still takes the ones without any.
    alone: bool,
}

pub(in crate::parts) fn finish_buffs_by_source(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (key, aim) = (optional_key(node, "_buffKey"), target(node, "_targetType"));
    let source = target(node, "_sourceType");
    let (orphans, alone) = (
        node.bool("_alsoClearNullSource"),
        node.bool("_alsoClearWhenSourceIsNull"),
    );
    let host = node.bool("_useSourceHost")?;
    Ok(Box::new(FinishBuffsByIdByBuffSource {
        host,
        target: aim?,
        key: key?,
        source: source?,
        orphans: orphans?,
        alone: alone?,
    }))
}

impl ActionNode for FinishBuffsByIdByBuffSource {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It never fails.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let source = battle.action_target(snapshot, self.source);
        let source = if self.host {
            source.and_then(|id| battle.host_of(id))
        } else {
            source
        };
        if let Some(target) = target.filter(|_| self.alone || source.is_some()) {
            battle.remove_buffs_of(target, source, self.key.as_deref(), self.orphans);
        }
        true
    }
}

/// FinishDerivedBuffById 31B0DF0.
#[derive(Debug)]
struct FinishDerivedBuffById {
    key: Option<String>,
    /// `_decCntIfStack`: each only loses one of its stack.
    unstacks: bool,
    /// `_updateOverrideMap`: the next one of a group acts at once.
    updates: bool,
}

pub(in crate::parts) fn finish_derived_by_id(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (key, unstacks) = (optional_key(node, "_buffKey"), node.bool("_decCntIfStack"));
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishDerivedBuffById {
        key: key?,
        unstacks: unstacks?,
        updates,
    }))
}

impl ActionNode for FinishDerivedBuffById {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(own) = snapshot.buff else {
            return false;
        };
        if let Some(key) = &self.key {
            battle.finish_derived(own, key, self.unstacks, self.updates);
        }
        true
    }
}

/// FinishAllStatusResistableBuffs 31C376C.
#[derive(Debug)]
struct FinishAllStatusResistableBuffs(ActionTargetType);

pub(in crate::parts) fn finish_resistable(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType")?;
    Ok(Box::new(FinishAllStatusResistableBuffs(target)))
}

impl ActionNode for FinishAllStatusResistableBuffs {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It never fails.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        if let Some(target) = battle.action_target(snapshot, self.0) {
            battle.remove_resistable_buffs(target);
        }
        true
    }
}

/// FinishAllBuffsWithCertainAbnormalFlag 31C3948.
#[derive(Debug)]
struct FinishAllBuffsWithCertainAbnormalFlag {
    target: ActionTargetType,
    flag: Flag,
}

pub(in crate::parts) fn finish_flagged(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let flag = flag(node)?;
    Ok(Box::new(FinishAllBuffsWithCertainAbnormalFlag {
        target: target?,
        flag,
    }))
}

impl ActionNode for FinishAllBuffsWithCertainAbnormalFlag {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It never fails.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        if let Some(target) = battle.action_target(snapshot, self.target) {
            battle.remove_flagged_buffs(target, self.flag);
        }
        true
    }
}

/// FinishAllBuffsWithCertainAbnormalCombo 31C3B34 with the bit of its combination. E_NUM does nothing there
/// (31C3C0C), and nobody has it.
#[derive(Debug)]
struct FinishAllBuffsWithCertainAbnormalCombo {
    target: ActionTargetType,
    combo: u64,
}

pub(in crate::parts) fn finish_combined(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let combo = super::buff::combo_bit(node)?;
    Ok(Box::new(FinishAllBuffsWithCertainAbnormalCombo {
        target: target?,
        combo,
    }))
}

impl ActionNode for FinishAllBuffsWithCertainAbnormalCombo {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It never fails.
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        if let Some(target) = battle.action_target(snapshot, self.target) {
            battle.remove_combo_buffs(target, self.combo);
        }
        true
    }
}

/// FinishHostBuffsById 31AFE1C; Character::FetchHost 2B6171C.
#[derive(Debug)]
struct FinishHostBuffsById {
    target: ActionTargetType,
    key: BuffKey,
    dec_cnt_if_stack: bool,
    update_override_map: bool,
}

pub(in crate::parts) fn finish_host_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let key = BuffKey::read(node, "_buffKey", "_loadFromBlackboard");
    let dec = node.bool("_decCntIfStack");
    let update = node.bool("_updateOverrideMap");
    Ok(Box::new(FinishHostBuffsById {
        target: target?,
        key: key?,
        dec_cnt_if_stack: dec?,
        update_override_map: update?,
    }))
}

impl ActionNode for FinishHostBuffsById {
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
        let Some(token) = battle
            .action_target(snapshot, self.target)
            .filter(|&id| battle.is_character(id) && battle.character_data(id).is_token())
        else {
            return false;
        };
        let key = self.key.get(battle, board);
        let Some(host) = battle.fetch_host(token) else {
            return true;
        };
        if let Some(key) = key {
            if self.dec_cnt_if_stack {
                battle.unstack_buffs(host, &key, None, (1, self.update_override_map));
            } else {
                battle.remove_buffs(host, &key, None);
            }
        }
        true
    }
}
