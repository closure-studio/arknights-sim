use super::{Part, Site, optional_key, target};
use crate::engine::{
    BattleController, Direct,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Snapshot},
};
use crate::entity::{AbilityPtr, BuffData};
use crate::parts::{effect::Index, target::options::MOTIONS};
use crate::read::{Fields, Object, Rule::Data, Unused};
use crate::stage::Member;
use std::sync::Arc;

#[derive(Debug)]
struct Spawn {
    source: ActionTargetType,
    target: ActionTargetType,
    member: Option<Member>,
    range: String,
    random: bool,
    count: i32,
    check: bool,
    force: bool,
    mask: u8,
    effect: Option<(Arc<Index>, String, bool)>,
    buffs: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Part {
    let member = crate::parts::unit::token(o, "favorPoint")?;
    if let Some(m) = &member {
        site.t.instances.push((m.clone(), site.user.file.into()));
    }
    let mask = if o.bool("_checkPassableMask")? {
        o.mask("_passableMask", MOTIONS)? as u8
    } else {
        o.ignore(Unused::Native, &["_passableMask"]);
        0
    };
    // GatherEffects 3370D8C: a literal tile key follows CreateTileEffect routing.
    let effect = if let Some(key) = optional_key(o, "_tileEffect")? {
        let prefabs = site.t.prefabs;
        let index = prefabs
            .unit_effects()
            .filter(|i| {
                if prefabs.effects.is_some() {
                    i.knows(&key)
                } else {
                    prefabs.visual_action(&key)
                }
            })
            .ok_or_else(|| {
                o.reject(
                    "_tileEffect",
                    Data("require a verified tile effect in effects/index.json"),
                )
            })?;
        Some((index.clone(), key, o.bool("_tileHoldEffect")?))
    } else {
        o.ignore(Unused::Native, &["_tileHoldEffect"]);
        None
    };
    // GatherBuffs 3370CB8.
    let mut buffs = Vec::new();
    let rows = o.get("_buffToToken")?;
    if !rows.value.is_null() {
        for row in rows.items()? {
            buffs.push(super::super::buff::new_buff(o, row.object()?, None, site)?);
        }
    }
    Ok(Box::new(Spawn {
        source: target(o, "_sourceType")?,
        target: target(o, "_targetType")?,
        member,
        range: optional_key(o, "_rangeId")?.unwrap_or_default(),
        random: o.bool("_spawnOnRandomTiles")?,
        count: o.int("_spawnCnt")?,
        check: o.bool("_checkBuildableType")?,
        force: o.bool("_force")?,
        mask,
        effect,
        buffs,
    }))
}

impl ActionNode for Spawn {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // Execute 33704BC: shuffle the entire on-map list before testing any placement.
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
        let Some(target) = b.action_target(s, self.target) else {
            return false;
        };
        let Some(member) = &self.member else {
            return false;
        };
        let bb = b.board(board);
        let range = bb.text("range_id").unwrap_or(&self.range);
        let count = bb.int("cnt").unwrap_or(self.count);
        let mut tiles =
            super::super::envs::box_of(b, (b.grid(target), b.unit(source).direction), range);
        if self.random {
            let len = tiles.len();
            b.random_imp().shuffle(&mut tiles, len);
        }
        let index = b
            .running_game()
            .run
            .squad
            .iter()
            .rposition(|d| d.member == *member)
            .expect("a run loads the token of the spawn node");
        let mut spawned = 0;
        for at in tiles {
            if !self.force && b.bottom(at).is_some() || self.mask & !b.tile(at).passable != 0 {
                continue;
            }
            // 3370950: LEFT, source allegiance and player, no preprocessing.
            let owner = b.unit(source);
            let options = Direct {
                force: self.force,
                check_build: self.check,
                skip_preprocess: true,
                allegiance: Some(owner.side),
                ..Default::default()
            };
            let Some(id) = b.create_runtime_instance(index, at, 3, owner.player_side, options)
            else {
                continue;
            };
            if let Some((index, key, hold)) = &self.effect {
                if let Some(effect) = index.create(b, key, Some(source), None, false) {
                    if *hold {
                        b.hold_tile_effect(at, key.clone(), effect);
                    }
                }
            }
            if !self.buffs.is_empty() {
                let copy = b.board(board).clone();
                let ability = s.ability.as_ref().map(|a| AbilityPtr::new(b, a));
                for data in &self.buffs {
                    b.create_buff(
                        (id, Some(source)),
                        data,
                        data.join(&copy),
                        ability.as_ref(),
                        None,
                    );
                }
            }
            if self.random {
                spawned += 1;
                if spawned >= count {
                    break;
                }
            }
        }
        true
    }
}
