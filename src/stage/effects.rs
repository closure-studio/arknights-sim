//! Global effects are references, not the buff template with the same spelling.
use super::{GameData, PrefabData, collect, rune::Selector};
use crate::engine::{Blackboard, OptionsData};
use crate::entity::{BattleSide, BuffData, BuffTemplate, ProjectileData};
use crate::parts::{
    NODES, buff,
    node::{Subject, Templates, User},
    target::options::target_options,
};
use crate::read::{
    Field, Fields, Log, Object, Result,
    Rule::{Data, Levels},
    Unused, every,
};
use std::{collections::BTreeMap, sync::Arc};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum GlobalKind {
    Ordinary,
    Dynamic,
    Strife,
}
const GLOBAL_BUFFS: &[(&str, GlobalKind)] = &[
    ("GlobalBuff", GlobalKind::Ordinary),
    ("DynamicGlobalBuff", GlobalKind::Dynamic),
    ("StrifeModeGlobalBuff", GlobalKind::Strife),
];

pub(crate) struct Terrain {
    pub options: Arc<OptionsData>,
    pub side: BattleSide,
    pub clear: bool,
    pub update: bool,
    pub reed: Option<[String; 3]>,
    pub mode: usize,
    pub groups: Vec<Vec<Arc<BuffData>>>,
    pub enemy_switch: bool,
}
pub(crate) struct DeckRow {
    pub data: Arc<BuffData>,
    pub in_hand: bool,
    pub off_hand: bool,
    pub next: bool,
    pub ignore_special: bool,
    pub on_switch: bool,
}
pub(crate) struct Global {
    pub keys: Vec<String>,
    pub pause: bool,
    pub kind: GlobalKind,
    pub board: Option<Blackboard>,
    pub initial: Blackboard,
    pub options: Arc<OptionsData>,
    pub source: BattleSide,
    pub players: i32,
    pub selector: Option<Selector>,
    pub buffs: Vec<Arc<BuffData>>,
    pub deck: Vec<DeckRow>,
}
#[derive(Clone, Copy)]
pub(crate) enum Switch {
    Environment(usize),
    Global(usize),
}
#[derive(Clone, Default)]
pub(crate) struct Effects {
    pub switches: Vec<Switch>,
    pub env: Vec<Arc<Env>>,
    pub on_demand: BTreeMap<String, Arc<Env>>,
    pub required: std::collections::BTreeSet<String>,
    pub globals: Vec<Arc<Global>>,
    pub templates: BTreeMap<String, BuffTemplate>,
    pub breaks: BTreeMap<String, Arc<BuffData>>,
    pub shots: BTreeMap<String, Arc<ProjectileData>>,
}
#[derive(Default)]
pub(crate) struct Input {
    pub key: String,
    pub board: Option<Blackboard>,
    pub profession: Option<i32>,
    pub players: i32,
    pub selector: Option<Selector>,
}
pub(super) fn board(f: Field<'_>) -> Result<Blackboard> {
    if f.value.is_null() {
        Ok(Blackboard::default())
    } else {
        Blackboard::read(&f)
    }
}
impl Input {
    pub fn read(f: Field<'_>) -> Result<Self> {
        let mut o = f.object()?;
        let key = o.string("prefabKey")?.to_owned();
        let board = o
            .optional("blackboard")
            .filter(|b| !b.value.is_null())
            .map(board)
            .transpose()?;
        let pass = o
            .optional("passProfessionMaskFlag")
            .map(|v| v.bool())
            .transpose()?
            .unwrap_or(false);
        let mask = o
            .optional("professionMask")
            .map(|v| v.int())
            .transpose()?
            .unwrap_or(0);
        let players = o
            .optional("playerSideMask")
            .map(|v| v.int())
            .transpose()?
            .unwrap_or(0);
        if let Some(extra) = o.optional("useExtraData") {
            extra.bool()?;
        }
        for k in ["source", "extraRuntimeData"] {
            if let Some(v) = o.optional(k) {
                v.check(v.value.is_null(), Data("require a null runtime reference"));
            }
        }
        o.ignore(Unused::Battle, &["overrideCameraEffect"]);
        o.close();
        Ok(Self {
            key,
            board,
            profession: pass.then_some(mask),
            players,
            selector: None,
        })
    }
}
impl PrefabData {
    /// A named reference must never escape its resource directory, even when the file is absent.
    pub(super) fn level_asset(
        &self,
        log: &Log,
        kind: &str,
        key: &str,
    ) -> Result<(std::path::PathBuf, serde_json::Value)> {
        let root = self.manifest.with_file_name(kind);
        if key.is_empty() || key.contains(['/', '\\', '\0']) || matches!(key, "." | "..") {
            return Err(log.refuse(&root, key, Data("require one asset key")));
        }
        let file = root.join(format!("{}.json", key.to_lowercase()));
        let json = log.json(&file)?;
        Ok((file, json))
    }
}
impl Effects {
    pub(super) fn terrain(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        user: User<'_>,
        g: &super::prefab::tile::Grants,
        bb: &Blackboard,
    ) -> Result<Arc<Terrain>> {
        let raw = collect::templates(
            user.log,
            data,
            g.groups.iter().flatten(),
            p,
            std::iter::empty(),
            std::iter::once(bb),
        )?;
        let mut t = Templates::new(NODES, &raw, (&data.buffs, &data.breaks), (&data.root, p));
        let groups = every(g.groups.iter().map(|requests| {
            every(requests.iter().map(|request| {
                let grant = t.buffs.resolve(user, request)?;
                if let Some(name) = grant.template.as_deref() {
                    t.read(&[(name, Subject { own: false })], &grant.join(bb), user)?;
                }
                Ok(grant)
            }))
        }))?;
        self.required.extend(t.environments);
        self.templates.extend(t.read);
        self.breaks.extend(t.breaks);
        self.shots.extend(t.shots);
        Ok(Arc::new(Terrain {
            options: g.options.clone(),
            side: g.side,
            clear: g.clear,
            update: g.update,
            reed: g.reed.clone(),
            mode: g.mode,
            groups,
            enemy_switch: g.enemy_switch,
        }))
    }
    pub(super) fn require_environment(
        &mut self,
        log: &Log,
        data: &GameData,
        p: &PrefabData,
        key: &str,
    ) -> Result<()> {
        if !self.env.iter().any(|e| e.key == key) && !self.on_demand.contains_key(key) {
            let (file, json) = p.level_asset(log, "envsystems", key)?;
            let env = Env::read(
                (data, p, self),
                Field::root(log, &file, &json),
                key,
                Blackboard::default(),
            )?;
            self.on_demand.insert(key.into(), Arc::new(env));
        }
        Ok(())
    }
    pub(super) fn environment(
        &mut self,
        log: &Log,
        data: &GameData,
        p: &PrefabData,
        key: &str,
        input: Blackboard,
    ) -> Result<()> {
        let (file, json) = p.level_asset(log, "envsystems", key)?;
        let env = Env::read((data, p, self), Field::root(log, &file, &json), key, input)?;
        self.env.push(Arc::new(env));
        Ok(())
    }
    pub(super) fn load(
        &mut self,
        log: &Log,
        data: &GameData,
        p: &PrefabData,
        input: Input,
    ) -> Result<()> {
        let (file, json) = p.level_asset(log, "globalbuffs", &input.key)?;
        self.component(data, p, input, Field::root(log, &file, &json).object()?)
    }
    pub(crate) fn component(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        input: Input,
        mut o: Object<'_>,
    ) -> Result<()> {
        let class = o.get("$type")?;
        let kind = crate::parts::find(GLOBAL_BUFFS, class.string()?.rsplit('.').next().unwrap())
            .ok_or_else(|| class.reject(Levels("require a registered global buff")))?;
        let user = User {
            log: o.field.log,
            file: o.field.file,
            path: &input.key,
        };
        let mut options = None;
        o.below("_options", &mut |f| {
            options = Some(target_options(f)?);
            Ok(())
        })?;
        let mut options = options.unwrap();
        if let Some(mask) = input.profession {
            options.professions = mask;
        }
        let source = match o.number("_sourceType", &[("ALLY", 0), ("ENEMY", 1), ("NEUTRAL", 2)])? {
            0 => BattleSide::Ally,
            1 => BattleSide::Enemy,
            2 => BattleSide::Neutral,
            _ => return Err(o.reject("_sourceType", Data("require source side 0..2"))),
        };
        o.ignore(Unused::Battle, &["_overrideCameraEffect"]);
        o.ignore(Unused::Native, &["_key"]);
        let (initial, keys, pause) = if kind == GlobalKind::Dynamic {
            (
                board(o.get("_initBlackboard")?)?,
                o.words("_keysScaleWithTime")?,
                o.bool("_untickInWavePostDelay")?,
            )
        } else {
            (Blackboard::default(), vec![], false)
        };
        let mut requests = vec![];
        o.each("_buffs", &mut |f| {
            requests.push(buff::request(f, |_, _| {})?);
            Ok(())
        })?;
        let n = requests.len();
        let mut flags = Vec::new();
        o.each("_deckBuffs", &mut |f| {
            f.below("buff", &mut |v| {
                requests.push(buff::request(v, |_, _| {})?);
                Ok(())
            })?;
            let next = f.member(
                "lifeType",
                &[("ALL_THE_TIME", 0), ("UNTIL_NEXT_SPAWN", 1)],
                Data("require a deck lifetime"),
            )? == 1;
            let in_hand = f.truth("affectInHand")?;
            let off_hand = f.truth("affectOutOfHand")?;
            if f.whole("cardEffectType")? != 0 {
                return Err(f.reject(
                    "cardEffectType",
                    Levels("require a deck effect of this mode"),
                ));
            }
            flags.push((
                next,
                in_hand,
                off_hand,
                f.truth("ignoreSpecialBuild")?,
                !f.truth("wontSpawnWhenRallyPointSwitch")?,
            ));
            f.ignore(
                Unused::Battle,
                &["cardAnimWhenDeckbuffAdd", "showToastWhenAffect"],
            );
            Ok(())
        })?;
        let empty = Blackboard::default();
        let bb = input.board.as_ref().unwrap_or(&empty);
        let mut buffs = self.compile(data, p, user, bb, &requests, &o)?;
        o.close();
        let deck = buffs
            .split_off(n)
            .into_iter()
            .zip(flags)
            .map(
                |(data, (next, in_hand, off_hand, ignore_special, on_switch))| DeckRow {
                    data,
                    next,
                    in_hand,
                    off_hand,
                    ignore_special,
                    on_switch,
                },
            )
            .collect();
        self.globals.push(Arc::new(Global {
            kind,
            keys,
            pause,
            board: input.board,
            initial,
            options: Arc::new(options),
            source,
            players: input.players,
            selector: input.selector,
            buffs,
            deck,
        }));
        Ok(())
    }
    pub(super) fn compile(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        user: User<'_>,
        bb: &Blackboard,
        requests: &[buff::Request],
        o: &Object<'_>,
    ) -> Result<Vec<Arc<BuffData>>> {
        let raw = collect::templates(
            user.log,
            data,
            requests.iter(),
            p,
            std::iter::empty(),
            std::iter::once(bb),
        )?;
        let mut t = Templates::new(NODES, &raw, (&data.buffs, &data.breaks), (&data.root, p));
        let buffs = every(requests.iter().map(|request| {
            let grant = t.buffs.resolve(user, request)?;
            let joined = grant.join(bb);
            o.judge(|f| buff::check(f, &grant, &joined))?;
            if let Some(name) = grant.template.as_deref() {
                t.read(&[(name, Subject { own: false })], &joined, user)?;
            }
            Ok(grant)
        }))?;
        self.required.extend(t.environments);
        self.templates.extend(t.read);
        self.breaks.extend(t.breaks);
        self.shots.extend(t.shots);
        Ok(buffs)
    }
}
use crate::engine::{BattleController, BattleEvent, BoardRef};
pub(crate) struct Env {
    pub key: String,
    pub defaults: Blackboard,
    pub input: Blackboard,
    pub fever: Option<(crate::engine::Fp, crate::engine::Fp)>,
    pub managers: Vec<Manager>,
    pub executors: Vec<Executor>,
    pub release: Option<fn(&BattleController, &BoardRef) -> bool>,
}
pub(crate) struct Branch {
    pub key: String,
    pub default: String,
    pub event: String,
    pub loops: bool,
}
pub(crate) struct Executor {
    pub allow_dead: bool,
    pub branches: Vec<Branch>,
}
pub(crate) const FIRE_RAIN: &str = "env_051_oxi_fire_rain_slot";
pub(crate) enum Manager {
    Fever(String),
    FireRain,
    Vase,
    Events(Vec<(BattleEvent, String)>),
    Main16,
    Act44,
    TileMark(Vec<(i32, i32, String)>),
    Stones {
        key: String,
        delay: u32,
        show: String,
        trigger: String,
    },
    Ships(String, Vec<Arc<BuffData>>),
    Chain(String),
}
impl Manager {
    pub fn events(&self) -> impl Iterator<Item = (BattleEvent, &String)> {
        let rows: &[_] = match self {
            Self::Events(bindings) => bindings,
            _ => &[],
        };
        rows.iter().map(|(e, k)| (*e, k))
    }
}
type Component<T> = fn(&mut Object<'_>) -> Result<T>;
const ENV_MANAGERS: &[(&str, Component<Manager>)] = &[
    ("FeverSystemManager", |o| {
        let steps = o.get("_feverSteps")?;
        steps.require(
            steps.items()?.len() == 0,
            Levels("require the fever step bindings"),
        )?;
        o.string("_feverCharacterJoinEvent")?;
        o.string("_feverCharacterLeaveEvent")?;
        Ok(Manager::Fever(o.string("_feverStartEvent")?.into()))
    }),
    ("OxiFireRainSlotManager", |_| Ok(Manager::FireRain)),
    ("Act1VaseManager", |_| Ok(Manager::Vase)),
    ("LhshipRouteManager", |o| {
        Ok(Manager::Ships(o.string("_enemyLhshipId")?.into(), vec![]))
    }),
    ("WangStoneTriggerManager", |o| {
        let delay = o.get("_tokenStoneExplodeDelay")?;
        let delay = u32::try_from(delay.int()?)
            .map_err(|_| delay.reject(Data("require nonnegative stone delay")))?;
        // The build queue and visual projectile requests have separate producers.
        o.ignore(Unused::Battle, &["_triggeredLineEffectKey"]);
        o.ignore(
            Unused::Native,
            &["_stoneBuildDelay", "_projectileStoneExplodeDelay"],
        );
        Ok(Manager::Stones {
            key: o.string("_validStoneId")?.into(),
            delay,
            show: o.string("_triggeredEffectShowStatus")?.into(),
            trigger: o.string("_triggeredStatus")?.into(),
        })
    }),
    ("Act56SideBattleManagerIter2", |o| {
        o.ignore(
            Unused::Battle,
            &["_chainLinkEndEffectKey", "_chainLinkEndAnimatorState"],
        );
        Ok(Manager::Chain(o.string("_chainLinkProjectileKey")?.into()))
    }),
    ("Mainline16Manager", |_| Ok(Manager::Main16)),
    ("Act44SideBattleManager", |_| Ok(Manager::Act44)),
    ("TileMarkManager", |o| {
        Ok(Manager::TileMark(every(
            o.get("_markSettings")?.items()?.map(|f| {
                let mut row = f.object()?;
                let setting = (
                    row.int("value")?,
                    crate::parts::target::tile::compare_type(&mut row, "compareType")?,
                    row.string("statusKey")?.into(),
                );
                row.close();
                Ok(setting)
            }),
        )?))
    }),
    ("EmitGameEventManager", |o| {
        Ok(Manager::Events(every(
            o.get("_eventBindings")?.items()?.map(|f| {
                let mut v = f.object()?;
                let ev = match v.int("battleEvent")? {
                    0 => BattleEvent::GameReady,
                    1 => BattleEvent::GameStart,
                    2 => BattleEvent::Playing,
                    6 => BattleEvent::UnitFinish,
                    _ => {
                        return Err(v.reject(
                            "battleEvent",
                            Levels("require a registered environment binding"),
                        ));
                    }
                };
                let signal = v.string("envEvent")?.to_owned();
                v.close();
                Ok((ev, signal))
            }),
        )?))
    }),
    ("UnitBornFinishManager", |o| {
        Ok(Manager::Events(vec![
            (BattleEvent::UnitBorn, o.string("_bornEvent")?.into()),
            (BattleEvent::UnitFinish, o.string("_finishEvent")?.into()),
            (BattleEvent::UnitReborn, o.string("_rebornEvent")?.into()),
        ]))
    }),
];
const ENV_EXECUTORS: &[(&str, Component<Executor>)] = &[("EnvToEmitBranch", |o| {
    let allow_dead = o.truth("_allowNotAliveTarget")?;
    let branches = every(o.get("_branchSettings")?.items()?.map(|f| {
        let mut row = f.object()?;
        let branch = Branch {
            key: row.string("branchIdKey")?.into(),
            default: row.string("defaultBranchId")?.into(),
            event: row.string("envName")?.into(),
            loops: row.truth("isLoop")?,
        };
        row.close();
        Ok(branch)
    }))?;
    Ok(Executor {
        allow_dead,
        branches,
    })
})];
impl Env {
    pub(crate) fn read(
        (data, p, effects): (&GameData, &PrefabData, &mut Effects),
        f: Field<'_>,
        key: &str,
        input: Blackboard,
    ) -> Result<Self> {
        let log = f.log;
        let mut root = f.object()?;
        let defaults = board(root.get("_blackboard")?)?;
        let mut managers = Vec::new();
        let mut executors = Vec::new();
        for f in root.get("components")?.indexed()? {
            let mut item = f.object()?;
            let ty = item.get("$type")?;
            let class = ty.string()?.rsplit('.').next().unwrap();
            if let Some(read) = crate::parts::find(ENV_EXECUTORS, class) {
                executors.push(read(&mut item)?);
            } else if let Some(read) = crate::parts::find(ENV_MANAGERS, class) {
                let mut manager = read(&mut item)?;
                if let Manager::Ships(_, buffs) = &mut manager {
                    let mut requests = vec![];
                    item.each("_lhshipBuffs", &mut |row| {
                        requests.push(buff::request(row, |_, _| {})?);
                        Ok(())
                    })?;
                    let mut bb = defaults.clone();
                    bb.assign(&input);
                    *buffs = effects.compile(
                        data,
                        p,
                        User {
                            log,
                            file: item.field.file,
                            path: key,
                        },
                        &bb,
                        &requests,
                        &item,
                    )?;
                }
                managers.push(manager);
            } else {
                return Err(ty.unregistered(class));
            }
            item.close();
        }
        let fever = if managers.iter().any(|m| matches!(m, Manager::Fever(_))) {
            let file = data.root.join("excel/gamedata_const.json");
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
            Some((
                crate::engine::Fp::from_float(need),
                crate::engine::Fp::from_float(duration),
            ))
        } else {
            None
        };
        root.close();
        Ok(Self {
            key: key.to_owned(),
            defaults,
            input,
            fever,
            managers,
            executors,
            release: None,
        })
    }
}
