use super::{damage::physical, targeting::in_range};
use crate::{Operator, Scenario, State};
pub(crate) fn resolve(
    s: &mut State,
    stage: &Scenario,
    squad: &[Operator],
    rng: &mut u64,
    mut on_remove: impl FnMut(usize),
) {
    let frame = s.frame;
    for ([r, c, ready], &slot) in s.towers.iter_mut().zip(&s.slots) {
        if *ready > frame {
            continue;
        }
        let op = &squad[slot];

        if let Some((&id, e)) = s
            .enemies
            .iter_mut()
            .find(|(_, e)| in_range(*r, *c, e.pos, op.range))
        {
            e.hp =
                e.hp.saturating_sub(physical(op, stage.groups[e.group].defense, rng));
            *ready = frame.saturating_add(op.interval);
            if e.hp <= 0 {
                s.enemies.remove(&id);
                on_remove(id);
                s.killed += 1;
            }
        }
    }
}
