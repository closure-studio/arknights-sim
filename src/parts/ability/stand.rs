//! WdslmsStandAbility (cs 1225901): the host of a group of enemies and its stands, each with the same list.
use super::action::EmptyAbility;
use crate::engine::ability::AbilityClass;
use crate::engine::action::{ActionList, BUFF, BoardRef};
use crate::engine::{BattleController, InstanceId, ObjectPtr};
use crate::entity::{AbilityRef, Assignment, States};

/// Its serialized `_isHost`.
#[derive(Debug)]
pub(crate) struct Stand(pub bool);

/// What the ability owns. Its next DoSetData clears the host and the stands, not whether it is the host.
#[derive(Clone)]
struct Group {
    is_host: bool,
    host: Option<ObjectPtr>,
    stands: Vec<ObjectPtr>,
}

/// ActionsTargetType (cs 1225927).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Members {
    Host,
    Stands,
    StandsExceptSelf,
    SelfWithHostAsSource,
}

impl AbilityClass for Stand {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&EmptyAbility(false))
    }
    fn init_state(&self, own: &mut States) {
        EmptyAbility(false).init_state(own);
        own.add(Group {
            is_host: self.0,
            host: None,
            stands: Vec::new(),
        });
    }
    /// 310FA44.
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &Assignment,
    ) {
        EmptyAbility(false).set_data(b, a, owner, data);
        let own: &mut Group = b.ability_mut(a).own.get_mut();
        own.host = None;
        own.stands.clear();
    }
}

/// TryFindFirstAttachedAbility 27BA408 and the cast to WdslmsStandAbility: only the first of the name counts.
pub(in crate::parts) fn of(
    b: &BattleController,
    id: InstanceId,
    name: Option<&str>,
) -> Option<AbilityRef> {
    let found = b.named_ability(id, name?)?;
    b.ability(&found).own.find::<Group>().map(|_| found.clone())
}
pub(in crate::parts) fn is_host(b: &BattleController, a: &AbilityRef) -> bool {
    b.ability(a).own.get::<Group>().is_host
}
pub(in crate::parts) fn host(b: &BattleController, a: &AbilityRef) -> Option<InstanceId> {
    b.ability(a).own.get::<Group>().host?.lock(b)
}
/// The stands stay in the list when they die.
pub(in crate::parts) fn count(b: &BattleController, a: &AbilityRef) -> usize {
    b.ability(a).own.get::<Group>().stands.len()
}

/// RegisterAsStand._RegistStand 3273034.
pub(in crate::parts) fn register(
    b: &mut BattleController,
    host: InstanceId,
    stand: InstanceId,
    (of_host, of_stand): (Option<&str>, Option<&str>),
) -> bool {
    let Some(main) = of(b, host, of_host).filter(|a| is_host(b, a)) else {
        return false;
    };
    let (host, stand) = (ObjectPtr::new(b, host), ObjectPtr::new(b, stand));
    let own: &mut Group = b.ability_mut(&main).own.get_mut();
    own.stands.push(stand);
    let stands = own.stands.clone();
    for &member in &stands {
        // 32732B8: the first without the ability ends the walk, and those before it keep the new list.
        let own = member.lock(b).and_then(|id| of(b, id, of_stand));
        let Some(own) = own else {
            return false;
        };
        let own: &mut Group = b.ability_mut(&own).own.get_mut();
        own.is_host = false;
        if member == stand {
            own.host = Some(host);
        }
        own.stands.clone_from(&stands);
    }
    true
}

/// RunActions 310F050: the members are chosen before the first list runs, and it succeeds without any.
pub(in crate::parts) fn run(
    b: &mut BattleController,
    a: &AbilityRef,
    members: Members,
    list: &ActionList,
    board: Option<&BoardRef>,
) {
    let owner = b.ability(a).owner;
    let own: &Group = b.ability(a).own.get();
    let (host, mut targets) = (own.host, own.stands.clone());
    match members {
        Members::Host => targets = host.into_iter().collect(),
        Members::Stands => {}
        Members::StandsExceptSelf => targets.retain(|&stand| stand != owner),
        Members::SelfWithHostAsSource => targets = vec![owner],
    }
    targets.retain(|target| target.lock(b).is_some_and(|id| b.alive(id)));
    // 310F7B0: a host that is gone leaves the list without a source, but only one with a target reads it.
    let source = match members {
        Members::SelfWithHostAsSource => host,
        _ => Some(owner),
    };
    for target in targets {
        b.within(
            |top| {
                top.ability = Some(a.clone());
                top.target = Some(target);
                top.source = source;
            },
            |b| {
                let mut snapshot = b.snapshot();
                b.run_actions(list, board, BUFF, &mut snapshot);
            },
        );
    }
}
