use super::{Site, one_of, target};
use crate::engine::{
    BattleController, BlackboardValue, By, Flag, Fp,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::COMBOS;
use crate::parts::target::options::{MOTIONS, abnormal_flags};
use crate::read::{Fields, Object, Result, Rule::Data};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Check {
    Overflow(String),
    Minus,
    Resist,
    Sandbox,
    Legion,
}
#[derive(Debug)]
struct OnUnit(Target, Check);

pub(in crate::parts) fn overflow(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(
        target(n, "_target")?,
        Check::Overflow(n.string("_blackboardKey")?.into()),
    )))
}
pub(in crate::parts) fn minus(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_targetType")?, Check::Minus)))
}
pub(in crate::parts) fn resist(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(OnUnit(target(n, "_targetType")?, Check::Resist)))
}
pub(in crate::parts) fn sandbox(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.bool("_enabled")?;
    Ok(Box::new(OnUnit(target(n, "_target")?, Check::Sandbox)))
}
pub(in crate::parts) fn legion(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    n.bool("_needKeepStatus")?;
    Ok(Box::new(OnUnit(target(n, "_sourceType")?, Check::Legion)))
}
impl ActionNode for OnUnit {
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
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        match &self.1 {
            // 3198CD4
            Check::Overflow(key) => {
                if s.modifier.is_cancelled() || board.is_none() {
                    return false;
                }
                let excess = (s.modifier.value() - b.unit(id).hp).max(Fp::default());
                b.write(board, key, BlackboardValue::Number(excess.as_float()));
                true
            }
            // 3330A34
            Check::Minus => b.unit(id).minus_hp.above(Fp::default()),
            // 32D0768 / 2755B44 / 274BC0C: COLD, not ATTRACTED as in automatic resistance.
            Check::Resist => {
                let buffs = &b.unit(id).buffs;
                let mask =
                    Flag::Stunned.bit() | Flag::Frozen.bit() | Flag::Cold.bit() | Flag::Doze.bit();
                buffs.listed().any(|uid| buffs.masks(uid).flags & mask != 0)
            }
            // 3293FF0 / 2B6EBE0: the SANDBOX click bit is UI-only.
            Check::Sandbox => b.is_character(id),
            // 326BCA8: none of the supported game modes is LegionGameMode.
            Check::Legion => false,
        }
    }
}

#[derive(Debug)]
enum BuffQuery {
    Lifetime(String),
    Duration,
    Abnormal { flags: u64, combos: u64, all: bool },
}

#[derive(Debug)]
struct SelectedBuff {
    main: bool,
    query: BuffQuery,
}
fn selected(n: &mut Object<'_>, query: BuffQuery) -> Node {
    let main = one_of(
        n,
        "_buffType",
        &[("BUFF", false), ("MAIN_BUFF", true)],
        Data("require BUFF or MAIN_BUFF"),
    )?;
    Ok(Box::new(SelectedBuff { main, query }))
}
pub(in crate::parts) fn lifetime(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = n.string("_blackboardKey")?.into();
    selected(n, BuffQuery::Lifetime(key))
}
pub(in crate::parts) fn duration(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    selected(n, BuffQuery::Duration)
}
pub(in crate::parts) fn abnormal(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let flags = abnormal_flags(n)?.iter().fold(0, |mask, f| mask | f.bit());
    let names: Vec<_> = COMBOS.iter().zip(0..).map(|(row, i)| (row.0, i)).collect();
    let combos = n
        .members("_abnormalCombos", &names, Data("require abnormal combos"))?
        .into_iter()
        .fold(0, |mask, i| mask | (1_u64 << i));
    let all = n.bool("_allMustMatch")?;
    selected(n, BuffQuery::Abnormal { flags, combos, all })
}
impl ActionNode for SelectedBuff {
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
        let Some(own) = (if self.main { s.main_buff } else { s.buff }) else {
            return false;
        };
        let buffs = &b.unit(own.target).buffs;
        let Some(state) = buffs.state(own.uid) else {
            return false;
        };
        match &self.query {
            // 31A8CF4
            BuffQuery::Lifetime(key) => {
                b.write(
                    board,
                    key,
                    BlackboardValue::Number(state.lifetime.as_float()),
                );
                true
            }
            // 32D8000
            BuffQuery::Duration => state.lifetime.above(Fp::default()),
            // 32D007C: the combo and flag namespaces are independent.
            BuffQuery::Abnormal { flags, combos, all } => {
                let masks = buffs.masks(own.uid);
                let (f, c) = (flags & masks.flags, combos & masks.combos);
                if *all {
                    (flags | combos) != 0 && f == *flags && c == *combos
                } else {
                    (f | c) != 0
                }
            }
        }
    }
}

#[derive(Debug)]
struct BuffUid {
    source: Target,
    target: Target,
    buff: String,
    key: String,
    assign: bool,
}
pub(in crate::parts) fn uid(n: &mut Object<'_>, assign: bool) -> Node {
    Ok(Box::new(BuffUid {
        source: target(n, "_sourceType")?,
        target: target(n, "_targetType")?,
        buff: n.string("_buffKey")?.into(),
        key: n
            .string(if assign {
                "_blackBoardKey"
            } else {
                "_blackboardKey"
            })?
            .into(),
        assign,
    }))
}
impl ActionNode for BuffUid {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 319CBE0 / 3197CC4, GetFirstBuffByKey 2750FD4
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some((from, to)) = b
            .action_target(s, self.source)
            .zip(b.action_target(s, self.target))
        else {
            return false;
        };
        if self.buff.is_empty() || self.key.is_empty() {
            return false;
        }
        let Some(own) = b.enabled_buffs(from, &self.buff, By::Anyone).next() else {
            return false;
        };
        let Some(board) = b.unit(from).buffs.board(own.uid).cloned() else {
            return false;
        };
        let uid = b.instance_uid(to).to_string();
        if self.assign {
            b.write(Some(&board), &self.key, BlackboardValue::String(uid));
            true
        } else {
            b.board(Some(&board)).text(&self.key) == Some(uid.as_str())
        }
    }
}

#[derive(Debug)]
struct ModifierTarget(i32);
pub(in crate::parts) fn modifier_target(n: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(ModifierTarget(n.mask("_motionMask", MOTIONS)?)))
}
impl ActionNode for ModifierTarget {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 3277048
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        !s.modifier.is_cancelled()
            && s.modifier
                .target
                .and_then(|ptr| ptr.lock(b))
                .is_some_and(|id| {
                    let bit = if b.on_ground(id) { 1 } else { 2 };
                    self.0 & bit != 0
                })
    }
}
