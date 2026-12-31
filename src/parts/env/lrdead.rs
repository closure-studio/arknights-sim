//! Mainline14LrdeadP2Manager 2927378: the front line between two sides, whose skills move it and hurt whoever stands behind it.
use super::*;
use crate::engine::{PeriodicTimer, context::AttackInfo};
use crate::entity::DamageType;
use crate::parts::target::selector::RANGED;

#[cfg(test)]
mod tests;

/// Where the line goes once lrdead is dead, and for allies far behind before (2928B60).
const BEYOND: f32 = 100.;
const NEAR: f32 = 0.5;

struct Line(Arc<Rules>);
struct Rules {
    enemy_col: f32,
    ally_col: f32,
    mark: String,
    exclude: String,
    /// `_allyStartEffectDelay`
    delay: f32,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let shown = [
        "_allyEffectKeys",
        "_enemyEffectKeys",
        "_enemyEffStartPointOffset",
        "_allyEffStartPointOffset",
        "_enemyStartEffOffset",
        "_allyCrossHitEffectKey",
        "_enemyCrossHitEffectKey",
        "_enemyStartEffectKey",
        "_allyStartEffectKey",
        "_allyOneShotStartEffectKey",
        "_allyHitEffectXAxisOffset",
        "_enemyHitEffectXAxisOffset",
        "_hitEffectZAxisOffset",
        "_crossPositionXAxisOffset",
        "_row",
    ];
    o.ignore(Unused::Battle, &shown);
    let name = "_enemyHitAllyEffectKey";
    let hit = o.word(name)?.unwrap_or_default();
    let index = load.p.unit_effects();
    if !hit.is_empty() && !index.is_some_and(|own| own.visual_on_any_unit(&hit)) {
        return Err(o.reject(name, Data("require a purely visual effect")));
    }
    if load.bb.truth("enable_damage_to_lrcore").unwrap_or(false) {
        return Err(o.reject(
            "enable_damage_to_lrcore",
            Data("require no damage to devices of the enemy (2929CA8)"),
        ));
    }
    Ok(Arc::new(Line(Arc::new(Rules {
        enemy_col: o.real("_enemyEffectStartCol")?,
        ally_col: o.real("_allyEffectStartCol")?,
        mark: o.word("_markBuffKey")?.unwrap_or_default(),
        exclude: o.word("_excludeBuffKey")?.unwrap_or_default(),
        delay: o.real("_allyStartEffectDelay")?,
    }))))
}

/// What the skills of one side do.
#[derive(Clone, Copy)]
struct Side {
    active: bool,
    count: i32,
    atk: f32,
    step: f32,
    bound: f32,
}
impl Side {
    /// `<side>_atk` with its step and bound (2927A00–2927AF0): a missing step is the base.
    fn read(board: &Blackboard, side: &str) -> Self {
        let number = |key: String| board.number(&key);
        let atk = number(format!("base_{side}_atk")).unwrap_or(0.);
        Self {
            active: false,
            count: 0,
            atk,
            step: number(format!("{side}_atk_step")).unwrap_or(atk),
            bound: number(format!("bound_{side}_atk")).unwrap_or(0.),
        }
    }
    fn trigger(&mut self) {
        self.active = true;
        self.count += 1;
    }
    /// 2929ACC, 292A318
    fn atk(&self) -> Fp {
        let atk = self.atk + self.step * (self.count - 1).max(0) as f32;
        Fp::from_float(if atk < self.bound { atk } else { self.bound })
    }
}
#[derive(Clone)]
struct State {
    rules: Arc<Rules>,
    difs: Vec<i32>,
    offsets: Vec<i32>,
    /// m_allyEffectStartCol, m_targetCenterXOffset and m_allyExceedOffset
    start: f32,
    offset: f32,
    exceed: f32,
    enemy: Side,
    ally: Side,
    to_boss: f32,
    interval: f32,
    boss_dead: bool,
    /// m_allySkillTimer while it is valid, and m_dmgTickTimer.
    line: Option<PeriodicTimer>,
    damage: PeriodicTimer,
}

fn numbers(text: Option<&str>) -> Vec<i32> {
    let parts = text.unwrap_or_default().split(['|']);
    parts.filter_map(|part| part.trim().parse().ok()).collect()
}

impl State {
    /// _UpdateEffectCrossCol 2928B60
    fn cross(&mut self) {
        let (Some(&first), Some(&last)) = (self.difs.first(), self.difs.last()) else {
            return;
        };
        if self.offsets.is_empty() {
            return;
        }
        let dif = self.ally.count - self.enemy.count;
        for (_, &offset) in self
            .difs
            .iter()
            .zip(&self.offsets)
            .filter(|(d, _)| **d == dif)
        {
            self.offset = offset as f32;
        }
        if self.boss_dead {
            self.offset = BEYOND;
        } else if dif < first {
            self.offset = if self.ally.active { NEAR } else { -BEYOND };
        } else if dif > last {
            self.offset = self.exceed;
        }
    }
    /// _ValidEntityShoulTakeDamage 292C244
    fn reaches(&self, b: &B, id: Id, ally: bool) -> bool {
        let Some(tile) = b.root_tile(id) else {
            return false;
        };
        let behind = self.start - self.offset > tile.col as f32;
        if ally {
            return behind;
        }
        self.boss_dead || self.offset == self.exceed && holds(b, id, &self.rules.mark) || !behind
    }
}
fn holds(b: &B, id: Id, key: &str) -> bool {
    let by = crate::engine::By::Anyone;
    b.enabled_buffs(id, key, by).next().is_some()
}

impl Component for Line {
    fn init(&self, b: &mut B, me: Part) {
        let system = b.environment(me.uid).unwrap();
        let board = b.board(Some(&system.board));
        let number = |key, default| board.number(key).unwrap_or(default);
        let start = number("ally_eff_start_col", self.0.ally_col);
        let difs = numbers(board.text("difs"));
        let state = State {
            // 2927880: without `difs` the offsets are not read either.
            offsets: if board.text("difs").is_some_and(|text| !text.is_empty()) {
                numbers(board.text("offsets"))
            } else {
                vec![]
            },
            difs,
            start,
            offset: 0.,
            exceed: start - self.0.enemy_col + 2.,
            enemy: Side::read(board, "enemy"),
            ally: Side::read(board, "ally"),
            to_boss: number("atk_scale_to_boss", 1.),
            interval: number("dmg_interval", 1.),
            boss_dead: false,
            line: None,
            damage: PeriodicTimer::new(Fp::from(0)),
            rules: self.0.clone(),
        };
        b.env_state(me).add(state);
    }
    /// 2928580
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let own = b.env_state(me).get_mut::<State>();
        if let Some(timer) = &mut own.line {
            timer.update(dt);
            if timer.ready() {
                own.line = None;
                own.cross();
            }
        }
        own.damage.update(dt);
        if !own.damage.ready() {
            return;
        }
        let (enemy, ally) = (own.enemy.active, own.ally.active);
        if enemy {
            enemy_to_ally(b, me);
        }
        if ally {
            ally_to_enemy(b, me);
        }
        let own = b.env_state(me).get_mut::<State>();
        own.damage = PeriodicTimer::new(Fp::from_float(own.interval));
        own.damage.restart();
    }
}
impl Manager for Line {}

fn state(b: &mut B, me: Part) -> State {
    b.env_state(me).get::<State>().clone()
}
fn hurt(b: &mut B, id: Id, (atk, kind, scale): (Fp, DamageType, f32), ignore_sp: bool) {
    let info = AttackInfo::new(atk, kind, Fp::from_float(scale));
    let mut hit = b.damage_by_atk(None, id, info, false);
    hit.apply_way = RANGED;
    hit.ignore_for_sp = ignore_sp;
    hit.add_key("lrdead");
    b.apply_modifier(id, &mut hit, false);
}
/// 29298BC over the side of the allies (29299D0). A line can move or a unit leave while the others are hurt, but the manager itself changes only with a skill.
fn enemy_to_ally(b: &mut B, me: Part) {
    let characters = b.tables().of_side(BattleSide::Ally).to_vec();
    for id in characters {
        // _ValidateCharacter 292C138
        let valid = b.is_character(id) && {
            let c = b.character(id);
            c.unit.inited && !c.unit.dummy && c.category == 1
        };
        let own = state(b, me);
        if valid && own.reaches(b, id, true) {
            hurt(b, id, (own.enemy.atk(), DamageType::Arts, 1.), false);
        }
    }
}
/// 292A104 over the side of the enemy (292A218).
fn ally_to_enemy(b: &mut B, me: Part) {
    let enemies = b.tables().of_side(BattleSide::Enemy).to_vec();
    for id in enemies {
        let own = state(b, me);
        // _ValidateEnemy 292C3B0
        let valid =
            b.is_enemy(id) && b.unit(id).inited && b.alive(id) && !holds(b, id, &own.rules.exclude);
        if valid && own.reaches(b, id, false) {
            let marked = holds(b, id, &own.rules.mark);
            let scale = if marked { own.to_boss } else { 1. };
            hurt(b, id, (own.ally.atk(), DamageType::Pure, scale), true);
        }
    }
}

/// TriggerSkill 292A580 of the environment `key`: the line follows a skill of an ally only after a delay.
pub(in crate::parts) fn trigger(b: &mut B, key: &str, by_boss: bool) {
    let Some(own) = b.manager_state::<State>(key) else {
        return;
    };
    if by_boss {
        own.enemy.trigger();
        own.cross();
    } else {
        own.ally.trigger();
        let mut timer = PeriodicTimer::new(Fp::from_float(own.rules.delay));
        timer.restart();
        own.line = Some(timer);
    }
}
/// LrdeadDead 292A890
pub(in crate::parts) fn boss_died(b: &mut B, key: &str) {
    if let Some(own) = b.manager_state::<State>(key) {
        own.boss_dead = true;
        own.cross();
    }
}
