use super::registry::{ABILITIES, ENV_EXECUTORS, ENV_MANAGERS, VISUAL_ENV};
use crate::engine::{
    BattleController as B, BattleEvent, Blackboard, BlackboardValue, BoardRef, Fp,
    InstanceId as Id, ObjectPtr,
    env::{Change, Component, Executor, Manager, Part},
    scheduler::{MAIN, Pick},
};
use crate::entity::{AbilityRef, BattleSide, BuffData};
use crate::parts::{buff, node::User};
use crate::read::{Field, Fields, Object, Result, Rule::Data, Unused, every};
use crate::stage::{
    GameData, GridPosition as Grid, PrefabData, Tile,
    effects::{Effects, board},
};
use std::sync::Arc;
mod actions;
pub(crate) mod avalanche;
pub(super) mod balloon;
pub(crate) mod carnival;
pub(crate) mod dream;
pub(crate) mod gems;
pub(super) mod kingdom;
pub(super) mod lrdead;
pub(super) mod mainline17;
pub(crate) mod music;
pub(crate) mod paint;
pub(crate) mod pollute;
pub(crate) mod rope;
pub(super) mod rush;
pub(crate) mod shadow;
pub(crate) mod shooting;
mod sight;
pub(crate) mod stone;
#[cfg(test)]
mod tests;
pub(super) mod trench;
pub(crate) mod view;
pub(crate) use actions::{buff_tiles, global_actions, on_tile, tile_actions, unit_actions};
pub(crate) use sight::{TILE_INFO, maker, sight_manager};
pub(crate) const FIRE_RAIN: &str = "env_051_oxi_fire_rain_slot";

// 26F0D7C: the manager may disappear or change level between animation requests.
pub(crate) fn firework(key: String, level: i32) -> impl Fn(&B) -> bool {
    move |b| {
        b.env(&key)
            .and_then(|s| s.query(|m, p| m.firework_level(b, p)))
            == Some(level)
    }
}
pub(crate) type ManagerReader = fn(&mut Object<'_>, &mut Load<'_>) -> Result<Arc<dyn Manager>>;
pub(crate) type ExecutorReader = fn(&mut Object<'_>, &mut Load<'_>) -> Result<Arc<dyn Executor>>;
pub(crate) struct Load<'a> {
    key: &'a str,
    ability: Option<usize>,
    data: &'a GameData,
    p: &'a PrefabData,
    effects: &'a mut Effects,
    bb: &'a Blackboard,
}
impl Load<'_> {
    fn compile(&mut self, o: &Object<'_>, from: &[buff::Request]) -> Result<Vec<Arc<BuffData>>> {
        let user = User {
            log: o.field.log,
            file: o.field.file,
            path: &o.field.path,
        };
        let (data, p) = (self.data, self.p);
        self.effects.compile(data, p, user, self.bb, from, o)
    }
    /// The BuffData in the field `name`, or each of the list there.
    fn buff(&mut self, o: &mut Object<'_>, name: &'static str) -> Result<Arc<BuffData>> {
        let mut request = None;
        o.below(name, &mut |f| {
            request = Some(buff::request(f, |_, _| {})?);
            Ok(())
        })?;
        let request = request.expect("it has been read");
        Ok(self.compile(o, &[request])?.remove(0))
    }
    fn buffs(&mut self, o: &mut Object<'_>, name: &'static str) -> Result<Vec<Arc<BuffData>>> {
        let mut requests = vec![];
        o.each(name, &mut |f| {
            requests.push(buff::request(f, |_, _| {})?);
            Ok(())
        })?;
        self.compile(o, &requests)
    }
}
pub(crate) struct Env {
    pub key: String,
    pub side: BattleSide,
    pub defaults: Blackboard,
    pub input: Blackboard,
    pub managers: Vec<Arc<dyn Manager>>,
    pub executors: Vec<(bool, Arc<dyn Executor>)>,
    pub release: Option<fn(&B, &BoardRef) -> bool>,
}
impl Env {
    pub(crate) fn read(
        (data, p, effects): (&GameData, &PrefabData, &mut Effects),
        log: &crate::read::Log,
        key: &str,
        input: Blackboard,
    ) -> Result<Self> {
        let (file, scripts) = p.scripts(log, crate::stage::AssetKind::EnvSystem, key)?;
        let system = scripts
            .iter()
            .position(|c| c.name == "GlobalEnvSystem")
            .ok_or_else(|| {
                Field::root(log, file, &scripts[0].fields).unregistered(&scripts[0].name)
            })?;
        let mut root = scripts[system].object(log, file)?;
        let defaults = board(root.get("_blackboard")?)?;
        let mut life = root.get("_lifeTimeSetting")?.object()?;
        life.ignore(Unused::Native, &["allowAutoLoad"]);
        let release = life.get("autoReleaseBehaviour")?;
        release.require(
            release.value["m_PathID"] == 0 && release.value["m_FileID"] == 0,
            Data("require null auto release behaviour"),
        )?;
        life.close();
        let mut bb = defaults.clone();
        bb.assign(&input);
        let mut load = Load {
            key,
            ability: None,
            data,
            p,
            effects,
            bb: &bb,
        };
        let mut managers = vec![];
        let mut executors = vec![];
        let mut unbound = vec![];
        for (i, script) in scripts.iter().enumerate() {
            let class = script.name.as_str();
            if i == system || VISUAL_ENV.contains(&class) {
                continue;
            }
            let mut item = script.object(log, file)?;
            if let Some(read) = super::find(ENV_EXECUTORS, class) {
                let allow = item.truth("_allowNotAliveTarget")?;
                executors.push((allow, read(&mut item, &mut load)?));
            } else if let Some(read) = super::find(ENV_MANAGERS, class) {
                managers.push(read(&mut item, &mut load)?);
            } else {
                unbound.push((i, item.field, class));
                continue;
            }
            item.close();
        }
        // A manager's referenced ability may precede the manager in the hierarchy.
        let unbound = unbound
            .into_iter()
            .filter(|own| Some(own.0) != load.ability);
        // An ability that nothing refers to belongs to what is missing, if anything is.
        let (abilities, others): (Vec<_>, Vec<_>) =
            unbound.partition(|own| super::find(ABILITIES, own.2).is_some());
        for missing in [others, abilities] {
            every(missing.into_iter().map(|(_, field, class)| {
                let refused = field.unregistered(class);
                Effects::inventory((data, p), log, file, field.value);
                Err::<(), _>(refused)
            }))?;
        }
        let side = match root.int("_sideType")? {
            0 => BattleSide::Neutral,
            mask => BattleSide::from_mask(mask)
                .ok_or_else(|| root.reject("_sideType", Data("require one environment side")))?,
        };
        root.close();
        Ok(Self {
            key: key.into(),
            side,
            defaults,
            input,
            managers,
            executors,
            release: None,
        })
    }
}
pub(crate) fn prts(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let event = o.string("_prtsErrorBattleEvent")?.to_owned();
    let enemy = o.string("_prtsEnemyKey")?.to_owned();
    o.ignore(
        Unused::Battle,
        &[
            "_prtsErrorUIPlugin",
            "_prtsWriterInterval",
            "_prtsWriterMaxLine",
            "_effectOnDragTile",
            "_effectMarkDragTargetPos",
        ],
    );
    o.ignore(
        Unused::Native,
        &[
            "_prtsEnemyDragTileKey",
            "_prtsSpawnCheckDistance",
            "_enemyTrapKeyPairs",
            "_buffToPrtsWhenActionFinish",
            "_buffToPrtsWhenStartSubActionFailed",
        ],
    );
    Ok(Arc::new(Prts { event, enemy }))
}
struct Prts {
    event: String,
    enemy: String,
}
impl Manager for Prts {
    fn unsupported_enemy(&self) -> Option<&str> {
        Some(&self.enemy)
    }
}
/// 28407D0/28409E0: only boss boards change tile options or build checks.
struct Sleep;
impl Manager for Sleep {}
/// HiddenAreaManager, on boss boards alone: the tiles of each area by its key.
#[derive(Clone, Default)]
struct Hidden {
    areas: Vec<(String, Vec<Grid>)>,
    /// m_cachedOptions: what each was when it was hidden last (28894F4).
    cached: std::collections::BTreeMap<(i32, i32), Tile>,
}
/// ShowHiddenAreaByKey 28410F4: false without such an area.
pub(super) fn show_area(b: &mut B, system: &str, area: &str) -> bool {
    let Some(own) = b.env(system).and_then(|s| s.find::<Hidden>()) else {
        return false;
    };
    let Some((_, tiles)) = own.areas.iter().find(|(key, _)| key == area) else {
        return false;
    };
    let tile = |at: &Grid| (*at, own.cached[&(at.row, at.col)].clone());
    for (at, tile) in tiles.iter().map(tile).collect::<Vec<_>>() {
        b.try_tile(at, tile.clone(), true);
        // 2889948: the options come once more, now with what a device on the tile makes of them.
        b.invoke_async_fixed_seconds(
            None,
            move |b| b.refresh_options_only(at, tile.conditions, b.bottom_trap(at)),
            1.,
        );
    }
    true
}
pub(crate) fn sleep(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    o.ignore(
        Unused::Battle,
        &[
            "_tileBorderEffects",
            "_replaceShader",
            "_sleepTileColor",
            "_fadeColor",
        ],
    );
    Ok(Arc::new(Sleep))
}
impl Component for Sleep {
    fn init(&self, b: &mut B, me: Part) {
        let board = &b.environment(me.uid).unwrap().board;
        let boss = b.board(Some(board)).truth("level").unwrap_or(false);
        b.env_state(me).add(boss);
    }
    fn post_init(&self, b: &mut B, me: Part) {
        if !*b.env_state(me).get::<bool>() {
            return;
        }
        let board = &b.environment(me.uid).unwrap().board;
        let mut areas = Vec::new();
        // 2887D80–7F58: only the first nonempty group of rectangles for each key.
        for (key, value) in b.board(Some(board)).entries() {
            let BlackboardValue::String(value) = value else {
                continue;
            };
            if !key.contains("rect_") || areas.iter().any(|(k, _)| k == key) {
                continue;
            }
            let rects: Vec<_> = value.split('|').filter_map(sleep_rect).collect();
            if !rects.is_empty() {
                areas.push((key.clone(), rects));
            }
        }
        let tiles = b.all_tiles().collect::<Vec<_>>();
        let mut hidden = Hidden::default();
        for (key, rects) in areas {
            let mut own = vec![];
            for (rows, cols) in rects {
                for &at in &tiles {
                    if rows.contains(&at.row) && cols.contains(&at.col) {
                        own.push(at);
                        hidden.cached.insert((at.row, at.col), b.tile(at).clone());
                        // 2889530–53C: keep buildability, clear passability, set HIDE.
                        let mut tile = b.tile(at).clone();
                        tile.passable = 0;
                        tile.conditions = 16;
                        b.try_tile(at, tile, true);
                    }
                }
            }
            hidden.areas.push((key, own));
        }
        b.env_state(me).add(hidden);
        let check: crate::parts::tile::Handler = Arc::new(Sleep);
        for at in tiles {
            if matches!(&*b.tile(at).key, "tile_sleep_road" | "tile_sleep_wall") {
                b.build_checker(at, &check, true);
            }
        }
    }
}
impl crate::parts::tile::TileHandler for Sleep {
    fn allows(&self, b: &B, at: Grid, _: Option<(crate::engine::PlayerSide, usize)>) -> bool {
        !b.has_tile_effect(at, "tile_end_special") // 288A140
    }
}

// Misc.ParseRect 9A19E40: two corners, not origin and size; Rect.zero is discarded.
fn sleep_rect(
    text: &str,
) -> Option<(std::ops::RangeInclusive<i32>, std::ops::RangeInclusive<i32>)> {
    let (a, b) = text
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split_once("),(")?;
    let point = |p: &str| {
        let (r, c) = p.split_once(',')?;
        Some((r.parse::<i32>().ok()?, c.parse::<i32>().ok()?))
    };
    let (r, c) = point(a)?;
    let (end_r, end_c) = point(b)?;
    ([r, c, end_r, end_c] != [0; 4]).then_some((r..=end_r, c..=end_c))
}

#[derive(Clone, Default)]
struct ErrorMode(bool);
impl Component for Prts {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(ErrorMode::default());
        let event = self.event.clone();
        b.env_listen(
            me.uid,
            BattleEvent::BeforeAction,
            Arc::new(move |b, (_, arg)| {
                let crate::engine::Arg::Action(a) = arg else {
                    return;
                };
                let row = b.action_data(&a);
                if row.action_type == 9 && row.key.as_deref() == Some(&event) {
                    b.env_state(me).get_mut::<ErrorMode>().0 = true;
                    b.mark_always_win(true);
                }
            }),
        );
        b.env_listen(
            me.uid,
            BattleEvent::GameOver,
            Arc::new(move |b, _| {
                if b.env_state(me).get::<ErrorMode>().0 {
                    b.set_life_point(Default::default(), b.stage().max_life_point, true);
                }
            }),
        );
    }
}
struct Events(Vec<(BattleEvent, String)>);
impl Manager for Events {}
impl Component for Events {
    fn init(&self, b: &mut B, me: Part) {
        for (event, name) in &self.0 {
            let name = name.clone();
            b.env_listen(
                me.uid,
                *event,
                Arc::new(move |b, (target, _)| {
                    b.change_env(
                        me.uid,
                        Change {
                            name: &name,
                            target,
                            ..Default::default()
                        },
                    )
                }),
            );
        }
    }
}
pub(crate) fn births(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Events(vec![
        (BattleEvent::UnitBorn, o.string("_bornEvent")?.into()),
        (BattleEvent::UnitFinish, o.string("_finishEvent")?.into()),
        (BattleEvent::UnitReborn, o.string("_rebornEvent")?.into()),
    ])))
}
pub(crate) fn dummy_births(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    // 2905E80: ON_DUMMY_LOCATE is a drag preview (344583C/3445A6C/3445E18); no UI exits at 26E735C.
    o.string("_bornEvent")?;
    o.string("_finishEvent")?;
    Ok(Arc::new(Events(Vec::new())))
}
pub(crate) fn events(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Events(every(
        o.get("_eventBindings")?.items()?.map(|f| {
            let mut v = f.object()?;
            let event = match v.int("battleEvent")? {
                0 => BattleEvent::GameReady,
                1 => BattleEvent::GameStart,
                2 => BattleEvent::Playing,
                6 => BattleEvent::UnitFinish,
                46 => BattleEvent::CoopLevel,
                47 => BattleEvent::LifeZero,
                48 => BattleEvent::Revive,
                _ => {
                    return Err(v.reject(
                        "battleEvent",
                        Data("require a registered environment binding"),
                    ));
                }
            };
            let key = v.string("envEvent")?.into();
            v.close();
            Ok((event, key))
        }),
    )?)))
}
struct Branch {
    key: String,
    default: String,
    event: String,
    loops: bool,
}
struct Emit(Vec<Branch>);
pub(crate) fn branch(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Executor>> {
    Ok(Arc::new(Emit(every(
        o.get("_branchSettings")?.items()?.map(|f| {
            let mut row = f.object()?;
            row.serialized();
            let entry = Branch {
                key: row.string("branchIdKey")?.into(),
                default: row.string("defaultBranchId")?.into(),
                event: row.string("envName")?.into(),
                loops: row.truth("isLoop")?,
            };
            row.close();
            Ok(entry)
        }),
    )?)))
}
impl Component for Emit {}
impl Executor for Emit {
    fn changed(&self, b: &mut B, me: Part, event: Change<'_>) {
        for branch in self.0.iter().filter(|v| v.event == event.name) {
            let Some(s) = b.environment(me.uid) else {
                return;
            };
            let key = b
                .board(Some(&s.board))
                .text(&branch.key)
                .unwrap_or(&branch.default)
                .to_owned();
            b.start_branch(MAIN, &key, Pick::Next(branch.loops), false);
        }
    }
}
type TimedMarks = Vec<(i32, Fp)>;
#[derive(Clone, Default)]
struct Marks(Vec<(Grid, i32, TimedMarks)>);
struct MarkSettings(Vec<(i32, i32, String)>);
pub(crate) fn marks(o: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(MarkSettings(every(
        o.get("_markSettings")?.items()?.map(|f| {
            let mut row = f.object()?;
            let v = (
                row.int("value")?,
                super::target::tile::compare_type(&mut row, "compareType")?,
                row.string("statusKey")?.into(),
            );
            row.close();
            Ok(v)
        }),
    )?)))
}
impl Manager for MarkSettings {
    fn mark(&self, b: &mut B, me: Part, g: Grid, v: i32, time: Fp) {
        let marks = &mut b.env_state(me).get_mut::<Marks>().0;
        if let Some(row) = marks.iter_mut().find(|r| r.0 == g) {
            row.2.push((v, time));
        } else {
            marks.push((g, 0, vec![(v, time)]));
        }
    }
}
impl Component for MarkSettings {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(Marks::default());
    }
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let mut events = vec![];
        // 2959740 expires below zero; 29599D4 preserves first-mark order.
        b.env_state(me)
            .get_mut::<Marks>()
            .0
            .retain_mut(|(grid, previous, timed)| {
                let mut value = 0i32;
                timed.retain_mut(|(n, time)| {
                    *time = *time - dt;
                    if time.below(Fp::from(0)) {
                        return false;
                    }
                    value = value.wrapping_add(*n);
                    true
                });
                if *previous != value {
                    for (n, op, name) in &self.0 {
                        let test =
                            |v: i32| super::target::tile::compare(Fp::from(v), *op, Fp::from(*n));
                        if !test(*previous) && test(value) {
                            events.push((*grid, name));
                        }
                    }
                    *previous = value;
                }
                !timed.is_empty()
            });
        for (g, name) in events {
            if b.on_map(g) {
                b.change_env(
                    me.uid,
                    Change {
                        name,
                        tile: Some(g),
                        ..Default::default()
                    },
                );
            }
        }
    }
}
#[derive(Clone)]
struct Fever {
    need: Fp,
    duration: Fp,
    collected: Fp,
    left: Option<Fp>,
    signal: String,
}
pub(crate) fn fever(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    o.ignore(
        Unused::Battle,
        &[
            "_feverSteps",
            "_feverCharacterJoinEvent",
            "_feverCharacterLeaveEvent",
        ],
    );
    let file = load.data.root.join("excel/gamedata_const.json");
    let log = o.field.log;
    let json = log.json(&file)?;
    let mut cfg = Field::root(log, &file, &json)
        .object()?
        .get("feverGameData")?
        .object()?;
    let need = cfg.float("feverNeed")?;
    let duration = cfg.float("feverDuration")?;
    if need <= 0. || duration < 0. {
        return Err(cfg.reject(
            "feverNeed",
            Data("require positive fever capacity and nonnegative duration"),
        ));
    }
    Ok(Arc::new(Fever {
        need: Fp::from_float(need),
        duration: Fp::from_float(duration),
        signal: o.string("_feverStartEvent")?.into(),
        collected: Fp::from(0),
        left: None,
    }))
}
impl Manager for Fever {}
impl Component for Fever {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(self.clone());
    }
    fn tick(&self, b: &mut B, me: Part, dt: Fp) {
        let s = b.env_state(me).get_mut::<Fever>();
        s.left = s.left.and_then(|t| t.above(Fp::from(0)).then(|| t - dt));
    }
}
impl B {
    pub(crate) fn fever(&self, key: &str) -> Option<(bool, bool)> {
        let s = self.env(key)?.find::<Fever>()?;
        Some((s.collected >= s.need, s.left.is_some()))
    }
    pub(crate) fn change_fever(&mut self, key: &str, owner: Id, add: Option<Fp>) -> bool {
        let starts = add.is_none() && self.is_character(owner) && self.has_skill(owner);
        let Some(s) = self.manager_state::<Fever>(key) else {
            return false;
        };
        if s.left.is_some() {
            return true;
        }
        if let Some(by) = add {
            s.collected =
                Fp::from_float((s.collected + by).as_float().clamp(0., s.need.as_float()));
        } else if starts && !s.collected.below(s.need) {
            s.collected = Fp::from(0);
            s.left = Some(s.duration);
            let signal = s.signal.clone();
            self.trigger_env(key, &signal, None);
        }
        true
    }
}
#[derive(Clone)]
struct Registration {
    owner: ObjectPtr,
    skill: AbilityRef,
}
impl Registration {
    fn valid(&self, b: &B) -> bool {
        self.owner.lock(b).is_some_and(|id| {
            b.alive(id)
                && b.has_skill(id)
                && b.main_skill(id) == self.skill
                && b.active_sides().any(|side| side == b.unit(id).player_side)
                && (b.ability(&self.skill).cast.active || b.skill_affecting(id))
        })
    }
}
#[derive(Clone, Default)]
struct Rain(Vec<Registration>);
pub(crate) fn rain(_: &mut Object<'_>, _: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    Ok(Arc::new(Rain::default()))
}
impl Manager for Rain {}
impl Component for Rain {
    fn init(&self, b: &mut B, me: Part) {
        b.env_state(me).add(Rain::default());
    }
    fn tick(&self, b: &mut B, me: Part, _: Fp) {
        let mut rows = std::mem::take(b.env_state(me).get_mut::<Rain>());
        rows.0.retain(|v| v.valid(b));
        *b.env_state(me).get_mut::<Rain>() = rows;
    }
}
impl B {
    pub(crate) fn fire_rain_slot(&mut self, id: Id, start: bool) {
        let owner = ObjectPtr::new(self, id);
        if start {
            self.ensure_environment(FIRE_RAIN);
        }
        let Some(s) = self.manager_state::<Rain>(FIRE_RAIN) else {
            return;
        };
        s.0.retain(|r| r.owner != owner);
        if start {
            let r = Registration {
                owner,
                skill: self.main_skill(id),
            };
            if r.valid(self) {
                self.manager_state::<Rain>(FIRE_RAIN).unwrap().0.push(r);
            }
        }
    }
    pub(crate) fn has_fire_rain_slot(&self, id: Id) -> bool {
        if !self.is_character(id) {
            return false;
        }
        let group = |u| (self.unit(u).map_layer, self.unit(u).player_side);
        self.env(FIRE_RAIN)
            .and_then(|s| s.find::<Rain>())
            .and_then(|s| {
                s.0.iter()
                    .filter(|v| v.valid(self))
                    .filter_map(|v| v.owner.lock(self))
                    .find(|&u| group(u) == group(id))
            })
            == Some(id)
    }
}
