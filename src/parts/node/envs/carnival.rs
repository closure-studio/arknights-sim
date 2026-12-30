use super::*;
use crate::parts::env::carnival::State;

#[derive(Debug)]
struct Carnival {
    target: Target,
    env: String,
    action: Action,
}
#[derive(Debug)]
enum Action {
    CheckLoss,
}
fn read(o: &mut Object<'_>, action: Action) -> Node {
    Ok(Box::new(Carnival {
        target: target(o, "_targetType")?,
        env: o.string("_envSystemKey")?.into(),
        action,
    }))
}

pub(in crate::parts) fn check_loss(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    read(o, Action::CheckLoss)
}
impl ActionNode for Carnival {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if b.action_target(s, self.target).is_none() {
            return false;
        }
        let Some(manager) = b.manager_state::<State>(&self.env) else {
            return false;
        };
        match self.action {
            // 31677DC/7834/784C and 283BA90/C0: not a predicate; both paths succeed.
            Action::CheckLoss => {
                if manager.fun {
                    b.finish_game(crate::engine::GameResult::Lose, false, None);
                }
            }
        }
        true
    }
}
