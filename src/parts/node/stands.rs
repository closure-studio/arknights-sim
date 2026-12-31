//! The nodes of chapter 12 (cs 727957-728092) that ask or change a WdslmsStandAbility.
use super::{Site, list, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, BlackboardValue::Number, By, Fp};
use crate::parts::ability::stand::{self, Members};
use crate::read::{Object, Result, Rule::Data, Unused};

type Node = Result<Box<dyn ActionNode>>;

#[derive(Debug)]
enum Rewrite {
    /// The key that takes the product.
    Stands(String),
    /// The buff of the host whose stack it takes.
    HostStack(String),
    None,
}

#[derive(Debug)]
enum Action {
    HasStands,
    IsHost,
    Rewrite(String, Rewrite),
    Run(Members, ActionList),
}

#[derive(Debug)]
struct Stands {
    who: ActionTargetType,
    ability: Option<String>,
    action: Action,
}

fn node(o: &mut Object<'_>, action: Action) -> Node {
    Ok(Box::new(Stands {
        who: target(o, "_sourceType")?,
        ability: optional_key(o, "_abilityName")?,
        action,
    }))
}

/// CheckHasStands 3272288.
pub(in crate::parts) fn has_stands(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    node(o, Action::HasStands)
}

/// IsHostML12 3272568.
pub(in crate::parts) fn is_host(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    node(o, Action::IsHost)
}

/// ModifyBlackboardMainline12 327282C.
pub(in crate::parts) fn rewrite(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let key = optional_key(o, "_blackboardKey")?.unwrap_or_default();
    let how = if o.bool("_viaStandsCount")? {
        o.ignore(Unused::Native, &["_viaHostBuffStackCount", "_hostBuffID"]);
        Rewrite::Stands(o.string("_rewriteBlackboardKey")?.into())
    } else {
        o.ignore(Unused::Native, &["_rewriteBlackboardKey"]);
        if o.bool("_viaHostBuffStackCount")? {
            Rewrite::HostStack(o.string("_hostBuffID")?.into())
        } else {
            o.ignore(Unused::Native, &["_hostBuffID"]);
            Rewrite::None
        }
    };
    node(o, Action::Rewrite(key, how))
}

/// RunActionsToWdslmAbilityTarget 3273540.
pub(in crate::parts) fn run(o: &mut Object<'_>, site: &mut Site<'_, '_>) -> Node {
    let members = one_of(
        o,
        "_actionTargetType",
        &[
            ("HOST", Members::Host),
            ("STANDS", Members::Stands),
            ("STANDS_EXCEPT_SELF", Members::StandsExceptSelf),
            ("SELF_WITH_HOST_AS_SOURCE", Members::SelfWithHostAsSource),
        ],
        Data("require an ActionsTargetType"),
    )?;
    let actions = o.get("_actionsToTarget")?;
    let actions = if actions.value.is_null() {
        ActionList::default()
    } else {
        list(actions, &mut site.nested(false))?
    };
    node(o, Action::Run(members, actions))
}

impl ActionNode for Stands {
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
        let name = self.ability.as_deref();
        let own = b.action_target(s, self.who);
        let Some(own) = own.and_then(|id| stand::of(b, id, name)) else {
            return false;
        };
        match &self.action {
            Action::HasStands => stand::count(b, &own) > 0,
            Action::IsHost => stand::is_host(b, &own),
            Action::Run(_, actions) if actions.is_empty() => false,
            Action::Run(members, actions) => {
                stand::run(b, &own, *members, actions, board);
                true
            }
            Action::Rewrite(key, _) if key.is_empty() => false,
            Action::Rewrite(_, Rewrite::None) => false,
            Action::Rewrite(key, Rewrite::Stands(to)) => {
                if board.is_none() {
                    return false;
                }
                // 3272A34: a stand counts by the ability of its host, and as none without it.
                let own = if stand::is_host(b, &own) {
                    Some(own)
                } else {
                    let host = stand::host(b, &own);
                    host.and_then(|id| stand::of(b, id, name))
                };
                let count = own.map_or(0, |own| stand::count(b, &own));
                let value = b.fp(board, key, 0.) * Fp::from(count as i32);
                b.write(board, to, Number(value.as_float()));
                true
            }
            Action::Rewrite(key, Rewrite::HostStack(buff)) => {
                // 3272AC8: a host without the buff leaves the key as it is.
                let host = stand::host(b, &own);
                let Some(host) =
                    host.filter(|&id| b.enabled_buffs(id, buff, By::Anyone).next().is_some())
                else {
                    return false;
                };
                let stack = b.stack_of(host, buff, By::Anyone, false);
                b.write(board, key, Number(stack as f32));
                true
            }
        }
    }
}

/// RegisterAsStand 3272D14.
#[derive(Debug)]
struct Register {
    who: ActionTargetType,
    of_host: Option<String>,
    of_stand: Option<String>,
    /// `hostId`, with `useIdToFindHost`.
    host: Option<String>,
}

pub(in crate::parts) fn register(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let host = if o.bool("useIdToFindHost")? {
        Some(o.string("hostId")?.into())
    } else {
        o.ignore(Unused::Native, &["hostId"]);
        None
    };
    Ok(Box::new(Register {
        who: target(o, "_source")?,
        of_host: optional_key(o, "_hostAbilityName")?,
        of_stand: optional_key(o, "_standAbilityName")?,
        host,
    }))
}

impl ActionNode for Register {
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
        let Some(me) = b.action_target(s, self.who).filter(|&id| b.is_enemy(id)) else {
            return false;
        };
        let names = (self.of_host.as_deref(), self.of_stand.as_deref());
        let host_uid = b.enemy(me).host_uid;
        let enemies = b.tables().of_type(true).to_vec();
        for id in enemies {
            if !b.alive(id) {
                continue;
            }
            // 3272FB8 asks the name of the object, which is that of its prefab. One whose name does not match
            // can still be the host by its UID.
            let named = self.host.as_ref();
            let named = named.is_some_and(|part| b.unit_key(id).contains(part.as_str()));
            if (named || b.instance_uid(id) == host_uid) && stand::register(b, id, me, names) {
                break;
            }
        }
        true
    }
}
