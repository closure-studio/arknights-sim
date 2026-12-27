use crate::engine::{
    BattleController as B, BattleEvent, Blackboard, BlackboardValue as Value, Fp, InstanceId,
    Listener,
    global::{Active, GlobalClass},
    scheduler::MAIN,
};
use crate::read::{Fields, Object, Result};
use std::sync::Arc;

pub(crate) type Reader = fn(&mut Object<'_>) -> Result<Arc<dyn GlobalClass>>;
pub(crate) struct Ordinary;
impl GlobalClass for Ordinary {}
struct Revive {
    interval: Fp,
    life: i32,
}
#[derive(Clone)]
struct Recovery {
    dying: Option<(crate::engine::PlayerSide, Fp)>,
    loss: Listener,
    rest: Listener,
}
pub(crate) fn cooperation(o: &mut Object<'_>) -> Result<Arc<dyn GlobalClass>> {
    Ok(Arc::new(Revive {
        interval: Fp::from_float(o.float("_reviveInterval")?),
        life: o.int("_reviveLifePoint")?,
    }))
}
impl GlobalClass for Revive {
    fn init(&self, b: &mut B, g: &mut Active) {
        let uid = g.uid;
        let interval = self.interval;
        let loss: Listener = Arc::new(move |b, (_, arg)| {
            let crate::engine::Arg::Side(side) = arg else {
                return;
            };
            if let Some(g) = b.global_mut(uid) {
                let s = g.state.get_mut::<Recovery>();
                let (first, _) = s.dying.get_or_insert((side, interval));
                s.dying = Some((*first, interval));
            }
        });
        let rest: Listener = Arc::new(move |b, _| {
            if b.mode_state
                .find::<super::mode::Cooperation>()
                .is_some_and(|s| s.resting)
            {
                if let Some(g) = b.global_mut(uid) {
                    g.state.get_mut::<Recovery>().dying = None;
                }
            }
        });
        b.events.listen(BattleEvent::LifeZero, false, &loss);
        b.events.listen(BattleEvent::Plugin(2009), false, &rest);
        g.state.add(Recovery {
            dying: None,
            loss,
            rest,
        });
    }
    fn reset(&self, b: &mut B, g: &mut Active) {
        let s = g.state.get::<Recovery>();
        b.events.forget(BattleEvent::LifeZero, &s.loss);
        b.events.forget(BattleEvent::Plugin(2009), &s.rest);
    }
    fn tick(&self, b: &mut B, uid: u32, dt: Fp) {
        let r = b.global_mut(uid).unwrap().state.get_mut::<Recovery>();
        let Some((side, time)) = r.dying.as_mut() else {
            return;
        };
        *time = *time - dt;
        if time.above(Fp::from(0)) {
            return;
        }
        let side = *side;
        r.dying = None;
        let Some(mode) = b.mode_state.find::<super::mode::Cooperation>() else {
            return;
        };
        let hp = b.game().unwrap().player(side).life_point;
        if hp > 0 {
            return;
        }
        let max = b.stage().max_life_point;
        let cap = match mode.sub {
            0 | 3 => max,
            2 | 5 => self.life,
            _ => return,
        };
        let n = (max - hp).min(cap);
        if n > 0
            && b.modify_life_point(None, n, side, false)
            && b.game().unwrap().player(side).life_point > 0
        {
            b.emit(BattleEvent::Revive, None, crate::engine::Arg::Side(side));
        }
    }
}
struct Dynamic {
    initial: Blackboard,
    keys: Vec<String>,
    pause: bool,
}
pub(crate) fn dynamic(o: &mut Object<'_>) -> Result<Arc<dyn GlobalClass>> {
    Ok(Arc::new(Dynamic {
        initial: crate::stage::effects::board(o.get("_initBlackboard")?)?,
        keys: o.words("_keysScaleWithTime")?,
        pause: o.truth("_untickInWavePostDelay")?,
    }))
}
#[derive(Clone)]
struct Danger {
    n: i32,
    max: i32,
    limits: Vec<i32>,
    next: usize,
    elapsed: Fp,
    period: Fp,
    speed: Fp,
    blocked: Vec<String>,
    wave: Listener,
}
impl Dynamic {
    fn scale(&self, bb: &Blackboard, n: i32) -> Blackboard {
        let mut scaled = bb.clone();
        for (k, v) in bb.entries() {
            if !self.keys.is_empty() && !self.keys.contains(k) {
                continue;
            }
            if let Value::Number(x) = v {
                scaled.put(k, Value::Number(x * n as f32));
            }
        }
        scaled
    }
}
impl GlobalClass for Dynamic {
    fn init(&self, b: &mut B, g: &mut Active) {
        g.quota = -1;
        g.grant_board = None;
        if b.mode.kind() != 4 {
            return;
        }
        let mut bb = self.initial.clone();
        if let Some(h) = &g.board {
            bb.assign(b.board(Some(h)));
        }
        let mut n = bb.int("init_stack_cnt").unwrap_or(0);
        let limits: Vec<_> = bb
            .text("danger_level_step_limit")
            .into_iter()
            .flat_map(|x| x.split('|'))
            .filter_map(|s| s.parse::<i32>().ok())
            .collect();
        if let Some(limit) = limits.first() {
            n = n.min(*limit);
        }
        let blocked = bb
            .text("legion_buff_blacklist")
            .into_iter()
            .flat_map(|v| v.split('|'))
            .map(str::to_owned)
            .collect();
        let uid = g.uid;
        let wave: Listener = Arc::new(move |b, _| {
            let Some(g) = b.global_mut(uid) else { return };
            let s = g.state.get_mut::<Danger>();
            if let Some(&next) = s.limits.get(s.next) {
                if s.n >= s.max {
                    s.elapsed = Fp::from(0);
                }
                s.max = next;
                s.next += 1;
            }
        });
        b.events.listen(BattleEvent::WaveWillStart, false, &wave);
        let interval = bb.number("interval").unwrap_or(-1.);
        let period = Fp::from_float(interval);
        g.state.add(Danger {
            n,
            limits,
            blocked,
            wave,
            period,
            next: 0,
            max: bb.int("max_stack_cnt").unwrap_or(-1),
            elapsed: period - Fp::from_float(bb.number("delay").unwrap_or(interval)),
            speed: Fp::from_float(bb.number("speed_scale").unwrap_or(1.)),
        });
        g.grant_board = Some(b.boards.insert(self.scale(&bb, n)));
        g.board = Some(b.boards.insert(bb));
    }
    fn verify(&self, b: &B, g: &Active, id: InstanceId) -> bool {
        !g.state
            .find::<Danger>()
            .is_some_and(|s| s.blocked.iter().any(|key| key == b.unit_key(id)))
            && g.ordinary_target(b, id)
    }
    fn mapped(&self) -> bool {
        false
    }
    fn reset(&self, b: &mut B, g: &mut Active) {
        if let Some(s) = g.state.find::<Danger>() {
            b.events.forget(BattleEvent::WaveWillStart, &s.wave);
        }
    }
    fn tick(&self, b: &mut B, uid: u32, dt: Fp) {
        if self.pause && b.scheduler(MAIN).post_delay {
            return;
        }
        let g = b.global_mut(uid).unwrap();
        let Some(s) = g.state.find_mut::<Danger>() else {
            return;
        };
        if s.n >= s.max {
            return;
        }
        s.elapsed = s.elapsed + dt * s.speed;
        if s.elapsed < s.period {
            return;
        }
        s.elapsed = s.elapsed - s.period;
        s.n = s.n.wrapping_add(1);
        let (n, board, scaled, data, grants) = (
            s.n,
            g.board.clone(),
            g.grant_board.clone().unwrap(),
            g.data.clone(),
            g.grants.clone(),
        );
        *b.boards.get_mut(&scaled) = self.scale(b.board(board.as_ref()), n);
        // 27F378C walks backwards but replaces each successful slot in place.
        for (ptr, ids) in grants.into_iter().rev() {
            for (index, old) in ids.into_iter().rev() {
                if !b.has_buff(old) {
                    continue;
                }
                b.mark_finish(old, true);
                let Some(id) = ptr.lock(b) else { continue };
                let new = b.new_buff_from_boards(id, None, &data.buffs[index], &scaled, None, None);
                let Some(g) = b.global_mut(uid) else { return };
                if let Some((_, row)) = g.grants.iter_mut().find(|(p, _)| *p == ptr) {
                    if let Some(i) = row.iter().position(|(_, buff)| *buff == old) {
                        if let Some(new) = new {
                            row[i].1 = new;
                        } else {
                            row.remove(i);
                        }
                    }
                }
            }
        }
    }
}
