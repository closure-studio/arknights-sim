//! The nodes of the skills of Kal'tsit the Therapeutic Traverser. Every one of them allows ALL sources.
use super::{Site, target};
use crate::engine::{
    BattleController as Battle, BlackboardValue as Value, InstanceId as Id, Spawn,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::skill::kalts2::{Recorder, recorder};
use crate::read::{Object, Result, Unused};
use crate::stage::GridPosition as Grid;

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Action {
    /// AssignProjectileGridPosToAbilityBB (Execute 31A6E0C).
    Grid([String; 3]),
    /// FilterCharacterEvolvePhase (Execute 32648B0).
    Phase(Target, i32),
    /// Kalts2CheckShouldTriggerDither (Execute 33522E0).
    Dithers(Target),
    /// SetDitherIntensityOnAnimatorBehaviour (Execute 3353FF8).
    Dither(Target),
    /// Kalts2S3CheckAbleToLand (Execute 335880C).
    Lands(Target),
    /// Kalts2S3RecordSkillAffectedCardInfo (Execute 3366DC0).
    Affects { target: Target, source: Target },
    /// Kalts2S3ApplyExtraBuildableChecker (Execute 3340C2C).
    Checks { target: Target, source: Target },
    /// Kalts2S3RecordCardInfoToSharedBlackboard 334121C and its three siblings.
    Record(Target, fn(&Recorder, &mut Battle, Id)),
}

pub(in crate::parts) fn grid(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let mut key = |k| o.string(k).map(str::to_owned);
    let keys = [key("_abilityName")?, key("_rowKey")?, key("_colKey")?];
    Ok(Box::new(Action::Grid(keys)))
}
pub(in crate::parts) fn phase(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let who = target(o, "_sourceType")?;
    Ok(Box::new(Action::Phase(who, o.int("_phaseLevel")?)))
}
pub(in crate::parts) fn dithers(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Dithers(target(o, "_target")?)))
}
pub(in crate::parts) fn dither(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    o.ignore(Unused::Battle, &["_ditherIntensity", "_ditherIntensityKey"]);
    Ok(Box::new(Action::Dither(target(o, "_target")?)))
}
pub(in crate::parts) fn lands(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Lands(target(o, "_targetType")?)))
}
pub(in crate::parts) fn affects(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Affects {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
    }))
}
pub(in crate::parts) fn checks(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Action::Checks {
        target: target(o, "_targetType")?,
        source: target(o, "_sourceType")?,
    }))
}
macro_rules! records {
    ($($name:ident $act:path;)*) => {$(
        pub(in crate::parts) fn $name(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
            Ok(Box::new(Action::Record(target(o, "_sourceType")?, $act)))
        }
    )*};
}
records! {
    saves Recorder::save;
    // 3339D10, 3340F74, 33414C4.
    punishes Recorder::punish;
    cancels Recorder::clear;
    resets Recorder::reset;
}

/// BattleUtil.IsCharacter 2BF925C: the professions from WARRIOR to PIONEER, so no token and no trap.
const OPERATORS: i32 = 639;

/// The rest of 335880C once a character flies: whether it can come down where its shot goes.
fn able_to_land(b: &mut Battle, id: Id, s: &Snapshot) -> bool {
    let Some((x, y)) = s.projectile.and_then(|shot| b.shot(shot).trace_at) else {
        b.suicide(id, true, true);
        return false;
    };
    // 3358A54
    let Some(c) = b.card_of(id) else {
        return false;
    };
    let at = Grid::from_vector_position(x, y);
    // 3358BD0: a token of its own makes room.
    if let Some(token) = b
        .bottom(at)
        .filter(|&other| b.fetch_host(other) == Some(id))
    {
        b.suicide(token, true, true);
    }
    // 2BF1820 without the test of the host. The native check reads the build condition of the unit, which is
    // that of its card as it was at its spawn.
    let free = Spawn {
        ignore_advanced: true,
        ..Spawn::default()
    };
    let able = (0..4).any(|direction| b.check_facing(c, at, direction, free, false));
    if !able {
        b.suicide(id, true, true);
    }
    able
}

impl ActionNode for Action {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            Self::Grid([name, row, col]) => {
                let Some(shot) = s.projectile else {
                    return false;
                };
                let source = b.shot_source(shot).filter(|&id| b.alive(id));
                let Some(a) = source.and_then(|id| b.named_ability(id, name)) else {
                    return false;
                };
                let [x, y, _] = b.shot(shot).position;
                let at = Grid::from_vector_position(x, y);
                let board = b.ability(&a).board.clone();
                b.write(Some(&board), row, Value::Number(at.row as f32));
                b.write(Some(&board), col, Value::Number(at.col as f32));
                true
            }
            Self::Phase(who, phase) => b
                .operator(s, *who)
                .is_some_and(|id| b.character_data(id).member.phase as i32 == *phase),
            Self::Dithers(who) => b.operator(s, *who).is_some_and(|id| {
                let Grid { row, col } = b.grid(id);
                let above = b.bottom(Grid { row: row + 1, col });
                above.is_some_and(|id| b.profession(id) & OPERATORS != 0)
            }),
            // 3354114 also asks for a DitherIntensitySpineAnimatorBehaviour, which only the skin of the one
            // user of this node has. The value itself is only drawn (269DBD8).
            Self::Dither(who) => {
                let id = b.action_target(s, *who);
                id.is_some_and(|id| b.any_unit(id).is_some())
            }
            Self::Lands(who) => match b.operator(s, *who).filter(|&id| b.alive(id)) {
                Some(id) => able_to_land(b, id, s),
                None => false,
            },
            Self::Affects { target, source } | Self::Checks { target, source } => {
                let (Some(id), Some(source)) = (b.operator(s, *target), b.operator(s, *source))
                else {
                    return false;
                };
                let Some(own) = recorder(b, source) else {
                    return false;
                };
                if matches!(self, Self::Affects { .. }) {
                    own.affect(b, source, b.character_data(id).member.card);
                } else {
                    own.register(b, source, b.character(id).card_uid);
                }
                true
            }
            Self::Record(who, act) => {
                let source = b.operator(s, *who);
                let Some((id, own)) = source.and_then(|id| Some((id, recorder(b, id)?))) else {
                    return false;
                };
                act(&own, b, id);
                true
            }
        }
    }
}
