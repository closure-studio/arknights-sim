use super::*;
use crate::parts::env::shadow::Edit;

#[derive(Debug)]
enum Action {
    Check,
    Area(Grid, Grid, bool),
    Range {
        key: String,
        center: Option<String>,
        add: Option<bool>,
    },
    None,
}
#[derive(Debug)]
struct Shadow(Target, Action);

pub(in crate::parts) fn check(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Shadow(target(o, "_target")?, Action::Check)))
}

pub(in crate::parts) fn change(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let target = target(o, "_target")?;
    let positions = ["_beginPosition", "_endPosition"];
    let range = ["_rangeId", "_useBbPosAsCenterPos", "_centerPosKey"];
    let add = if o.bool("_changeTileShadowState")? {
        o.ignore(Unused::Native, &["_temporaryEscapeShadowState"]);
        let add = o.bool("_toShadow")?;
        if o.bool("_useArea")? {
            o.ignore(Unused::Native, &range);
            let lo = crate::stage::level::grid(o.get("_beginPosition")?)?;
            let hi = crate::stage::level::grid(o.get("_endPosition")?)?;
            return Ok(Box::new(Shadow(target, Action::Area(lo, hi, add))));
        }
        Some(add)
    } else {
        o.ignore(Unused::Native, &["_toShadow", "_useArea"]);
        if !o.bool("_temporaryEscapeShadowState")? {
            o.ignore(Unused::Native, &positions);
            o.ignore(Unused::Native, &range);
            return Ok(Box::new(Shadow(target, Action::None)));
        }
        None
    };
    o.ignore(Unused::Native, &positions);
    let center = if o.bool("_useBbPosAsCenterPos")? {
        super::super::optional_key(o, "_centerPosKey")?
    } else {
        o.ignore(Unused::Native, &["_centerPosKey"]);
        None
    };
    let key = o.string("_rangeId")?.into();
    Ok(Box::new(Shadow(target, Action::Range { key, center, add })))
}
impl ActionNode for Shadow {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 3275614, 3275AC8: query an existing manager, never start the system here.
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(me) = b.shadow_manager() else {
            return false;
        };
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        match &self.1 {
            Action::Check => return b.root_tile(id).is_some_and(|g| b.in_shadow(me, g)),
            // 2935A80–5AEC: reject the whole rectangle rather than clipping it.
            Action::Area(lo, hi, add) => {
                if b.on_map(*lo) && b.on_map(*hi) {
                    for row in lo.row..=hi.row {
                        for col in lo.col..=hi.col {
                            b.change_shadow(me, Grid { row, col }, Edit::Count(*add));
                        }
                    }
                }
            }
            Action::Range { key, center, add } => {
                let bb = board.map(|_| b.board(board));
                let at = center
                    .as_ref()
                    .and_then(|k| bb?.text(k))
                    .and_then(super::super::enemy::location)
                    .unwrap_or_else(|| b.grid(id));
                let key = bb.and_then(|bb| bb.text("range_id")).unwrap_or(key);
                let edit = match add {
                    Some(add) => Edit::Count(*add),
                    None => Edit::Escape(bb.and_then(|bb| bb.number("times")).unwrap_or(0.)),
                };
                for g in box_of(b, (at, b.unit(id).direction), key) {
                    b.change_shadow(me, g, edit);
                }
            }
            Action::None => {}
        }
        true
    }
}
