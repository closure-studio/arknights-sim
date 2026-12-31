use super::{Site, one_of, target};
use crate::engine::{
    BattleController,
    BlackboardValue::{self, Number},
    Reason,
    action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Object, Result, Rule::Data, Unused, every};
use crate::stage::{GridPosition as Grid, level::grid};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    Projectile(String, String, bool),
    Reach(Target, String, String, bool),
    Clear(Target),
    Overlap(Target, bool, Tiles),
    Scale(Target, String, String),
    Replace(Target, Vec<i32>, crate::entity::DamageType),
    Profession(Target, Vec<String>),
    Direction(Target, Target, i32, bool),
    /// The key, and whether the board of the main ability of the skill takes the range.
    SkillRange(Target, String, bool),
    DefaultRange(Target),
    CacheMode(Target, Option<Vec<i32>>, String),
    UpdateRange,
}

#[derive(Debug)]
enum Tiles {
    Offsets(Vec<Grid>),
    Root,
    ExceptRoot,
    None,
}

/// The projectile of the snapshot, or with `managed` the first that its source looks after, if there is any.
pub(super) fn shot_of(
    b: &mut BattleController,
    s: &Snapshot,
    managed: bool,
) -> Option<crate::engine::InstanceId> {
    let source = s.source.filter(|_| managed);
    match source.and_then(|id| b.managed_shots(id).first().copied()) {
        Some(ptr) => ptr.lock(b),
        None => s.projectile,
    }
}

pub(in crate::parts) fn projectile(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Projectile(
        o.string("_rowKey")?.into(),
        o.string("_colKey")?.into(),
        o.bool("_useSourceManagedProjectile")?,
    )))
}

pub(in crate::parts) fn reach(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Reach(
        target(o, "_targetEnemyType")?,
        o.string("_rowKey")?.into(),
        o.string("_colKey")?.into(),
        o.bool("_avoidObstacleLike")?,
    )))
}

pub(in crate::parts) fn clear(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Clear(target(o, "_targetType")?)))
}

pub(in crate::parts) fn overlap(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let tiles = if o.bool("_useOffset")? {
        o.ignore(
            crate::read::Unused::Native,
            &["_onlyRootTile", "_allTilesExceptRootTile"],
        );
        Tiles::Offsets(every(o.get("_offsets")?.indexed()?.map(grid))?)
    } else {
        o.ignore(crate::read::Unused::Native, &["_offsets"]);
        if o.bool("_onlyRootTile")? {
            o.ignore(crate::read::Unused::Native, &["_allTilesExceptRootTile"]);
            Tiles::Root
        } else if o.bool("_allTilesExceptRootTile")? {
            Tiles::ExceptRoot
        } else {
            Tiles::None
        }
    };
    Ok(Box::new(Action::Overlap(
        target(o, "_sourceType")?,
        o.bool("_isEnable")?,
        tiles,
    )))
}

pub(in crate::parts) fn scale(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Scale(
        target(o, "_targetType")?,
        o.string("_abilityName")?.into(),
        o.string("_epDamageRatioKey")?.into(),
    )))
}

pub(in crate::parts) fn replace(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Replace(
        target(o, "_targetType")?,
        every(o.get("_modes")?.indexed()?.map(|m| m.int()))?,
        super::impact::damage_type(o)?,
    )))
}

pub(in crate::parts) fn profession(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    use crate::read::{Field, Rule::Data};
    let kind = super::one_of(
        o,
        "_targetAttackType",
        &[("NONE", 0), ("PHYSICAL", 1), ("MAGICAL", 2), ("HEAL", 3)],
        Data("require a SubProfessionAttackType"),
    )?;
    let file = &site.t.constants;
    let log = site.user.log;
    let table = log.json(file)?;
    let mut keys = vec![];
    for (key, value) in Field::root(log, file, &table)
        .object()?
        .get("subProfessionDamageTypePairs")?
        .members()?
    {
        let n = value.int()?;
        value.require(
            (0..=3).contains(&n),
            Data("require a SubProfessionAttackType"),
        )?;
        if n == kind && !key.is_empty() {
            keys.push(key.to_owned());
        }
    }
    Ok(Box::new(Action::Profession(
        target(o, "_targetType")?,
        keys,
    )))
}

pub(in crate::parts) fn direction(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Direction(
        target(o, "_sourceType")?,
        target(o, "_targetType")?,
        super::spatial::cardinal(o, true)?,
        o.bool("_checkTargetIsFromDirection")?,
    )))
}

/// AssignCharacterSkillRangeToBlackboard.Execute 3365AC4.
pub(in crate::parts) fn skill_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // 3365CB4 has two more destinations, which no shipped node names.
    let ability = one_of(
        o,
        "_assignTarget",
        &[("BLACKBOARD", false), ("SKILL_ABILITY_BLACKBOARD", true)],
        Data("require BLACKBOARD or SKILL_ABILITY_BLACKBOARD"),
    )?;
    o.ignore(Unused::Native, &["_abilityName"]);
    Ok(Box::new(Action::SkillRange(
        target(o, "_targetType")?,
        o.string("_blackboardKey")?.into(),
        ability,
    )))
}

/// AssignDefaultRangeIdIntoBlackboard.Execute 319C37C.
pub(in crate::parts) fn default_range(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::DefaultRange(target(o, "_targetType")?)))
}

/// CacheAndCheckUnitMode.Execute 32EF908.
pub(in crate::parts) fn cache_mode(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let modes = o.get("_currentModes")?;
    let modes = if modes.value.is_null() {
        None
    } else {
        Some(every(modes.items()?.map(|mode| mode.int()))?)
    };
    Ok(Box::new(Action::CacheMode(
        target(o, "_targetType")?,
        modes,
        o.string("_loadCurModeBbKey")?.into(),
    )))
}

/// ForceUpdateRange.Execute 3357DD4.
pub(in crate::parts) fn update_range(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::UpdateRange))
}

/// Blackboard.Assign 435129C sets the number of the entry to zero, and 4351CA0 reads one without text as that.
fn text(value: Option<&str>) -> BlackboardValue {
    match value {
        Some(text) if !text.is_empty() => BlackboardValue::String(text.into()),
        _ => Number(0.),
    }
}

impl ActionNode for Action {
    fn allowed_source(&self) -> SourceType {
        match self {
            // 32EF904.
            Self::CacheMode(..) => BUFF,
            _ => ALL,
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::SkillRange(who, key, ability) => {
                // 3365BF8.
                let Some(id) = b.operator(s, *who) else {
                    return false;
                };
                // 3365C3C: without a skill nothing is written, which is no failure.
                if !b.has_skill(id) {
                    return true;
                }
                let own = if *ability {
                    // 3365DE0.
                    if b.unit(id).combat.strike.is_none() {
                        return false;
                    }
                    Some(b.ability(&b.main_skill(id)).board.clone())
                } else {
                    None
                };
                let value = text(b.skill(id).ranges.skill.as_deref());
                b.write(own.as_ref().or(board), key, value);
            }
            Self::DefaultRange(who) => {
                // 319C4BC.
                let Some(id) = b.operator(s, *who) else {
                    return false;
                };
                let value = text(b.character_data(id).base_range.as_deref());
                b.write(board, "range_id", value);
            }
            Self::CacheMode(who, modes, key) => {
                // 32EFA48, 32EFA50: neither writes. What the board held is read and not used (32EFA6C).
                let (Some(id), Some(modes)) = (b.action_target(s, *who), modes) else {
                    return false;
                };
                let mode = b.unit(id).mode_index() as i32;
                b.write(board, key, Number(mode as f32));
                return modes.contains(&mode);
            }
            Self::UpdateRange => {
                // 3357E78, 3357EB4, 3357F24, 335801C. A selector without a range or of another class has none here.
                let range = super::unit::parent_ability(b, s)
                    .and_then(|a| b.ability_selector(&a))
                    .and_then(|selector| b.selector(&selector).range.clone());
                let Some(range) = range else {
                    return false;
                };
                b.update_range_options(
                    &range,
                    &crate::engine::RangeOptions {
                        id: None,
                        radius: 0.,
                    },
                );
            }
            // 32E4CB4 / 32E4E3C / 32E4E88–32E4F50
            Self::Direction(from, to, default, swap) => {
                let (Some(a), Some(c)) = (b.action_target(s, *from), b.action_target(s, *to))
                else {
                    return false;
                };
                let (a, c) = if *swap {
                    (b.grid(c), b.grid(a))
                } else {
                    (b.grid(a), b.grid(c))
                };
                return match b.board(board).int("direction").unwrap_or(*default) {
                    0 => a.row > c.row,
                    1 => a.col > c.col,
                    2 => a.row < c.row,
                    3 => a.col < c.col,
                    _ => false,
                };
            }
            // 32DA8FC / 40766A4
            Self::Profession(who, keys) => {
                return b.action_target(s, *who).is_some_and(|id| {
                    b.is_character(id) && keys.contains(&b.character_data(id).sub_profession)
                });
            }
            // 32289E8
            Self::Scale(who, name, key) => {
                let Some(a) = b
                    .action_target(s, *who)
                    .and_then(|id| b.named_ability(id, name))
                else {
                    return false;
                };
                return b.set_element_scale(&a, b.fp(board, key, 1.));
            }
            // 3229904 / 2BD1B54
            Self::Replace(who, modes, kind) => {
                let Some(id) = b
                    .action_target(s, *who)
                    .filter(|&id| b.any_unit(id).is_some())
                else {
                    return false;
                };
                for &index in modes {
                    let Some(mode) = b.unit(id).modes.get(index as usize) else {
                        continue;
                    };
                    for a in [mode.attack.clone(), mode.combat.clone()]
                        .into_iter()
                        .flatten()
                    {
                        b.change_damage_kind(&a, *kind);
                    }
                }
            }
            // 31A6AB4: an expired first entry replaces the snapshot too.
            Self::Projectile(row, col, managed) => {
                let (Some(p), Some(_)) = (shot_of(b, s, *managed), board) else {
                    return false;
                };
                let [x, y, _] = b.shot(p).position;
                let at = Grid::from_vector_position(x, y);
                b.write(board, row, Number(at.row as f32));
                b.write(board, col, Number(at.col as f32));
            }
            // 32F7F10 / 29697C8: the requested tile is the start, not the goal.
            Self::Reach(who, row, col, avoid) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let bb = b.board(board);
                let Some((col, row)) = bb.int(col).zip(bb.int(row)) else {
                    return false;
                };
                let at = Grid { row, col };
                return b.map().contains(at)
                    && b.stage()
                        .reachable(b.enemy(id).motion(), at, b.grid(id), *avoid);
            }
            // 33593AC / 27B94BC
            Self::Clear(who) => {
                let Some(id) = b.action_target(s, *who).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                if let Some(other) = b
                    .root_tile(id)
                    .and_then(|g| b.bottom(g))
                    .filter(|&x| x != id)
                {
                    b.finish_me(other, Reason::Other);
                }
            }
            // 32C12A8 / 2993824: invalid offsets stop without undoing previous writes.
            Self::Overlap(who, enable, tiles) => {
                let Some(root) = b.action_target(s, *who).and_then(|id| b.root_tile(id)) else {
                    return false;
                };
                match tiles {
                    Tiles::Offsets(offsets) => {
                        for d in offsets {
                            let at = Grid {
                                row: root.row.wrapping_add(d.row),
                                col: root.col.wrapping_add(d.col),
                            };
                            if !b.map().contains(at) {
                                return false;
                            }
                            b.tile_mut(at).overlap = *enable;
                        }
                    }
                    Tiles::Root => b.tile_mut(root).overlap = *enable,
                    Tiles::ExceptRoot => {
                        for col in 0..b.map().width as i32 {
                            for row in 0..b.map().height as i32 {
                                let at = Grid { row, col };
                                if at != root {
                                    b.tile_mut(at).overlap = *enable;
                                }
                            }
                        }
                    }
                    Tiles::None => return false,
                }
            }
        }
        true
    }
}
