//! What asks or tells Act46SideBattleManager, whose key is a constant of each node.
use super::*;

#[derive(Debug)]
enum Action {
    Charge {
        key: Option<String>,
        default: i32,
    },
    Index(Option<String>),
    Ban(bool),
    Block(bool),
    Cross {
        enters: bool,
        key: String,
    },
    Lead,
    Start,
    Sweep(Target),
    /// What it shows needs the area.
    Shown,
}
#[derive(Debug)]
struct Avalanche(Target, Action);
fn read(o: &mut Object<'_>, action: Action) -> Node {
    Ok(Box::new(Avalanche(target(o, "_targetType")?, action)))
}

pub(in crate::parts) fn charge(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = super::super::optional_key(o, "_valueKey")?;
    let default = o.int("_value")?;
    read(o, Action::Charge { key, default })
}
pub(in crate::parts) fn index(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = super::super::optional_key(o, "_blackboardKey")?;
    read(o, Action::Index(key))
}
pub(in crate::parts) fn ban(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let ban = o.bool("_isBan")?;
    read(o, Action::Ban(ban))
}
pub(in crate::parts) fn block(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let on = o.bool("_isActivate")?;
    read(o, Action::Block(on))
}
pub(in crate::parts) fn cross(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let (enters, key) = (o.bool("_isEnter")?, o.string("_areaIndexKey")?.into());
    read(o, Action::Cross { enters, key })
}
pub(in crate::parts) fn lead(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(o, Action::Lead)
}
pub(in crate::parts) fn start(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(o, Action::Start)
}
pub(in crate::parts) fn sweep(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let source = target(o, "_sourceType")?;
    read(o, Action::Sweep(source))
}
/// The particles on the tiles (289AFD8), and the animators of them (289B630).
pub(in crate::parts) fn shown(o: &mut Object<'_>, field: &'static str) -> Node {
    o.ignore(Unused::Battle, &[field]);
    read(o, Action::Shown)
}
impl ActionNode for Avalanche {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        let at = b.grid(id);
        let Some(index) = b.avalanche_index(at) else {
            return false;
        };
        let int = |b: &B, key: &str, default| b.board(board).int(key).unwrap_or(default);
        match &self.1 {
            // 316D728
            Action::Charge { key, default } => {
                let sp = key.as_ref().map_or(*default, |key| int(b, key, *default));
                return b.charge_avalanche_at(at, sp);
            }
            // 316C940
            Action::Index(key) => {
                let Some(key) = key else { return false };
                b.write(board, key, Number(index as f32));
            }
            // 316DA08
            Action::Ban(ban) => return b.ban_avalanche(at, *ban),
            // 316D1D0
            Action::Block(on) => b.block_avalanche(id, *on),
            // 316C394
            Action::Cross { enters, key } => {
                if !b.is_enemy(id) {
                    return false;
                }
                let index = int(b, key, -1);
                b.cross_avalanche(id, *enters, index);
            }
            // 316D440
            Action::Lead => return b.is_enemy(id) && b.lead_avalanche_npc(id),
            // 316C6C4
            Action::Start => b.start_avalanche(at),
            // 316CEA0
            Action::Sweep(source) => {
                let source = b.action_target(s, *source);
                return source.is_some_and(|source| {
                    b.is_character(id) && b.sweep_alone(id, b.unit(source).direction)
                });
            }
            // 316DC98, 316DF28
            Action::Shown => return b.has_avalanche_area(at),
        }
        true
    }
}
