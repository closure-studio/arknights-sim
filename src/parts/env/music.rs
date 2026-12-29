//! Act29SideManager (cs 66317): a stage changes its music by a plan, until a boss takes it over. The portals open one
//! after another.
use super::*;
use crate::engine::{Arg, PeriodicTimer};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mood {
    None,
    Enthusiastic,
    Depressed,
}
#[derive(Clone)]
struct Plan {
    /// The first one only says how long the stage waits: it always starts without a mood.
    stages: Vec<(Mood, Fp)>,
    /// How long the mood of a stage lasts.
    lasts: Vec<Fp>,
    portal: Fp,
    open: Arc<BuffData>,
}
#[derive(Clone)]
struct Music {
    mood: Mood,
    /// What a boss has asked for last.
    asked: Mood,
    by_boss: bool,
    stage: usize,
    next: PeriodicTimer,
    /// None if it is not valid. That of a boss is another one.
    fades: Option<PeriodicTimer>,
    boss: Option<PeriodicTimer>,
    portal: PeriodicTimer,
    portals: Vec<ObjectPtr>,
    open: usize,
}
fn waits(period: Fp) -> PeriodicTimer {
    let mut own = PeriodicTimer::new(period.max(Fp::from(0)));
    own.restart();
    own
}
/// PeriodicTimer.isValid 3E6E8EC after Reset 3E6EC4C.
fn valid(period: Fp) -> Option<PeriodicTimer> {
    period.above(Fp::from(0)).then(|| waits(period))
}

/// _ProcessBlackboard 282A90C goes through the entries in their order, of which several share a key.
pub(crate) fn music(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let (mut stages, mut lasts, mut portal) = (Vec::new(), Vec::new(), Fp::from(0));
    for (key, value) in load.bb.entries() {
        let mood = match key.as_str() {
            "none" => Some(Mood::None),
            "enthusiastic" => Some(Mood::Enthusiastic),
            "depressed" => Some(Mood::Depressed),
            "duration_audio_buff" | "duration_portal_active" => None,
            _ => continue,
        };
        let number = match value {
            BlackboardValue::Number(number) if crate::parts::buff::in_range(*number) => *number,
            _ => return Err(o.reject(key, Data("require a number within FP range"))),
        };
        let time = Fp::from_float(number);
        match mood {
            Some(mood) => {
                stages.push((mood, time));
                if mood == Mood::None {
                    lasts.push(Fp::from(-1));
                }
            }
            None if key == "duration_audio_buff" => lasts.push(time),
            None => portal = time,
        }
    }
    let open = load.buff(o, "_portalTrapsActiveBuff")?;
    o.ignore(Unused::Battle, &["_enthuCamEff", "_depressedCamEff"]);
    Ok(Arc::new(Plan {
        stages,
        lasts,
        portal,
        open,
    }))
}
impl Manager for Plan {}
impl Component for Plan {
    /// 282A4C4
    fn init(&self, b: &mut B, me: Part) {
        let first = self.stages.first().map_or(Fp::from(0), |stage| stage.1);
        b.env_state(me).add(Music {
            mood: Mood::None,
            asked: Mood::None,
            by_boss: false,
            stage: 0,
            next: waits(first),
            fades: None,
            boss: None,
            portal: waits(self.portal),
            portals: Vec::new(),
            open: 0,
        });
        // 282C740
        let born = move |b: &mut B, (id, _): (Option<Id>, Arg)| {
            let trap = id.filter(|&id| b.is_character(id));
            let is = |id| b.character_data(id).member.character == "trap_136_portlexi";
            if let Some(id) = trap.filter(|&id| is(id)) {
                let trap = ObjectPtr::new(b, id);
                b.env_state(me).get_mut::<Music>().portals.push(trap);
            }
        };
        b.env_listen(me.uid, BattleEvent::UnitBorn, Arc::new(born));
        let own = self.clone();
        let start = move |b: &mut B, _: (Option<Id>, Arg)| own.open_portal(b, me);
        b.env_listen(me.uid, BattleEvent::GameStart, Arc::new(start));
    }
    /// 282B2A0
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let own = b.env_state(me).get_mut::<Music>();
        own.portal.update(dt);
        if own.portal.ready() {
            own.open += 1;
            if own.open >= own.portals.len() {
                own.open = 0;
            }
            own.portal.restart();
            self.open_portal(b, me);
        }
        let own = b.env_state(me).get_mut::<Music>();
        let expires = |timer: &mut Option<PeriodicTimer>| {
            timer.as_mut().is_some_and(|timer| {
                timer.update(dt);
                timer.ready()
            })
        };
        if own.by_boss {
            if expires(&mut own.boss) {
                own.mood = Mood::None;
            }
            return;
        }
        own.next.update(dt);
        let mut fades = expires(&mut own.fades);
        if own.next.ready() {
            own.stage += 1;
            if let Some(&(mood, time)) = self.stages.get(own.stage) {
                own.mood = mood;
                own.next = waits(time);
                // 282BD58
                if let Some(&time) = self.lasts.get(own.stage) {
                    own.fades = valid(time);
                    fades = false;
                }
            }
        }
        if fades {
            own.fades = None;
            own.mood = Mood::None;
        }
    }
}
impl Plan {
    /// 282B8A8
    fn open_portal(&self, b: &mut B, me: Part) {
        let own = b.env_state(me).get_mut::<Music>();
        let (portals, open) = (own.portals.clone(), own.open);
        for (i, portal) in portals.into_iter().enumerate() {
            let Some(id) = portal.lock(b) else {
                continue;
            };
            if i == open {
                let board = b.environment(me.uid).map(|env| env.board.clone());
                let board = self.open.join(b.board(board.as_ref()));
                b.create_buff((id, None), &self.open, board, None, None);
            } else {
                b.remove_buffs(id, &self.open.key, None);
            }
        }
    }
}

/// What a node asks the manager for.
#[derive(Debug)]
pub(crate) enum Switch {
    /// MuteAll 282C434
    Mute,
    /// SwitchAudioTypeManually 282C0C0
    Turn,
    /// SwitchAudioByBoss 282C150 for this long. Without a mood it is the opposite of the last one.
    Boss {
        mood: Option<Mood>,
        first: bool,
        time: Fp,
    },
}
fn opposite(mood: Mood) -> Mood {
    match mood {
        Mood::None => Mood::None,
        Mood::Enthusiastic => Mood::Depressed,
        Mood::Depressed => Mood::Enthusiastic,
    }
}
impl B {
    pub(crate) fn mood(&self, key: &str) -> Option<Mood> {
        Some(self.env(key)?.find::<Music>()?.mood)
    }
    /// Whether the environment `key` has such a manager.
    pub(crate) fn change_mood(&mut self, key: &str, change: Switch) -> bool {
        let Some(own) = self.manager_state::<Music>(key) else {
            return false;
        };
        match change {
            Switch::Mute => {
                (own.by_boss, own.boss, own.mood) = (true, None, Mood::None);
            }
            Switch::Turn => own.mood = opposite(own.mood),
            Switch::Boss { mood, first, time } => {
                own.by_boss |= first;
                own.asked = mood.unwrap_or(opposite(own.asked));
                (own.mood, own.boss) = (own.asked, valid(time));
            }
        }
        true
    }
}
#[cfg(test)]
mod tests;
