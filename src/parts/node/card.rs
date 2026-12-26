//! Player and character actions. Snapshot targets are resolved at execution, not when reading the list.
use super::{Site, one_of, optional_key, query::COMPARE, target};
use crate::engine::{
    BattleController as Battle, By, Fp, InstanceId as Id,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::read::{Fields, Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;
#[derive(Debug)]
struct Command {
    target: Target,
    action: Action,
}
#[derive(Debug)]
enum Action {
    AddTimer(Option<String>, f32, i32, bool, Option<String>),
    RemoveTimer,
    Rate(Option<String>, f32, bool),
    Post(bool, bool),
    Return(String),
    Ratio(bool, f32, bool),
    BuildCount(i32, [bool; 3]),
    Buildable(i32, bool),
    Root(i32, bool),
    Withdraw(bool, bool),
    WithdrawTokens(bool, bool, Option<String>),
    KillTokens(Option<Vec<i32>>, Option<String>),
    Recharge(String, bool, bool, bool),
    Reset(bool),
    Refresh,
    Limits(bool, String, String, i32, i32),
    Category(i32),
    Reborn,
    First,
}
fn command(target: Target, action: Action) -> Node {
    Ok(Box::new(Command { target, action }))
}
pub(in crate::parts) fn add_timer(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_sourceType")?,
        Action::AddTimer(
            optional_key(v, "_blackboardKey")?,
            v.float("_value")?,
            v.int("_priority")?,
            v.bool("_costAddLocked")?,
            optional_key(v, "_costAddLockedBB")?,
        ),
    )
}
pub(in crate::parts) fn remove_timer(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(target(v, "_sourceType")?, Action::RemoveTimer)
}
pub(in crate::parts) fn rate(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_sourceType")?,
        Action::Rate(
            optional_key(v, "_blackboardKey")?,
            v.float("_deltaCostIncreaseTime")?,
            v.bool("_isMulOtherwiseDiv")?,
        ),
    )
}
pub(in crate::parts) fn post(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_costSourceType")?,
        Action::Post(
            v.bool("_preCalcCardCost")?,
            v.bool("_willNotDecreaseIfCurrentLe0")?,
        ),
    )
}
pub(in crate::parts) fn return_cost(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(
        Unused::Battle,
        &["_forceToDisplayNumber", "_forceToDisplayNegativeNumber"],
    );
    command(
        target(v, "_targetType")?,
        Action::Return(v.string("_blackboardKey")?.into()),
    )
}
pub(in crate::parts) fn ratio(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_targetType")?,
        Action::Ratio(
            v.bool("_isReset")?,
            v.float("_ratio")?,
            v.bool("_dontLimitMaxWithdrawCost")?,
        ),
    )
}
pub(in crate::parts) fn build_count(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        Target::BuffOwner,
        Action::BuildCount(
            v.int("_checkBuildCnt")?,
            one_of(v, "_condType", &COMPARE, Data("require a CompareType"))?,
        ),
    )
}
const BUILDABLE: &[(&str, i32)] = &[("NONE", 0), ("MELEE", 1), ("RANGED", 2), ("ALL", 3)];
pub(in crate::parts) fn buildable(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_target")?,
        Action::Buildable(
            v.mask("_buildableType", BUILDABLE)?,
            v.bool("_checkOriginCondition")?,
        ),
    )
}
pub(in crate::parts) fn root(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_targetType")?,
        Action::Root(
            v.mask("_buildableType", BUILDABLE)?,
            v.bool("_filterAllUnit")?,
        ),
    )
}
pub(in crate::parts) fn withdraw(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(Unused::Battle, &["_needLog"]);
    let t = if v.bool("_withdrawSource")? {
        Target::Source
    } else {
        Target::Target
    };
    command(
        t,
        Action::Withdraw(v.bool("_switchToDeadState")?, v.bool("_force")?),
    )
}
fn buff_filter(v: &mut Object<'_>) -> Result<Option<String>> {
    if v.bool("_checkContainsBuff")? {
        Ok(Some(v.string("_buffKey")?.into()))
    } else {
        v.ignore(Unused::Native, &["_buffKey"]);
        Ok(None)
    }
}
pub(in crate::parts) fn withdraw_tokens(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    v.ignore(Unused::Battle, &["_needLog"]);
    command(
        Target::Target,
        Action::WithdrawTokens(
            v.bool("_switchToDeadState")?,
            v.bool("_force")?,
            buff_filter(v)?,
        ),
    )
}
pub(in crate::parts) fn kill(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let t = if v.bool("_snapshotSourceAsTarget")? {
        Target::Source
    } else {
        Target::Target
    };
    let modes = if v.bool("_checkModes")? {
        Some(
            v.get("_modes")?
                .indexed()?
                .map(|n| n.int())
                .collect::<Result<Vec<_>>>()?,
        )
    } else {
        v.ignore(Unused::Native, &["_modes"]);
        None
    };
    command(t, Action::KillTokens(modes, buff_filter(v)?))
}
fn charge(v: &mut Object<'_>, t: Target, force: bool) -> Node {
    let finish = one_of(
        v,
        "_rechargeTiming",
        &[("NORMAL", false), ("ON_FINISH", true)],
        Data("require NORMAL or ON_FINISH"),
    )?;
    command(
        t,
        Action::Recharge(
            v.string("_cntKey")?.into(),
            finish,
            v.bool("_refreshRemainingCnt")?,
            force,
        ),
    )
}
pub(in crate::parts) fn recharge(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    charge(v, Target::Target, false)
}
pub(in crate::parts) fn force(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let t = target(v, "_target")?;
    charge(v, t, true)
}
pub(in crate::parts) fn reset(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        target(v, "_target")?,
        Action::Reset(v.bool("_waitFirstPeriod")?),
    )
}
pub(in crate::parts) fn refresh(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(target(v, "_target")?, Action::Refresh)
}
pub(in crate::parts) fn limits(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        Target::Target,
        Action::Limits(
            v.bool("_refreshTargetTokenOrHost")?,
            v.string("_maxDeployCntKey")?.into(),
            v.string("_maxDeckStackCntKey")?.into(),
            v.int("_maxDeployCnt")?,
            v.int("_maxDeckStackCnt")?,
        ),
    )
}
pub(in crate::parts) fn category(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(
        Target::Target,
        Action::Category(v.mask(
            "_category",
            &[("DEFAULT", 1), ("TRAP_OR_ITEM", 2), ("OBSTACLE", 4)],
        )?),
    )
}
pub(in crate::parts) fn reborn(v: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(target(v, "_target")?, Action::Reborn)
}
pub(in crate::parts) fn first(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    command(Target::Target, Action::First)
}

impl ActionNode for Command {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut Battle,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        let data = b.board(board);
        let number = |key: &Option<String>, value: f32| {
            key.as_ref().and_then(|k| data.number(k)).unwrap_or(value)
        };
        match &self.action {
            // 31D50F4, 31D5390, 31D4E64. A period change is not a queued rate modifier.
            Action::AddTimer(key, n, p, locked, flag) => {
                let locked = flag.as_ref().and_then(|k| data.truth(k)).unwrap_or(*locked);
                return b.modify_cost_timer(id, Some((*p, number(key, *n), locked)));
            }
            Action::RemoveTimer => return b.modify_cost_timer(id, None),
            Action::Rate(key, n, mul) => {
                let rate = number(key, *n);
                if rate <= 0. {
                    return false;
                }
                return b.multiply_cost_period(id, if *mul { rate } else { 1. / rate });
            }
            Action::Root(mask, all) => {
                let on = |tile| b.tile(tile).buildable == *mask;
                return (*all || b.is_character(id)) && b.root_tile(id).is_some_and(on);
            }
            _ if !b.is_character(id) => return false,
            Action::BuildCount(n, compare) => {
                let n = data.int("cnt").unwrap_or(*n);
                return compare[(b.times_built(id).cmp(&n) as i8 + 1) as usize];
            }
            Action::Buildable(mask, origin) => {
                let d = &b.character_data(id).deployment;
                let condition = if *origin {
                    d
                } else {
                    b.card_of(id).map_or(d, |c| &b.card(c).condition)
                };
                return *mask & !condition.buildable == 0;
            }
            // 31D4B80 and 3345700. ReturnDeployCost reads the current stat.
            Action::Post(pre, guard) => {
                let side = b.unit(id).player_side;
                let key = &b.character_data(id).member.character;
                let Some(c) = b
                    .hand(side)
                    .find(|&c| b.card_data(c).member.character == *key)
                else {
                    return false;
                };
                // TryMarkDeployCostPostDeltaHandled 2B6E694: even a guarded zero consumes the mark.
                if !std::mem::replace(&mut b.character_mut(id).post_cost_handled, true) {
                    b.post_delta(c, Some(id), if *pre { b.card_cost(c) } else { 0 }, *guard);
                }
            }
            Action::Return(key) => {
                let value = b.unit(id).int(crate::entity::Attribute::Cost) as f32
                    * data.number(key).unwrap_or(0.);
                b.modify_cost(Some(id), value.floor() as i32);
            }
            Action::Ratio(reset, n, unlimited) => {
                let ratio = if *reset {
                    b.character_data(id).refund
                } else {
                    data.number("withdraw_cost_recover_ratio").unwrap_or(*n)
                };
                let ch = b.character_mut(id);
                ch.refund = ratio;
                ch.raise_refund_cap = *unlimited;
            }
            // 31D8754 ignores the virtual result. KillTokens and WithdrawTokens take a snapshot first.
            Action::Withdraw(dead, force) => {
                b.withdraw(id, *dead, *force, false);
            }
            Action::KillTokens(_, buff) | Action::WithdrawTokens(_, _, buff) => {
                let list: Vec<Id> = b.token_or_host(id).take(128).collect();
                for token in list {
                    if buff
                        .as_ref()
                        .is_some_and(|key| b.enabled_buffs(token, key, By::Anyone).next().is_none())
                    {
                        continue;
                    }
                    match &self.action {
                        Action::WithdrawTokens(dead, force, _) => {
                            b.withdraw(token, *dead, *force, false);
                        }
                        Action::KillTokens(modes, _)
                            if modes
                                .as_ref()
                                .is_none_or(|m| m.contains(&(b.unit(token).mode as i32))) =>
                        {
                            b.suicide(token, false, true)
                        }
                        _ => {}
                    }
                }
            }
            Action::First => {
                return b
                    .token_or_host(id)
                    .take(128)
                    .any(|t| b.is_rally(t) && b.character(t).first_rally);
            }
            Action::Reborn => return b.rally_reborn(id, true),
            Action::Category(cat) => {
                if !b.is_rally(id) {
                    return false;
                }
                b.switch_category(id, data.int("category").unwrap_or(*cat));
            }
            Action::Limits(linked, deploy, stack, first, second) => {
                if deploy.is_empty() || stack.is_empty() {
                    return false;
                }
                let Some(c) = b.related_card(id, *linked) else {
                    return false;
                };
                let (max, cap) = (
                    data.int(deploy).unwrap_or(*first),
                    data.int(stack).unwrap_or(*second),
                );
                let card = b.card_mut(c);
                card.max_deploy = max;
                card.max_stack = cap;
            }
            Action::Recharge(key, finish, refresh, force) => {
                let Some(c) = b.related_card(id, true) else {
                    return false;
                };
                return b.recharge(
                    c,
                    data.int(key).unwrap_or(1),
                    *finish,
                    *refresh,
                    force.then_some(true),
                );
            }
            Action::Reset(wait) => {
                let Some(c) = b.related_card(id, true) else {
                    return false;
                };
                let card = b.card_mut(c);
                card.restart();
                if !wait {
                    card.remaining = Some(Fp::default());
                }
            }
            Action::Refresh => {
                let Some(c) = b.related_card(id, true) else {
                    return false;
                };
                b.refresh_respawn(c);
            }
        }
        true
    }
}
