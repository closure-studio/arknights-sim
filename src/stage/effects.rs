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
    pub side: BattleSide,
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
        o.serialized();
        let class = o.get("$type")?;
        let name = class.string()?.rsplit('.').next().unwrap();
        let class = crate::parts::find(crate::parts::registry::GLOBAL_BUFFS, name)
            .ok_or_else(|| class.unregistered(name))?(&mut o)?;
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
            requests.push(buff::component_request(f)?);
            Ok(())
        })?;
        let n = requests.len();
        let mut flags = Vec::new();
        o.each("_deckBuffs", &mut |f| {
            f.below("buff", &mut |v| {
                requests.push(buff::component_request(v)?);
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
        let raw = collect::templates(
            f.log,
            data,
            std::iter::empty(),
            p,
            std::iter::empty(),
            std::iter::once(bb),
        )?;
        let mut t = Templates::new(NODES, &raw, (&data.buffs, &data.breaks), (&data.root, p));
        let actions = t.ability_actions(f.clone(), bb, user)?;
        self.required.extend(t.environments);
        self.templates.extend(t.read);
        self.breaks.extend(t.breaks);
        self.shots.extend(t.shots);
        Ok(actions)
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
