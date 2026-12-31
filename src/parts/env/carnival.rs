//! Act38SideBattleManager. The immutable preset and the battle's counters have different lifetimes.
use super::*;
use crate::engine::{CoroutineId, Direct, PlayerSide, RangeRow};
use crate::parts::mode::{Firework, Inputs};
use crate::stage::{
    map::MotionMode,
    route::{RouteData, RouteRef},
};

const START: &str = "event_on_carnival_start";
const FINISH: &str = "event_on_carnival_finish";

#[derive(Clone)]
pub(crate) struct Preset {
    pub env: String,
    pub trap: String,
    training: bool,
    side: i32,
}
impl Preset {
    // 283A7E4/7FC/828/924: training uses the board even with a nonempty animal.
    fn animal<'a>(&self, input: &'a Inputs) -> Option<&'a Firework> {
        input
            .firework
            .as_ref()
            .filter(|v| !self.training && !v.animal_id.is_empty())
    }
    pub(crate) fn side(&self, input: &Inputs) -> i32 {
        self.animal(input).map_or(self.side, |v| v.side)
    }
}
struct Carnival {
    preset: Preset,
    boss: String,
    delay: f32,
    level: i32,
    range: Option<String>,
    grids: Vec<Grid>,
    won: Vec<Arc<BuffData>>,
    lost: Vec<Arc<BuffData>>,
    weak: Vec<Arc<BuffData>>,
}

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    // 283A694, 283A6FC–888. Story commands cannot be synthesized from a board.
    let boss = o
        .word("_bossId")?
        .ok_or_else(|| o.reject("_bossId", Data("require the carnival boss id")))?;
    // 283A7C4: without a story the two dialogs do not play either (283CF04, 283CBD0).
    if load.bb.text("story").is_some_and(|s| !s.is_empty()) {
        for key in ["story", "dialog_before_battle", "dialog_after_battle"] {
            let story = load.bb.text(key).filter(|s| !s.is_empty());
            load.effects.stories.extend(story.map(str::to_owned));
        }
    }
    let preset = Preset {
        env: load.key.into(),
        trap: o.string("_fireworkTrapId")?.into(),
        training: load.bb.truth("enemy_level_type").unwrap_or(false),
        side: load
            .bb
            .int("side")
            .unwrap_or(o.int("_defaultFireworkType")?),
    };
    let level = load
        .bb
        .int("rarity")
        .unwrap_or(o.int("_defaultFireworkLevel")?);
    let index = load
        .bb
        .int("override_key")
        .unwrap_or(o.int("_defaultFireworkRangeIndex")?);
    let range = o
        .words("_defaultRangeIdList")?
        .get(index as usize)
        .filter(|s| !s.is_empty())
        .cloned();
    let delay = o.real("_timeToRespawnFirework")?;
    if !(0.0..2147483648.).contains(&delay) {
        return Err(o.reject(
            "_timeToRespawnFirework",
            Data("require nonnegative fixed time"),
        ));
    }
    // 283DDCC/DE24 and 283DBD4: native 7x7, top row first, only ASCII '1'.
    let rows = o.words("_defaultFireworkRangeData")?;
    if rows.len() != 7 || rows.iter().any(|row| row.chars().count() != 7) {
        return Err(o.reject(
            "_defaultFireworkRangeData",
            Data("require a 7 by 7 firework pattern"),
        ));
    }
    let mut grids = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        for (c, ch) in row.chars().enumerate() {
            if ch == '1' {
                grids.push(Grid {
                    row: 3 - r as i32,
                    col: c as i32 - 3,
                });
            }
        }
    }
    o.ignore(
        Unused::Battle,
        &[
            "_fireEnemyId",
            "_minClearDistance",
            "_minFireOffset",
            "_fireworkCamEff",
            "_tileEffectKey",
            "_color",
            "_colorTweenDuration",
        ],
    );
    let won = load.buffs(o, "_winFireworkBuffs")?;
    let lost = load.buffs(o, "_lostFireworkBuffs")?;
    let weak = load.buffs(o, "_winBossBuffs")?;
    load.effects.firework = Some(preset.clone());
    Ok(Arc::new(Carnival {
        preset,
        boss,
        delay,
        level,
        range,
        grids,
        won,
        lost,
        weak,
    }))
}

#[derive(Clone, Default)]
pub(crate) struct State {
    pub side: i32,
    pub level: i32,
    pub fun: bool,
    pub range: Option<String>,
    pub pattern: RangeRow,
    boss_level: bool,
    boss: Option<ObjectPtr>,
    trap: Option<ObjectPtr>,
    route: Option<RouteRef>,
    spawn: Option<(usize, Grid)>,
    kills: [u32; 2],
    boss_leads: bool,
    bonus: bool,
    penalty: bool,
    started: bool,
    reset: Option<CoroutineId>,
}
impl State {
    // 283B9E8/BA0C: a tie does not change the previous leader.
    pub(crate) fn killed(&mut self, boss: bool) {
        let i = usize::from(boss);
        self.kills[i] += 1;
        if self.kills[i] > self.kills[1 - i] {
            self.boss_leads = boss;
        }
    }
}
fn state(b: &mut B, me: Part) -> &mut State {
    b.env_state(me).get_mut::<State>()
}

impl Component for Carnival {
    fn init(&self, b: &mut B, me: Part) {
        let input = &b.game().unwrap().inputs;
        let animal = self.preset.animal(input);
        let board = b.board(Some(&b.environment(me.uid).unwrap().board));
        let own = State {
            side: self.preset.side(input),
            level: animal.map_or(self.level, |a| a.level),
            range: animal.is_none().then(|| self.range.clone()).flatten(),
            pattern: RangeRow::new(animal.map_or(&self.grids, |a| &a.grids).clone()),
            boss_level: board.truth("level").unwrap_or(false),
            fun: board.truth("skill_level").unwrap_or(false),
            ..Default::default()
        };
        b.env_state(me).add(own);
        let trap = self.preset.trap.clone();
        let boss = self.boss.clone();
        // 283A354/DC/464: listeners belong to this environment.
        b.env_listen(
            me.uid,
            BattleEvent::Playing, // 283A354: event 2 (26F0924), after the first scheduler advance.
            Arc::new(move |b, _| start(b, me, &trap)),
        );
        b.env_listen(
            me.uid,
            BattleEvent::UnitBorn,
            Arc::new(move |b, (id, _)| {
                if let Some(id) = id.filter(|&id| b.is_enemy(id) && b.unit_key(id) == boss) {
                    state(b, me).boss = Some(ObjectPtr::new(b, id));
                }
            }),
        );
        b.env_listen(
            me.uid,
            BattleEvent::GameOver,
            Arc::new(move |b, _| release(b, me)),
        );
    }
    fn destroy(&self, b: &mut B, me: Part) {
        release(b, me);
    }
}

// 283BAD4/283C388–7B4: first tile in line order, then first matching card of the default deck.
fn start(b: &mut B, me: Part, key: &str) {
    let Some((_, at)) = b
        .all_tiles()
        .filter_map(|at| {
            let n = b.tile(at).board.int("line_inedex")?;
            (n >= 0).then_some((n, at))
        })
        .min_by_key(|&(n, _)| n)
    else {
        return;
    };
    let Some(data) = b
        .hand(PlayerSide::Default)
        .find(|&c| b.card_data(c).member.character == key)
        .map(|c| b.card(c).data)
    else {
        return;
    };
    let mut path = RouteData::new(MotionMode::Walk, at, at);
    path.every_checkpoint = true;
    path.move_and_wait(f32::from_bits(0x4f000000));
    path.checkpoints[0].kind = 8;
    let route = b.runtime_extra_route(at, path);
    let s = state(b, me);
    s.route = Some(route);
    s.spawn = Some((data, at));
    reset(b, me);
}
// 283D4F0–6D0: only a successful replacement after the first one notifies executors.
fn reset(b: &mut B, me: Part) {
    let s = state(b, me);
    s.reset = None;
    let Some((data, at)) = s.spawn else { return };
    s.kills = [0; 2];
    s.boss_leads = true;
    let id = b.create_runtime_instance(
        data,
        at,
        0,
        PlayerSide::Default,
        Direct {
            force: false,
            check_build: false,
            preset: false,
            skip_preprocess: true,
            allegiance: Some(BattleSide::Ally),
        },
    );
    let trap = id.map(|id| ObjectPtr::new(b, id));
    let s = state(b, me);
    s.trap = trap;
    if trap.is_some() && std::mem::replace(&mut s.started, true) {
        b.change_env(
            me.uid,
            Change {
                name: FINISH,
                ..Default::default()
            },
        );
    }
}
fn release(b: &mut B, me: Part) {
    let s = std::mem::take(state(b, me));
    if let Some(task) = s.reset {
        b.stop_battle_coroutine(task);
    }
    if let Some((_, g)) = s.spawn {
        b.routes_mut().runtime_extra.remove(&(g.row, g.col));
    }
}
fn grant(b: &mut B, me: Part, target: Id, buffs: &[Arc<BuffData>]) {
    for buff in buffs {
        let Some(env) = b.environment(me.uid) else {
            return;
        };
        let board = buff.join(b.board(Some(&env.board)));
        b.create_buff((target, None), buff, board, None, None);
    }
}
impl Manager for Carnival {
    fn route(&self, b: &B, me: Part) -> Option<RouteRef> {
        b.environment(me.uid)?.find::<State>()?.route.clone()
    }
    fn firework_level(&self, b: &B, me: Part) -> Option<i32> {
        Some(b.environment(me.uid)?.find::<State>()?.level)
    }
    // 283AFC4/283B03C/94, 283B264–40C, 283B7FC–944.
    fn trigger(
        &self,
        b: &mut B,
        me: Part,
        name: Option<&str>,
        source: Option<Id>,
        _: Option<&BoardRef>,
    ) {
        if source.is_none() {
            return;
        }
        match name {
            Some(START) => {
                let Some(trap) = state(b, me).trap.and_then(|p| p.lock(b)) else {
                    return;
                };
                b.switch_ability_mode(trap, 1, false, true, false);
                if std::mem::take(&mut state(b, me).bonus) {
                    grant(b, me, trap, &self.won);
                }
                if std::mem::take(&mut state(b, me).penalty) {
                    grant(b, me, trap, &self.lost);
                }
            }
            Some(FINISH) => {
                let s = state(b, me);
                let boss = s.boss.filter(|_| s.boss_level);
                if let Some(id) = boss.and_then(|p| p.lock(b)) {
                    if state(b, me).boss_leads {
                        state(b, me).penalty = true;
                    } else {
                        grant(b, me, id, &self.weak);
                        state(b, me).bonus = true;
                    }
                }
                if let Some(old) = state(b, me).reset.take() {
                    b.stop_battle_coroutine(old);
                }
                let task = b.invoke_async_fixed_seconds(None, move |b| reset(b, me), self.delay);
                state(b, me).reset = Some(task);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{managers, neighbours, node, run};
    use super::*;
    const KEY: &str = "env_020_act38side";
    #[test]
    fn r4_b1_first_wave_precedes_firework_allocation() {
        use crate::stage::{Input, Run, prefab::shipped::LEVEL_INPUTS};
        use crate::trace::Event;
        let run = Run::load(
            &super::super::tests::DATA,
            "act38side_01",
            &LEVEL_INPUTS,
            &Input::default(),
        )
        .unwrap();
        let mut b = B::new(1);
        b.record_trace();
        b.start_game(Arc::new(run));
        let rows = b.trace().unwrap();
        let trap = rows
            .iter()
            .find_map(|r| match &r.event {
                Event::Deploy { uid, character, .. } if character == "trap_186_cnvfwks" => {
                    Some(*uid)
                }
                _ => None,
            })
            .unwrap();
        let wave = rows
            .iter()
            .position(|r| matches!(r.event, Event::Wave { .. }))
            .unwrap();
        let allocated = rows
            .iter()
            .position(|r| matches!(r.event, Event::Allocate { uid, .. } if uid == trap))
            .unwrap();
        assert!(wave < allocated, "wave {wave}, trap allocation {allocated}");
    }
    #[test]
    fn r4_b1_only_a_fun_level_loses_on_owner_finish() {
        let list = node("trap_cnvfwks[mark]", "Act38SideCheckFunLevelLost", &[]).unwrap();
        for fun in [false, true] {
            let board = [("skill_level", BlackboardValue::Number(u8::from(fun) as f32))];
            let (mut b, id, _) = neighbours(managers(KEY, &board).unwrap(), |_| {});
            assert!(run(&mut b, id, &list, &[]).0);
            assert_eq!(
                b.game().unwrap().result(),
                fun.then_some(crate::engine::GameResult::Lose)
            );
        }
    }
    #[test]
    fn r4_b1_firework_type_precedes_the_level_test() {
        use serde_json::json;
        let check = |fields: &[(&str, serde_json::Value)]| {
            node(
                "trap_cnvfwks[attack]",
                "Act38SideFilterFireworkCondition",
                fields,
            )
            .unwrap()
        };
        let red = check(&[]);
        let both = check(&[("_checkLevel", json!(true)), ("_fireworkLevel", json!(1))]);
        let level = check(&[("_checkType", json!(false)), ("_checkLevel", json!(true))]);
        for (side, expected) in [(0., true), (1., false)] {
            let (mut b, id, _) = neighbours(
                managers(KEY, &[("side", BlackboardValue::Number(side))]).unwrap(),
                |_| {},
            );
            assert_eq!(run(&mut b, id, &red, &[]).0, expected);
            assert_eq!(run(&mut b, id, &both, &[]).0, expected);
            assert!(run(&mut b, id, &level, &[]).0);
            b.remove_env(KEY);
            assert!(!run(&mut b, id, &level, &[]).0);
        }
    }
    #[test]
    fn r4_b1_kill_credit_keeps_the_last_strict_lead() {
        let class = "Act38SideLogKilled";
        let ally = node("trap_cnvfwks[route]", class, &[]).unwrap();
        let boss = node(
            "trap_cnvfwks[route]",
            class,
            &[("_isKilledByBoss", true.into())],
        )
        .unwrap();
        let (mut b, id, _) = neighbours(managers(KEY, &[]).unwrap(), |_| {});
        for (credit, leader) in [(&boss, true), (&ally, true), (&ally, false), (&boss, false)] {
            assert!(run(&mut b, id, credit, &[]).0);
            assert_eq!(b.manager_state::<State>(KEY).unwrap().boss_leads, leader);
        }
        assert_eq!(b.manager_state::<State>(KEY).unwrap().kills, [2, 2]);
    }
    #[test]
    fn r4_b1_carnival_uses_the_shipped_pattern_and_board_override() {
        for (board, expected) in [
            (vec![], 2),
            (vec![("side", BlackboardValue::Number(1.))], 1),
        ] {
            let (mut b, _, _) = neighbours(managers(KEY, &board).unwrap(), |_| {});
            let s = b.manager_state::<State>(KEY).unwrap();
            assert_eq!(s.side, expected);
            assert_eq!(s.pattern.tiles.len(), 5);
            assert!(s.pattern.tiles.contains(&Grid { row: 1, col: 0 }));
            s.killed(false);
            s.killed(true);
            assert!(!s.boss_leads);
            s.killed(true);
            assert!(s.boss_leads);
        }
    }
}
