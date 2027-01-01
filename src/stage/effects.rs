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

pub(crate) use crate::parts::env::{Env, FIRE_RAIN};

pub(crate) struct Terrain {
    pub options: Arc<OptionsData>,
    pub side: Option<BattleSide>,
    pub clear: bool,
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
    pub key: String,
    pub class: Arc<dyn crate::engine::global::GlobalClass>,
    pub board: Option<Blackboard>,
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
    pub firework: Option<crate::parts::env::carnival::Preset>,
    /// Stories that an environment starts by itself in the middle of the battle.
    pub stories: Vec<String>,
    pub on_demand: BTreeMap<String, Arc<Env>>,
    pub required: std::collections::BTreeSet<String>,
    pub globals: Vec<Arc<Global>>,
    pub templates: BTreeMap<String, BuffTemplate>,
    pub breaks: BTreeMap<String, Arc<BuffData>>,
    pub delays: crate::parts::node::DelayChecks,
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
pub(crate) fn board(f: Field<'_>) -> Result<Blackboard> {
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
impl Effects {
    fn include(&mut self, t: Templates<'_>) {
        self.required.extend(t.environments);
        self.templates.extend(t.read);
        self.breaks.extend(t.breaks);
        self.shots.extend(t.shots);
        self.delays.merge(t.delays);
    }

    /// What `read` makes with the templates of all that is given, which are then those of the battle too.
    fn gather<'a, T>(
        &mut self,
        (data, p): (&GameData, &PrefabData),
        user: User<'_>,
        requests: impl Iterator<Item = &'a buff::Request>,
        records: impl Iterator<Item = serde_json::Value>,
        bb: &'a Blackboard,
        read: impl FnOnce(&mut Templates<'_>) -> Result<T>,
    ) -> Result<T> {
        let boards = std::iter::once(bb);
        let raw = collect::templates(user.log, data, requests, p, records, boards)?;
        let tables = (&data.buffs, &data.breaks);
        let mut t = Templates::new(NODES, &raw.templates, tables, (&data.root, p));
        let made = read(&mut t)
            .inspect_err(|_| raw.inventory(user.log, (data, p), user.file, std::iter::empty()))?;
        self.include(t);
        Ok(made)
    }

    /// Reports what the `record` of a refused part needs and nothing has.
    pub(crate) fn inventory(
        (data, p): (&GameData, &PrefabData),
        log: &Log,
        file: &std::path::Path,
        record: &serde_json::Value,
    ) {
        let records = std::iter::once(record.clone());
        let none = std::iter::empty();
        if let Ok(raw) = collect::templates(log, data, none, p, records, std::iter::empty()) {
            raw.inventory(log, (data, p), file, std::iter::empty());
        }
    }

    pub(super) fn terrain(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        user: User<'_>,
        g: &super::prefab::tile::Grants,
        bb: &Blackboard,
    ) -> Result<Arc<Terrain>> {
        let groups = self.gather(
            (data, p),
            user,
            g.groups.iter().flatten(),
            std::iter::empty(),
            bb,
            |t| {
                every(g.groups.iter().map(|requests| {
                    every(requests.iter().map(|request| {
                        let grant = t.buffs.resolve(user, request)?;
                        if let Some(name) = t.buff_template(&grant, user) {
                            t.read(&[(name, Subject { own: false })], &grant.join(bb), user)?;
                        }
                        Ok(grant)
                    }))
                }))
            },
        )?;
        Ok(Arc::new(Terrain {
            options: g.options.clone(),
            side: g.side,
            clear: g.clear,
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
            let env = Env::read((data, p, self), log, key, Blackboard::default())?;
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
        let env = Env::read((data, p, self), log, key, input)?;
        self.env.push(Arc::new(env));
        Ok(())
    }
    pub(crate) fn load(
        &mut self,
        log: &Log,
        data: &GameData,
        p: &PrefabData,
        input: Input,
    ) -> Result<()> {
        let (file, scripts) = p.scripts(log, super::AssetKind::GlobalBuff, &input.key)?;
        let script = &scripts[0];
        self.component(data, p, input, &script.name, script.object(log, file)?)
    }
    pub(crate) fn component(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        input: Input,
        name: &str,
        mut o: Object<'_>,
    ) -> Result<()> {
        let class = crate::parts::find(crate::parts::registry::GLOBAL_BUFFS, name)
            .ok_or_else(|| o.field.unregistered(name))?(&mut o)?;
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
        let key = o
            .optional("_key")
            .map(|v| v.string())
            .transpose()?
            .unwrap_or_default()
            .to_owned();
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
            key,
            class,
            board: input.board,
            options: Arc::new(options),
            source,
            players: input.players,
            selector: input.selector,
            buffs,
            deck,
        }));
        Ok(())
    }
    pub(crate) fn actions(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        f: Field<'_>,
        bb: &Blackboard,
    ) -> Result<crate::engine::action::ActionList> {
        let user = User {
            log: f.log,
            file: f.file,
            path: &f.path,
        };
        // EnvActionToUnit.GatherActionNodes 27FFFC0 → CreateNoSourceBuff.GatherBuffs 31C51A8.
        let nodes = std::iter::once(f.value.clone());
        let none = std::iter::empty();
        self.gather((data, p), user, none, nodes, bb, |t| {
            t.ability_actions(f.clone(), bb, user)
        })
    }
    pub(crate) fn projectiles(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        user: User<'_>,
        bb: &Blackboard,
        keys: &[&str],
    ) -> Result<()> {
        let (none, names) = (std::iter::empty(), keys.iter().map(|&key| key.into()));
        self.gather((data, p), user, none, names, bb, |t| {
            keys.iter().try_for_each(|key| t.projectile(key, bb, user))
        })
    }
    pub(crate) fn compile(
        &mut self,
        data: &GameData,
        p: &PrefabData,
        user: User<'_>,
        bb: &Blackboard,
        requests: &[buff::Request],
        o: &Object<'_>,
    ) -> Result<Vec<Arc<BuffData>>> {
        let none = std::iter::empty();
        self.gather((data, p), user, requests.iter(), none, bb, |t| {
            every(requests.iter().map(|request| {
                let grant = t.buffs.resolve(user, request)?;
                let joined = grant.join(bb);
                o.judge(|f| buff::check(f, &grant, &joined))?;
                if let Some(name) = t.buff_template(&grant, user) {
                    t.read(&[(name, Subject { own: false })], &joined, user)?;
                }
                Ok(grant)
            }))
        })
    }
}
