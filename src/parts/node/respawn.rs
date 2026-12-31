//! RespawnCharacter (33442C4). Its check is not the eventual free spawn.
use super::{Site, buff::new_buff, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue, Fp, InstanceId, Spawn, SpawnResult,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::{AbilityBuff, BuffData};
use crate::read::{Fields, Object, Result, Unused};
use crate::stage::GridPosition;
use std::sync::Arc;

#[derive(Debug)]
struct Respawn {
    target: Target,
    row: String,
    col: String,
    shared: bool,
    same: bool,
    load_dir: bool,
    ignore_type: bool,
    ignore_advanced: bool,
    in_place: bool,
    force_place: bool,
    external: bool,
    force: bool,
    record: bool,
    add: bool,
    placed: Option<String>,
    key: Option<String>,
    progress: Option<String>,
    clear: Vec<String>,
    buff: Option<(Target, Arc<BuffData>)>,
}
pub(in crate::parts) fn read(
    v: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let aim = target(v, "_targetType")?;
    let mut check = v.get("_buildCheckParam")?.object()?;
    let ignore_type = check.bool("ignoreBuildableType")?;
    check.close();
    let progress = if v.bool("_assignSkillProgress")? {
        optional_key(v, "_skillProgressBBKey")?
    } else {
        v.ignore(Unused::Native, &["_skillProgressBBKey"]);
        None
    };
    let buff = if v.bool("_addBuffToRespawnedCharacter")? {
        let source = target(v, "_buffSourceType")?;
        let data = v.get("_buff")?.object()?;
        Some((source, new_buff(v, data, aim, site)?))
    } else {
        v.ignore(Unused::Native, &["_buff", "_buffSourceType"]);
        None
    };
    Ok(Box::new(Respawn {
        target: aim,
        row: v.string("_rowKey")?.into(),
        col: v.string("_colKey")?.into(),
        shared: v.bool("_loadPosFromSharedBlackboard")?,
        same: v.bool("_respawnInSameTile")?,
        load_dir: v.bool("_loadDirectionFromBB")?,
        ignore_type,
        ignore_advanced: v.bool("_ignoreAdvancedBuildableMask")?,
        in_place: v.bool("_canRespawnInPlace")?,
        force_place: v.bool("_forceRespawnInPlace")?,
        external: v.bool("_useExternalRespawn")?,
        force: v.bool("_forceSpawn")?,
        record: v.bool("_recordRespawnToSharedData")?,
        add: v.bool("_addSharedBlackboardValueIfExists")?,
        placed: optional_key(v, "_respawnInPlaceBBKey")?,
        key: optional_key(v, "_respawnBBKey")?,
        progress,
        clear: v.words("_respawnBlackboardKeys")?,
        buff,
    }))
}
#[test]
fn external_respawn_restores_the_fraction_on_the_rebuilt_unit() {
    use crate::engine::action::{ActionList, BUFF};
    let (mut b, id, _) = crate::engine::edited_neighbours(|_| {});
    let c = b.card_of(id).unwrap();
    let uid = b.instance_uid(id);
    let hp = b.unit(id).max_hp() / Fp::from(2);
    b.unit_mut(id).hp = hp;
    let mut snapshot = b.snapshot();
    snapshot.target = Some(id);
    let respawn = Respawn {
        target: Target::Target,
        row: "row".into(),
        col: "col".into(),
        shared: false,
        same: true,
        load_dir: false,
        ignore_type: false,
        ignore_advanced: false,
        in_place: true,
        force_place: true,
        external: true,
        force: true,
        record: false,
        add: false,
        placed: None,
        key: None,
        progress: None,
        clear: vec![],
        buff: None,
    };
    let list = ActionList::new(vec![Box::new(respawn)]);
    assert!(list.node(0).execute(&mut b, None, BUFF, &mut snapshot));
    let rebuilt = b
        .operators()
        .map(|(id, _)| id)
        .find(|&id| b.card_of(id) == Some(c))
        .unwrap();
    assert_ne!(b.instance_uid(rebuilt), uid);
    assert_eq!(b.unit(rebuilt).hp, hp);
}

/// Character.CheckRespawnSelfBuildable 2B60E58. It has a card, or it could not respawn either.
pub(in crate::parts) fn buildable(
    b: &mut BattleController,
    id: InstanceId,
    at: GridPosition,
    direction: u8,
    ignore_type: bool,
    ignore_advanced: bool,
) -> bool {
    let Some(c) = b.card_of(id) else {
        return false;
    };
    // 2B60F70: a card refreshes the supplemental masks before even a failed placement.
    let q = &b.card(c).condition;
    let bits = (q.buildable, q.advanced);
    let live = &mut b.character_mut(id).build_condition;
    (live.buildable, live.advanced) = bits;
    let spawn = Spawn {
        ignore_advanced,
        ..Spawn::default()
    };
    b.check_facing(c, at, direction, spawn, ignore_type)
}

impl ActionNode for Respawn {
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
        let Some(id) = b
            .action_target(s, self.target)
            .filter(|&id| b.is_character(id) && b.alive(id))
        else {
            return false;
        };
        if b.card_of(id).is_none() {
            return false;
        }
        if self.row.is_empty() || self.col.is_empty() {
            return false;
        }
        let at = b.character(id).tile;
        let destination = if self.same {
            at
        } else {
            let data = if self.shared {
                &*b.shared_data(id)
            } else {
                b.board(board)
            };
            let (Some(row), Some(col)) = (data.int(&self.row), data.int(&self.col)) else {
                return false;
            };
            GridPosition { row, col }
        };
        let dir = b.unit(id).direction;
        let in_place = !buildable(
            b,
            id,
            destination,
            dir,
            self.ignore_type,
            self.ignore_advanced,
        );
        if in_place && (!self.in_place || !self.force_place && at != destination) {
            return false;
        }
        let destination = if in_place { at } else { destination };
        let dir = if self.load_dir {
            let n = b.board(board).int("direction").unwrap_or(1);
            if !(0..4).contains(&n) {
                return false;
            }
            n as u8
        } else {
            dir
        };
        if self.record {
            for key in [self.placed.as_ref().filter(|_| in_place), self.key.as_ref()]
                .into_iter()
                .flatten()
            {
                let shared = b.shared_data(id);
                let value = if self.add {
                    shared.int(key).unwrap_or(1) + 1
                } else {
                    1
                };
                shared.put(key, BlackboardValue::Number(value as f32));
            }
            if let Some(key) = self.progress.as_ref().filter(|_| b.has_skill(id)) {
                let done = Fp::from(1) - b.skill_progress(id);
                b.shared_data(id)
                    .put(key, BlackboardValue::Number(done.as_float()));
            }
        }
        let extra = self.buff.as_ref().map(|(from, data)| {
            (
                b.action_target(s, *from),
                AbilityBuff {
                    data: data.clone(),
                    board: b.board(board).clone().into(),
                },
            )
        });
        let ratios = |b: &BattleController, id| {
            let u = b.unit(id);
            let sp = if u.sp.max > 0 {
                u.sp.value() / Fp::from(u.sp.max)
            } else {
                Fp::default()
            };
            (u.hp / u.max_hp(), sp)
        };
        let saved = self.external.then(|| ratios(b, id));
        let result = b.move_like_respawn(id, destination, dir, self.external, self.force);
        if let SpawnResult::Succeeded(rebuilt) = result {
            if self.external && rebuilt.is_none() {
                for key in &self.clear {
                    b.shared_data(id).remove(key);
                }
                return false;
            }
            // _DealWithRespawn 3344C00: two self modifiers, not direct writes.
            if let Some(((hp, sp), id)) = saved.zip(rebuilt) {
                use crate::engine::{Modifier, ObjectPtr};
                let ptr = ObjectPtr::new(b, id);
                let mut m = Modifier::hp((hp - ratios(b, id).0) * b.unit(id).max_hp(), ptr);
                m.flags |= Modifier::SKIP_MODIFIER_EVENT;
                b.apply_modifier(id, &mut m, false);
                let mut m = Modifier::sp(
                    (sp - ratios(b, id).1) * Fp::from(b.unit(id).sp.max),
                    Some(ptr),
                    ptr,
                );
                m.flags |= Modifier::SKIP_MODIFIER_EVENT;
                b.apply_modifier(id, &mut m, false);
            }
            if let Some((id, (source, given))) = rebuilt.zip(extra) {
                b.new_buff(id, source, &given, None);
            }
            return true;
        }
        for key in &self.clear {
            b.shared_data(id).remove(key);
        }
        false
    }
}
