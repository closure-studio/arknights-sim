//! What the prefab of a tile says of it.
use super::common::short;
use super::*;
use crate::engine::OptionsData;
use crate::parts::tile::{
    BEHAVIOURS, TileClass,
    ice::{CORNER, Ice},
    trigger::{BUTTON, CAST},
};
#[cfg(test)]
mod tiles_r4;
mod trigger;
#[cfg(test)]
mod w2_r3;
use crate::read::Rule::Levels;

pub(crate) struct Definition {
    pub key: Arc<str>,
    pub forced_collider: bool,
    pub class: Arc<dyn TileClass>,
    pub behaviours: Arc<[Arc<dyn TileClass>]>,
    pub inject: bool,
    pub grants: Option<Grants>,
}
pub(crate) struct Grants {
    pub options: Arc<OptionsData>,
    pub side: Option<BattleSide>,
    pub clear: bool,
    pub mode: usize,
    pub groups: Vec<Vec<Request>>,
    pub enemy_switch: bool,
}
fn grants(f: &Faults<'_>, base: &Component<'_>) -> Checked<Grants> {
    let mut row = Raw(f, &base.data);
    let mut options = None;
    row.below("_targetOptions", &mut |fields| {
        options = Some(crate::parts::target::options::target_options(fields)?);
        Ok(())
    })?;
    // BuffTile.Init 29868B0 passes a SideType, not a SideTypeIndex.
    let side = match row.whole("_sourceSide")? {
        0 => None,
        mask => Some(BattleSide::from_mask(mask).ok_or_else(|| {
            f.reject(
                "_sourceSide",
                Data("require NONE or one side bit (1, 2, 4)"),
            )
        })?),
    };
    let clear = row.truth("_clearBuffsWhenLeft")?;
    let mut groups = vec![talent::buffs(f, base, "_buffs", talent::anywhere)?];
    let mode = 0;
    let mut enemy_switch = false;
    if base.data.declares("_dynamicBuffs") {
        row.ignore(Unused::Native, &["_modeIndex"]);
        row.each("_dynamicBuffs", &mut |m| {
            let mut list = vec![];
            m.each("buffs", &mut |v| {
                list.push(crate::parts::buff::request(v, talent::anywhere)?);
                Ok(())
            })?;
            m.ignore(Unused::Battle, &["effects"]);
            groups.push(list);
            Ok(())
        })?;
        if mode >= groups.len() - 1 {
            return Err(f.reject("_modeIndex", Data("require an existing dynamic mode")));
        }
        enemy_switch = row.truth("_applyToEnemyWhenSwitchMode")?;
        row.ignore(
            Unused::Battle,
            &[
                "_dontClearEffectOnCharacterEnter",
                "_updateEffectOnCharacterLeave",
            ],
        );
        if base.name != crate::parts::tile::EXTRA {
            base.data.flags(
                f,
                Levels,
                &[("_isObstacleLike", 0), ("_pathCostCategory", 0)],
            );
        }
    }
    if base.name == "ReedTile" && groups.len() != 4 {
        return Err(f.reject("_dynamicBuffs", Data("require three reed modes")));
    }
    Ok(Grants {
        options: Arc::new(options.unwrap()),
        side,
        clear,
        mode,
        groups,
        enemy_switch,
    })
}
pub(super) fn read(key: &str, h: &Hierarchy<'_>) -> Judged<Definition> {
    Faults::read(|f| {
        let invalid = || f.reject("", Levels("require a single known tile with zero heights"));
        let mut bases = h
            .components
            .values()
            .filter(|c| matches!(c.kind, Kind::Tile { .. }));
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or_else(invalid)?;
        let Kind::Tile {
            class,
            key: k,
            height: 0,
            offset: 0,
            forced_collider,
        } = &base.kind
        else {
            return Err(invalid());
        };
        let own = &f.below(&format!(" {}.", short(base.name)));
        let extra = trigger::range(own, h, base)?;
        // 299129C reads the referenced child transform, not its name or the tile key.
        let orbit = if base.name == CORNER {
            let key = "_orbitCenter";
            let c = ability::reference(own, h, &base.data, key)?
                .and_then(|i| h.components.get(&i))
                .filter(|c| c.name == "Transform" && h.nodes[c.owner].parent == Some(base.owner))
                .ok_or_else(|| own.reject(key, Levels("require a child Transform of the tile")))?;
            Some(c.owner)
        } else {
            None
        };
        if base.name != "ReedTile"
            && h.nodes.iter().enumerate().any(|(i, node)| {
                i != base.owner
                    && Some(i) != extra.as_ref().map(|(owner, _)| *owner)
                    && ((node.name != "EffectHolder" && Some(i) != orbit)
                        || h.components
                            .values()
                            .any(|c| c.owner == i && c.name != "Transform"))
            })
        {
            return Err(invalid());
        }
        let mut behaviours = vec![];
        let mut has_timer = false;
        let mut range = None;
        if base.name == "ReedTile" {
            range = Some(
                base.data
                    .get("_reedRange")
                    .and_then(|v| v.pointer())
                    .map_err(|_| own.reject("_reedRange", Data("require a local reed range")))?
                    .1,
            );
        }
        for c in h
            .components
            .values()
            .filter(|c| c.name != "Transform" && c.id != base.id)
        {
            if let Some((owner, data)) = &extra {
                if *owner == c.owner
                    && (c.id == data.path.id
                        || matches!(c.name, "CircleCollider2D" | "BoxCollider2D"))
                {
                    continue;
                }
                // The root trigger collider is not part of the child PhysicsRange (2989D78).
                if c.owner == base.owner && c.name == "CircleCollider2D" && base.name == CAST {
                    continue;
                }
            }
            if Some(c.id) == range
                && c.name == "Torappu.Battle.ConstBoxRange"
                && c.data
                    .get("_rangeId")
                    .and_then(|v| v.field.string())
                    .is_ok_and(|s| s == "x-5")
            {
                c.data.flags(
                    own,
                    Levels,
                    &[("_useBlackboardRangeId", 0), ("_extendable", 0)],
                );
                c.data.close(own);
                continue;
            }
            if range.is_some() && c.name == "Torappu.Battle.RunActionsForTile" {
                // The exported reed reports its final mode. Do not mask other actions in the same list.
                for name in ["_actionsOnGameStart", "_actionsOnGameOver"] {
                    let bad = || own.reject(name, Levels("require only tile logging actions"));
                    let slot = c.data.get(name).map_err(|_| bad())?;
                    let body = slot.field.value[0].as_str().ok_or_else(bad)?;
                    let actions: Option<Vec<Value>> =
                        serde_json::from_str(body).map_err(|_| bad())?;
                    if actions.iter().flatten().any(|a| {
                        a["$type"] != "Torappu.Battle.Action.Nodes+LogExtraBattleInfoForTile"
                    }) {
                        return Err(bad());
                    }
                }
                c.data.close(own);
                continue;
            }
            if let Some(read) = crate::parts::find(BEHAVIOURS, c.name) {
                let part = &f.below(&format!(" {}.", short(c.name)));
                let mut row = Raw(part, &c.data);
                let behaviour = if c.name == crate::parts::tile::trigger::UNIFORM {
                    if has_timer {
                        return Err(
                            part.reject("_defaultInterval", Levels("require one timer per tile"))
                        );
                    }
                    has_timer = true;
                    crate::parts::tile::trigger::uniform(&mut row, || trigger::effects(part, c))?
                } else {
                    read(&mut row)?
                };
                behaviours.push(behaviour);
                c.data.close(part);
                continue;
            }
            return Err(own.reject(c.name, Levels("require a registered tile behaviour")));
        }
        base.data.flags(own, Levels, &[("_mapLayer", 0)]);
        let inject = Raw(own, &base.data).truth("_injectEnvDmgFlagToBlackboard")?;
        let (class, grants) = match base.name {
            CAST => (trigger::cast(own, base, extra.unwrap().1)?, None),
            BUTTON => trigger::button(own, base)?,
            _ => {
                let grants = base
                    .data
                    .declares("_targetOptions")
                    .then(|| grants(own, base))
                    .transpose()?;
                let class: Arc<dyn TileClass> = if let Some(child) = orbit {
                    let (frame, _) = h.frame(child, base.owner, |_| None);
                    Arc::new(Ice(Some(frame.origin)))
                } else {
                    class(&mut Raw(own, &base.data))?
                };
                (class, grants)
            }
        };
        base.data.close(own);
        Ok(Definition {
            key: if k.is_empty() { key } else { k }.into(),
            forced_collider: *forced_collider != 0,
            class,
            behaviours: behaviours.into(),
            inject,
            grants,
        })
    })
}

#[test]
fn w2_r3_dhsbr_adds_extra_pollution_over_time_only_with_the_manager() {
    use crate::engine::{Blackboard, BlackboardValue as V, Buff, action::BUFF, edited_neighbours};
    use crate::parts::env::{Env, pollute::POLLUTED};
    use crate::read::Log;
    let mut p = PrefabData::open(Path::new("prefab_data")).unwrap();
    let kind = AssetKind::EnvSystem;
    p.scripts(&Log::default(), kind, POLLUTED).unwrap();
    let row = p.records.get_mut(&kind).unwrap().get_mut(POLLUTED).unwrap();
    let Part::Scripts(scripts) = &mut row.loaded.get_mut().unwrap().as_mut().unwrap().part else {
        unreachable!()
    };
    // Test the manager without the unrelated per-unit buff executor.
    scripts.retain(|c| c.name != "EnvActionToUnit");
    let data = crate::stage::GameData::open(Path::new("data")).unwrap();
    let env = Log::load(|log| {
        Env::read(
            (&data, &p, &mut Default::default()),
            log,
            POLLUTED,
            Blackboard::default(),
        )
    })
    .unwrap();
    let mut lists = vec![];
    let (mut b, id, _) = edited_neighbours(|run| {
        lists = shipped::scheduler_nodes(
            &[("Act31SideDeathPolluteTile", "enemy_dhsbr_passive[to_block]")],
            run,
        );
        Arc::make_mut(&mut run.stage.effects)
            .env
            .push(Arc::new(env));
    });
    let mut s = b.snapshot();
    s.buff = b
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "death".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    let mut bb = Blackboard::default();
    bb.put("extra_value", V::Number(2.));
    let board = b.boards.insert(bb);
    let at = b.root_tile(id).unwrap();
    let mut absent = b.clone();
    absent.remove_env(POLLUTED);
    assert!(!absent.run_actions(&lists[0], Some(&board), BUFF, &mut s));
    assert!(b.run_actions(&lists[0], Some(&board), BUFF, &mut s));
    for value in [0, 1, 2, 2] {
        assert_eq!(b.water_value(at, true), Some(value));
        for _ in 0..7 {
            b.on_tick(|_, _| {});
        }
    }
}

#[test]
fn buff_tile_source_accepts_only_none_or_a_single_side_bit() {
    for mask in [-1, 0, 1, 2, 3, 4, 5, 6, 7, 8] {
        super::shipped::Shipped::sample(
            "tile/tile_healing",
            &[("_sourceSide", mask.into())],
            |_, _, h| match read("tile_healing", h) {
                Ok(_) => assert!(matches!(mask, 0 | 1 | 2 | 4), "{mask}"),
                Err(errors) => {
                    assert!(!matches!(mask, 0 | 1 | 2 | 4), "{mask}: {errors:?}");
                    assert!(
                        errors
                            .iter()
                            .any(|(field, _)| field.ends_with("_sourceSide"))
                    );
                }
            },
        );
    }
}
