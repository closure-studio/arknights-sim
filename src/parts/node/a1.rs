//! Package a1 action nodes.
use super::{Site, optional_key, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, By,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result, Unused};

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

#[cfg(test)]
mod tests {
    use super::super::{BuffTable, Field, Log, Templates, User};
    use crate::engine::{
        Blackboard, BlackboardValue as V, Buff, By,
        action::{ActionList, BUFF},
        edited_neighbours,
    };
    use crate::parts::NODES;
    use crate::read::Table;
    use crate::stage::prefab::shipped::{LEVEL_INPUTS, pick};
    use serde_json::Value as Json;
    use std::{collections::BTreeMap, path::Path, sync::LazyLock};

    const FILE: &str = "data/battle/buff_template_data.json";

    fn row(key: &str, name: &str) -> Json {
        static TABLE: LazyLock<Table> = LazyLock::new(|| Table::new(FILE.into()));
        let raw = Log::load(|log| TABLE.get(log, key)).unwrap().unwrap();
        pick(&raw, name)
            .unwrap_or_else(|| panic!("{name} in {key}"))
            .clone()
    }

    fn load(nodes: &[Json]) -> ActionList {
        let file = Path::new(FILE);
        let root = Path::new("data");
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
}
