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
    Type(i32),
    Level(i32),
    Present,
    Killed(bool),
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
// 3167300/318, 3167320/334, 3167358: the first enabled comparison returns immediately.
pub(in crate::parts) fn filter(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let action = if o.bool("_checkType")? {
        o.ignore(Unused::Native, &["_checkLevel", "_fireworkLevel"]);
        let colors = [("RED", 0), ("BLUE", 1), ("YELLOW", 2), ("GREEN", 3)];
        Action::Type(one_of(
            o,
            "_fireworkType",
            &colors,
            Data("require a FireworkType"),
        )?)
    } else {
        o.ignore(Unused::Native, &["_fireworkType"]);
        if o.bool("_checkLevel")? {
            Action::Level(o.int("_fireworkLevel")?)
        } else {
            o.ignore(Unused::Native, &["_fireworkLevel"]);
            Action::Present
        }
    };
    read(o, action)
}
// 31675C8/CC calls the manager only after both common gates.
pub(in crate::parts) fn killed(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let boss = o.bool("_isKilledByBoss")?;
    read(o, Action::Killed(boss))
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
            Action::Type(v) => return manager.side == v,
            Action::Level(v) => return manager.level == v,
            Action::Present => {}
            Action::Killed(boss) => manager.killed(boss),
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
