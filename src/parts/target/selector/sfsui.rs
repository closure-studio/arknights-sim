//! SfsuiSkillSelector: the units closest to a point beside its owner, or tiles to the right of it.
use super::*;
use crate::engine::Weights;
use crate::stage::GridPosition;

#[derive(Debug)]
enum Kind {
    Row,
    Distance,
    WithoutBuff(String),
    LowlandColumn,
    /// ALL_RIGHT_TILES_TO_FIRST_TARGET over `_rowCount` rows.
    Rows(i32),
}
#[derive(Debug)]
struct Sfsui {
    base: Advanced,
    kind: Kind,
    /// `_specificBuildableTypeFirst`
    first: i32,
    offset: Vec2,
}
pub(in crate::parts) fn sfsui(f: &mut dyn Fields) -> Result<Arc<dyn SelectorClass>> {
    let base = Advanced::read(f)?;
    let (key, rows) = (
        f.word("_buffKey")?.unwrap_or_default(),
        f.whole("_rowCount")?,
    );
    let mut offset = (0., 0.);
    f.below("_posOffset", &mut |f| {
        offset = (f.real("x")?, f.real("y")?);
        Ok(())
    })?;
    let kind = match f.whole("_filter")? {
        0 => Kind::Row,
        1 => Kind::Distance,
        2 => Kind::WithoutBuff(key),
        3 => Kind::LowlandColumn,
        4 => Kind::Rows(rows),
        _ => return Err(f.reject("_filter", Abilities("not registered"))),
    };
    Ok(Arc::new(Sfsui {
        base,
        kind,
        first: f.whole("_specificBuildableTypeFirst")?,
        offset,
    }))
}
impl Sfsui {
    /// 2B23974, 2B23C88 and 2B23F64. Whoever is no character counts as buildable everywhere.
    fn weigh(&self, b: &BattleController, id: InstanceId, source: Vec2) -> Weights {
        let mask = if b.is_character(id) {
            b.character(id).build_condition.buildable
        } else {
            3
        };
        let first = mask & self.first >= 1;
        let at = b.ability_position(id);
        let x = source.0 + self.offset.0 - at.0;
        let y = source.1 + self.offset.1 - at.1;
        let hatred = -b.hatred(id);
        let float = Fp::from_float;
        let row = || {
            if first {
                (float(x.abs()), float(y.abs()))
            } else {
                (Fp::from(256), hatred)
            }
        };
        let (prior, weight) = match &self.kind {
            Kind::Distance => {
                let distance = (x * x + y * y).sqrt();
                let prior = if first { distance } else { distance + 256. };
                (float(prior), hatred)
            }
            Kind::WithoutBuff(key) => {
                let (prior, weight) = row();
                let held = b.enabled_buffs(id, key, By::Anyone).next().is_some();
                (prior + Fp::from(if held { 256 } else { 0 }), weight)
            }
            _ => row(),
        };
        Weights { prior, weight }
    }
}
impl SelectorClass for Sfsui {
    fn read_board(&self, board: &Blackboard) -> Given {
        self.base.given(board)
    }
    fn ignores_hit_range(&self) -> bool {
        self.base.ignores_hit_range
    }
    fn takes_camouflaged(&self) -> bool {
        self.base.takes_camouflaged
    }
    fn finds_units(&self) -> bool {
        true
    }
    fn finds_tiles(&self) -> bool {
        matches!(self.kind, Kind::LowlandColumn | Kind::Rows(_))
    }
    /// It extends AdvancedSelector, not TileSelector.
    fn is_tile_selector(&self) -> bool {
        false
    }
    /// OnPostFilter 2B22DBC: the kinds for tiles leave the units as they are.
    fn post_filter(&self, b: &mut BattleController, s: &SelectorRef, found: &mut Vec<InstanceId>) {
        if self.finds_tiles() {
            return;
        }
        let own = b.selector(s);
        let most = own.given.most;
        let Some(source) = b.selector_owner(own) else {
            found.clear();
            return;
        };
        let mut ranked: Vec<_> = found
            .iter()
            .filter(|&&id| b.alive(id))
            .map(|&id| (self.weigh(b, id, source.at), b.instance_uid(id), id))
            .collect();
        // HATRED_WEIGHT_SMALL_ENOUGH_GAP
        let gap = Fp::from_float(0.1);
        ranked.sort_by(|(a, uid, _), (c, other, _)| {
            a.prior
                .cmp(&c.prior)
                .then_with(|| Weights::compare(a.weight, c.weight, gap))
                .then_with(|| uid.cmp(other))
        });
        ranked.truncate(most);
        *found = ranked.into_iter().map(|(.., id)| id).collect();
    }
    /// FindTiles 2B23038 reads the map without a range.
    fn tiles(&self, b: &mut BattleController, s: &SelectorRef, _: Vec2) -> Vec<GridPosition> {
        let own = b.selector(s);
        let Some(owner) = own.owner.lock(b) else {
            return Vec::new();
        };
        let at = b.grid(owner);
        let (row, col) = (at.row + self.offset.1 as i32, at.col + self.offset.0 as i32);
        let map = b.map();
        let lowland = |at| b.on_map(at) && !b.tile(at).highland;
        let Kind::Rows(rows) = self.kind else {
            return (0..map.height as i32)
                .map(|row| GridPosition { row, col: col + 1 })
                .filter(|&at| lowland(at))
                .collect();
        };
        let length = own
            .ability
            .as_ref()
            .and_then(|a| b.board(Some(&b.ability(a).board)).int("tile_col_end"))
            .filter(|&n| n >= 1);
        let end = length.map_or(map.width as i32, |n| col + n);
        let mut found = Vec::new();
        for row in row..row + rows {
            for column in col..end {
                let at = GridPosition { row, col: column };
                if !b.on_map(at) {
                    continue;
                }
                if column == col && !lowland(at) {
                    break;
                }
                // 2B234A0–2B23550: an ally's tile is left out, and an enemy unit ends the row before its own.
                if let Some(id) = b.bottom(at).filter(|&id| b.alive(id)) {
                    if b.unit(id).side == b.unit(owner).side {
                        continue;
                    }
                    if b.character(id).category == 1 {
                        break;
                    }
                }
                found.push(at);
            }
        }
        found
    }
}
