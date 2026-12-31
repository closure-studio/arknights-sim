//! The nodes of the extra projectile of a card (`projectile::extra`), and where it is thrown.
use super::{Site, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType as Target, Snapshot};
use crate::engine::{BattleController, BlackboardValue as V, InstanceId};
use crate::parts::projectile::extra::{Extra, Tiles};
use crate::read::{Object, Result};
use crate::stage::GridPosition;
use crate::stage::map::FOUR;

type Node = Result<Box<dyn ActionNode>>;

/// RetireThorn2ExtraProjectile 32FB8F8.
#[derive(Debug)]
struct Retire;
pub(in crate::parts) fn retire(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Retire))
}
impl ActionNode for Retire {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.operator(s, Target::BuffOwner) else {
            return false;
        };
        if let Some(shot) = Tiles::live(b, id) {
            Extra::retire(b, shot);
        }
        true
    }
}

/// AssignFarthestForwardTileInAnchorRangeToBB 3334944.
#[derive(Debug)]
struct Farthest {
    owner: Target,
    /// None for the owner itself. Else the key of the ally that was stored, if that is to be used.
    anchor: Option<Option<String>>,
    row: String,
    col: String,
}
pub(in crate::parts) fn farthest(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (own, cached) = (o.bool("_useOwnerAsAnchor")?, o.bool("_useCachedAnchor")?);
    let key = super::optional_key(o, "_anchorUidKey")?.filter(|_| cached);
    Ok(Box::new(Farthest {
        owner: target(o, "_ownerType")?,
        anchor: (!own).then_some(key),
        row: o.string("_rowKey")?.into(),
        col: o.string("_colKey")?.into(),
    }))
}

/// Whether the operator `id` can be the anchor of `owner` (315D97C, 315D664).
fn serves(b: &BattleController, owner: InstanceId, id: InstanceId) -> bool {
    id != owner
        && b.alive(id)
        && !b.character_data(id).is_token()
        && b.unit(id).player_side == b.unit(owner).player_side
        && b.root_tile(id).is_some()
}
/// _TryGetAnchorCharacter 315D828, else _TryGetLatestDeployedAllyCharacter 315D450.
fn anchor(
    b: &BattleController,
    owner: InstanceId,
    board: Option<&BoardRef>,
    key: Option<&String>,
) -> Option<InstanceId> {
    let units = b.tables().of_type(false);
    let uid = key
        .zip(board)
        .and_then(|(key, own)| b.board(Some(own)).int(key));
    let stored = uid.and_then(|uid| {
        let mut units = units.iter().copied();
        units.find(|&id| b.instance_uid(id) == uid as u32)
    });
    let stored = stored.filter(|&id| serves(b, owner, id));
    stored.or_else(|| {
        let mut latest: Option<InstanceId> = None;
        for &id in units.iter().filter(|&&id| serves(b, owner, id)) {
            if latest.is_none_or(|last| b.unit(id).created.above(b.unit(last).created)) {
                latest = Some(id);
            }
        }
        latest
    })
}

impl ActionNode for Farthest {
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
        let Some(owner) = b.operator(s, self.owner) else {
            return false;
        };
        let from = match &self.anchor {
            None => Some(owner),
            Some(key) => anchor(b, owner, board, key.as_ref()),
        };
        let Some((from, root)) = from.and_then(|id| Some((id, b.root_tile(id)?))) else {
            return false;
        };
        // Character.rangeToShow 2B5BD68: that of the mode without its extra ones, else that of the skill.
        let u = b.unit(from);
        let display = u.combat.modes.get(u.mode).and_then(|mode| mode.display);
        let shown = display.map(|key| u.selectors[key.0].clone());
        let shown = shown.or_else(|| b.mode_selector(from));
        let inside = |at: GridPosition| match &shown {
            Some(selector) => b.selector_contains(selector, at.center(), false),
            None => b.attack_contains(from, at.center(), false),
        };
        let tiles: Vec<_> = b.all_tiles().filter(|&at| inside(at)).collect();
        // Without any range it fails (3334B1C). shortcut: a skill range beside the map counts as none here.
        if shown.is_none() && tiles.is_empty() {
            return false;
        }
        let direction = FOUR.get(usize::from(u.direction));
        let ahead = |at: &GridPosition| {
            let &(row, col) = direction?;
            let (rows, cols) = (at.row - root.row, at.col - root.col);
            let steps = rows * row + cols * col;
            (steps > 0 && (rows, cols) == (steps * row, steps * col)).then_some(steps)
        };
        let far = tiles.into_iter().filter(|at| ahead(at).is_some());
        let far = far.max_by_key(ahead).unwrap_or(root);
        b.write(board, &self.row, V::Number(far.row as f32));
        b.write(board, &self.col, V::Number(far.col as f32));
        true
    }
}
