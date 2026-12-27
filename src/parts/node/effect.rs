use super::{Site, target};
use crate::engine::{
    BattleController as B,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::parts::effect::{FILE, Index};
use crate::read::{Object, Result, Rule::Data, Unused};
use crate::stage::GridPosition as Grid;
use std::sync::Arc;

#[derive(Debug)]
enum Where {
    Unit {
        target: Target,
        source: Target,
        directed: bool,
        hold: bool,
    },
    Map {
        coords: Option<(String, String)>,
        source: Option<Target>,
        verify: bool,
        hold: bool,
    },
    Finish(Option<(String, String)>, Target),
}
#[derive(Debug)]
struct Create {
    index: Arc<Index>,
    key: String,
    at: Where,
}
fn coords(o: &mut Object<'_>) -> Result<Option<(String, String)>> {
    let (row, col) = (o.string("_tileKeyRow")?, o.string("_tileKeyCol")?);
    Ok((!row.is_empty() && !col.is_empty()).then(|| (row.into(), col.into())))
}
fn read(o: &mut Object<'_>, site: &Site<'_, '_>, at: Where) -> Result<Box<dyn ActionNode>> {
    let prefabs = site.t.prefabs;
    let key = o.string("_effectKey")?;
    let file = prefabs.manifest.with_file_name(FILE);
    let index = prefabs
        .effects
        .as_ref()
        .or_else(|| {
            // A blackboard key is not known until execution, so it needs the full index.
            prefabs.action_effects.as_ref().filter(|index| {
                matches!(at, Where::Unit { .. }) && !key.is_empty() && index.knows(key)
            })
        })
        .cloned()
        .ok_or_else(|| {
            site.user.log.refuse(
                &file,
                format!("{}._effectKey ({key})", site.user.path),
                Data("require effect_index.json"),
            )
        })?;
    if !key.is_empty() && !index.knows(key) {
        return Err(site.user.log.refuse(
            &file,
            format!("effects.{key}"),
            Data("require an effect or explicit null"),
        ));
    }
    Ok(Box::new(Create {
        index,
        key: key.into(),
        at,
    }))
}
pub(in crate::parts) fn create(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target_type = target(o, "_targetType")?;
    let source = target(o, "_sourceType")?;
    let directed = o.bool("_useSourceFaceVactor")? | o.bool("_useSourceToTargetDirection")?;
    let hold =
        o.bool("_createEffectConstDirectionHoldBySource")? | o.bool("_createEffectHoldBySource")?;
    o.ignore(
        Unused::Battle,
        &[
            "_useConstDirection",
            "_constDirection",
            "_useAttackPlaybackSpeed",
            "_manualSetPlaybackSpeed",
            "_blackboardKey",
            "_playbackSpeed",
        ],
    );
    read(
        o,
        site,
        Where::Unit {
            target: target_type,
            source,
            directed,
            hold,
        },
    )
}
pub(in crate::parts) fn tile(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = if o.bool("_hasSource")? {
        Some(target(o, "_sourceType")?)
    } else {
        o.leave(&["_sourceType"]);
        None
    };
    let at = Where::Map {
        coords: coords(o)?,
        source,
        verify: o.bool("_verifyBeforeCreate")?,
        hold: o.bool("_holdIt")?,
    };
    read(o, site, at)
}
pub(in crate::parts) fn finish(
    o: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let at = Where::Finish(coords(o)?, target(o, "_targetType")?);
    read(o, site, at)
}
impl ActionNode for Create {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let grid = |coords: &Option<(String, String)>, default: Option<Grid>| match coords {
            Some((row, col)) => {
                let bb = b.board(Some(board?));
                let g = Grid {
                    row: bb.int(row)?,
                    col: bb.int(col)?,
                };
                b.on_map(g).then_some(g)
            }
            None => default,
        };
        let key = if self.key.is_empty() {
            board
                .and_then(|v| b.board(Some(v)).text("effect"))
                .unwrap_or_default()
                .to_owned()
        } else {
            self.key.clone()
        };
        match &self.at {
            Where::Unit {
                target,
                source,
                directed,
                hold,
            } => {
                let Some(target) = b.action_target(s, *target) else {
                    return false;
                };
                let source = b.action_target(s, *source);
                !key.is_empty()
                    && self
                        .index
                        .create(
                            b,
                            &key,
                            source,
                            Some(target),
                            *hold && !*directed && source.is_some(),
                        )
                        .is_some()
            }
            Where::Map {
                coords,
                source,
                verify,
                hold,
            } => {
                let Some(g) = grid(coords, s.tile) else {
                    return false;
                };
                if key.is_empty() {
                    return false;
                }
                if *verify && b.has_tile_effect(g, &key) {
                    return true;
                }
                let source = source.and_then(|who| b.action_target(s, who));
                let Some(effect) = self.index.create(b, &key, source, None, false) else {
                    return false;
                };
                if *hold {
                    b.hold_tile_effect(g, key, effect);
                }
                true
            }
            Where::Finish(coords, target) => {
                if let Some(g) = grid(
                    coords,
                    b.action_target(s, *target).and_then(|id| b.root_tile(id)),
                ) {
                    b.finish_tile_effect(g, &self.key, false);
                }
                true
            }
        }
    }
}

#[test]
fn a_fixed_action_effect_does_not_replace_the_projectile_index() {
    use crate::engine::{Buff, action::BUFF, edited_neighbours};
    use crate::stage::prefab::shipped::{Shipped, scheduler_nodes};
    let mut list = Vec::new();
    let (mut battle, id, _) = edited_neighbours(|run| {
        list = scheduler_nodes(&[("CreateEffect", "akkord_s_2[aoe_damage]")], run);
    });
    let action = list[0].node(0);
    let mut snapshot = battle.snapshot();
    assert!(!action.execute(&mut battle, None, BUFF, &mut snapshot));
    snapshot.buff = battle
        .add_buff(
            id,
            Some(id),
            Buff {
                key: "empty".into(),
                lifetime: None,
                modifiers: vec![],
                flags: vec![],
            },
        )
        .unwrap();
    assert!(action.execute(&mut battle, None, BUFF, &mut snapshot));
    assert!(Shipped::open().projectile("projectile_angel").is_ok());
}
