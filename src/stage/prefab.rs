use super::parameters::{MemberParameters, PartPrefab, PartPrefabs};
use crate::engine::UnitClass;
use crate::entity::BattleSide;
use crate::parts::buff::{Place, Request};
use crate::parts::tile::TILES;
use crate::parts::unit::{UNITS, UnitKind};
use crate::read::Rule::{Abilities, Cards, Data, Enemies};
use crate::read::{
    self, Broken, Failure, Faults, Field, Fields, Log, MASK, Reader, ReferenceError,
    ReferenceProblem, Reported, Rule, Topic, Unused, every, known_bits, shape,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct TileRecord {
    text: String,
    verdict: Judged<tile::Definition>,
}

/// A record that is not what its schema says stops its own reading. Whoever opens it reports that, and
/// whoever asks for a unit reports the broken reference in it.
type Result<T> = std::result::Result<T, Failure>;
/// What a check finds in a record that is what its schema says goes to its [`Log`] or [`Faults`].
type Checked<T> = read::Result<T>;
/// What a run reads in a record, or everything in it that no run executes.
pub(in crate::stage) type Judged<T> = std::result::Result<T, Vec<Broken>>;

/// Record kinds that `open` verifies (digest, JSON, and for prefab kinds the hierarchy) but does not admit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Bake,
    Character,
    Projectile,
    Skill,
    Skin,
    Spine,
}

/// `Prefab` records carry a GameObject hierarchy checked against the schema; `Data` records are decoded values.
#[derive(Clone, Copy)]
enum RecordKind {
    Enemy,
    Tile,
    Prefab(AssetKind),
    /// A part of an operator module: a trait or a talent.
    Dynamic,
    Module,
    Data(AssetKind),
}

const KINDS: [(&str, RecordKind); 11] = [
    ("dynamic", RecordKind::Dynamic),
    ("bake", RecordKind::Data(AssetKind::Bake)),
    ("character", RecordKind::Prefab(AssetKind::Character)),
    ("token", RecordKind::Prefab(AssetKind::Character)),
    ("enemy", RecordKind::Enemy),
    ("module", RecordKind::Module),
    ("projectile", RecordKind::Prefab(AssetKind::Projectile)),
    ("skill", RecordKind::Prefab(AssetKind::Skill)),
    ("skin", RecordKind::Prefab(AssetKind::Skin)),
    ("spine", RecordKind::Data(AssetKind::Spine)),
    ("tile", RecordKind::Tile),
];
const KIND_NAMES: &str =
    "bake, character, dynamic, enemy, module, projectile, skill, skin, spine, tile or token";

pub struct PrefabData {
    pub(crate) effects: Option<Arc<crate::parts::effect::Index>>,
    schema: BTreeMap<String, Type>,
    pub(super) dynamics: BTreeMap<String, String>,
    module_records: BTreeMap<String, String>,
    units: BTreeMap<String, std::result::Result<Graph, ReferenceError>>,
    fighters: BTreeMap<String, FighterData>,
    modules: BTreeMap<String, Judged<ModulePart>>,
    pub(crate) manifest: PathBuf,
    enemies: BTreeMap<String, String>,
    tiles: BTreeMap<String, TileRecord>,
    assets: BTreeMap<(AssetKind, String), String>,
    skills: BTreeMap<String, SkillPrefab>,
}

/// The manifest names external files by CAB, but local files only by their bundle.
#[derive(Default)]
struct Spines<'a> {
    externals: BTreeMap<&'a str, Vec<&'a str>>,
    local: BTreeMap<(&'a str, i64), &'a str>,
    records: BTreeMap<(&'a str, i64), (PathBuf, Value)>,
}

impl<'a> Spines<'a> {
    fn bundles(&mut self, bundles: Field<'a>) -> Checked<()> {
        every(bundles.indexed()?.map(|entry| {
            let mut entry = entry.object()?;
            let name = entry.get("name")?;
            let externals = entry.get("externals")?;
            let files = every(externals.indexed()?.map(|file| file.string()))?;
            entry.close();
            if self.externals.insert(name.string()?, files).is_some() {
                return Err(name.shape("unique bundle name"));
            }
            Ok(())
        }))?;
        Ok(())
    }

    fn insert(
        &mut self,
        key: &'a str,
        bundle: Option<&'a str>,
        file: PathBuf,
        value: Value,
    ) -> Result<()> {
        // An unrelated or unreadable record is not a resource for any PPtr.
        let Some((cab, path)) = key.split_once('_') else {
            return Ok(());
        };
        let Some(id) = value["skeletonDataAsset"]["pathID"].as_i64() else {
            return Ok(());
        };
        if id == 0 || path != id.to_string() || !cab.starts_with("CAB-") {
            return Ok(());
        }
        let previous = bundle.and_then(|bundle| self.local.insert((bundle, id), cab));
        if previous.is_some() {
            return Err(shape(
                &file,
                "skeletonDataAsset.pathID".into(),
                "unique pathID in its bundle",
            ));
        }
        self.records.insert((cab, id), (file, value));
        Ok(())
    }

    fn get(&self, bundle: &str, file: i32, id: i64) -> Option<&(PathBuf, Value)> {
        let cab = if file == 0 {
            *self.local.get(&(bundle, id))?
        } else {
            let index = usize::try_from(file).ok()? - 1;
            let external = self.externals.get(bundle)?.get(index)?;
            let (cab, name) = external.strip_prefix("archive:/")?.split_once('/')?;
            (cab == name).then_some(cab)?
        };
        self.records.get(&(cab, id))
    }
}

fn checked(log: &Log, file: &Path, digest: Field<'_>) -> Checked<(String, Value)> {
    let text = log.text(file)?;
    let hash = text.bytes().fold(0xcbf29ce484222325, |state, byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    if digest.string()? != format!("{hash:016x}") {
        return Err(digest.shape("matching FNV-1a64 as 16 lowercase hex digits"));
    }
    let value = log.parse(file, text.as_bytes())?;
    Ok((text, value))
}

type Entry<'a, K = RecordKind> = (&'a str, K, &'a str, Option<&'a str>, Field<'a>);

fn entry<'a, K>(
    item: Field<'a>,
    last: (&str, &str),
    parse: impl FnOnce(&str) -> Option<K>,
) -> Checked<Entry<'a, K>> {
    let mut item = item.object()?;
    let field = item.get("kind")?;
    let kind = field.string()?;
    let parsed = parse(kind).ok_or_else(|| field.shape(KIND_NAMES))?;

    let name = item.get("key")?;
    let key = name.string()?;
    if key.is_empty()
        || key.contains(['/', '\\', ':'])
        || key.contains(char::is_whitespace)
        || key.contains(char::is_control)
    {
        return Err(name.shape("nonempty prefab key without separators, controls or whitespace"));
    }
    if (kind, key) <= last {
        return Err(name.shape("strictly increasing (kind, key)"));
    }

    let digest = item.get("fnv1a64")?;
    let bundle = item.optional("bundle").map(|b| b.string()).transpose()?;
    item.close();
    Ok((kind, parsed, key, bundle, digest))
}

/// The fields of a component of which its reader needs more than those, by [`Raw`].
macro_rules! raw_fields {
    ($row:ty) => {
        impl Fields for $row {
            fn reject(&self, name: &'static str, rule: Rule) -> Reported {
                self.f.reject(name, rule)
            }
            fn truth(&mut self, name: &'static str) -> Checked<bool> {
                self.raw().truth(name)
            }
            fn wide(&mut self, name: &'static str) -> Checked<i64> {
                self.raw().wide(name)
            }
            fn whole(&mut self, name: &'static str) -> Checked<i32> {
                self.raw().whole(name)
            }
            fn real(&mut self, name: &'static str) -> Checked<f32> {
                self.raw().real(name)
            }
            fn word(&mut self, name: &'static str) -> Checked<Option<String>> {
                self.raw().word(name)
            }
            fn words(&mut self, name: &'static str) -> Checked<Vec<String>> {
                self.raw().words(name)
            }
            fn numbers(&mut self, name: &'static str) -> Checked<Vec<i32>> {
                self.raw().numbers(name)
            }
            fn member(
                &mut self,
                name: &'static str,
                names: &[(&str, i32)],
                rule: Rule,
            ) -> Checked<i32> {
                self.raw().member(name, names, rule)
            }
            fn number(&mut self, name: &'static str, names: &[(&str, i32)]) -> Checked<i32> {
                self.raw().number(name, names)
            }
            fn members(
                &mut self,
                name: &'static str,
                names: &[(&str, i32)],
                rule: Rule,
            ) -> Checked<Vec<i32>> {
                self.raw().members(name, names, rule)
            }
            fn mask(&mut self, name: &'static str, names: &[(&str, i32)]) -> Checked<i32> {
                self.raw().mask(name, names)
            }
            fn below(&mut self, name: &'static str, read: Reader<'_>) -> Checked<()> {
                self.raw().below(name, read)
            }
            fn each(&mut self, name: &'static str, read: Reader<'_>) -> Checked<()> {
                self.raw().each(name, read)
            }
            fn ignore(&mut self, why: Unused, names: &[&'static str]) {
                self.raw().ignore(why, names);
            }
        }
    };
}

mod ability;
mod animation;
mod animator;
#[cfg(test)]
mod card_tests;
mod combat;
mod common;
mod enemy;
mod enemy_skill;
mod flow;
mod modes;
mod projectile;
#[cfg(test)]
pub(crate) mod registered_tests;
mod search;
#[cfg(test)]
pub(crate) mod shipped;
mod skill;
mod talent;
pub(super) mod tile;
mod unread;
pub(in crate::stage) use combat::Beside;
use combat::FighterData;
pub(in crate::stage) use common::ActivePrefab;
pub(crate) use enemy::{BlockCondition, EnemyPrefab};

impl EnemyPrefab {
    /// get_delayToBorn 2B7CA2C, sampled separately by the scheduler and by BORN.
    pub(crate) fn birth_delay(&self, on_start: bool) -> f32 {
        if self.only_on_start && on_start {
            0.
        } else {
            self.delay
        }
    }
}
pub(in crate::stage) use enemy_skill::EnemySkillPrefab;
pub use modes::{Ability, Selector, Talent, Trigger, UnitAbility, UnitMode};
pub(in crate::stage) use modes::{EnemySkillPart, Graph};
pub(crate) use projectile::Launcher;
pub(in crate::stage) use skill::SkillPrefab;
pub(in crate::stage) use talent::{ModulePart, TalentPrefab, TraitPrefab};
use unread::Seen;
impl PrefabData {
    pub fn open(dir: &Path) -> std::result::Result<Self, read::LoadError> {
        Log::load(|log| Self::read(log, dir))
    }

    fn read(log: &Log, dir: &Path) -> Checked<Self> {
        let mut data = Self {
            effects: crate::parts::effect::Index::open(log, dir)?,
            schema: BTreeMap::new(),
            dynamics: BTreeMap::new(),
            module_records: BTreeMap::new(),
            manifest: dir.join("manifest.json"),
            enemies: BTreeMap::new(),
            tiles: BTreeMap::new(),
            assets: BTreeMap::new(),
            skills: BTreeMap::new(),
            units: BTreeMap::new(),
            fighters: BTreeMap::new(),
            modules: BTreeMap::new(),
        };
        let manifest = data.manifest.clone();
        let value = log.json(&manifest)?;
        let mut spines = Spines::default();
        let mut graphics = Vec::new();
        let root = Field::root(log, &manifest, &value);
        let parse = |name: &str| KINDS.iter().find(|(k, _)| *k == name).map(|&(_, k)| k);
        data.schema = Self::records(
            dir,
            root,
            &mut spines,
            parse,
            |entry, file, schema, spines| {
                let (_, kind, key, bundle, _) = entry;
                let owner = match kind {
                    RecordKind::Enemy => Some(key),
                    RecordKind::Prefab(AssetKind::Character) if entry.0 == "token" => Some(key),
                    RecordKind::Prefab(AssetKind::Skin) => {
                        Some(key.strip_suffix("_defaultskin").unwrap_or(key))
                    }
                    _ => None,
                };
                if let Some(pair) = owner.zip(bundle) {
                    graphics.push(pair);
                }
                data.record(entry, file, schema, spines)
            },
        )?;
        for (key, _) in &graphics {
            let Some(skin) = data.fighters.get(*key).and_then(|f| f.trap_skin.clone()) else {
                continue;
            };
            if let Some((_, skin_bundle)) = graphics.iter().find(|(k, _)| *k == skin) {
                let mut fighter = data.fighters.remove(*key).unwrap();
                let text = data.asset_record(AssetKind::Skin, &skin).unwrap();
                data.with_hierarchy(log, text, |h| {
                    fighter.graphic(h, false);
                    Ok(())
                })?;
                fighter.bind_skeletons(skin_bundle, &spines);
                data.fighters.insert((*key).to_owned(), fighter);
            }
        }
        for (key, bundle) in graphics {
            if let Some(fighter) = data.fighters.get_mut(key).filter(|f| f.trap_skin.is_none()) {
                fighter.bind_skeletons(bundle, &spines);
            }
        }
        Ok(data)
    }

    /// Check the export once; a component scan need not admit the enclosing unit as a fighter.
    fn records<'a, K>(
        dir: &Path,
        root: Field<'a>,
        spines: &mut Spines<'a>,
        parse: impl Fn(&str) -> Option<K>,
        mut visit: impl FnMut(
            Entry<'a, K>,
            PathBuf,
            &BTreeMap<String, Type>,
            &mut Spines<'a>,
        ) -> Checked<()>,
    ) -> Checked<BTreeMap<String, Type>> {
        let log = root.log;
        let mut m = root.object()?;
        let format = m.get("format")?;
        if format.string()? != "arknights-sim-prefab-data 1" {
            return Err(format.shape("arknights-sim-prefab-data 1"));
        }
        let schema_file = dir.join("schema.json");
        let (_, types) = checked(log, &schema_file, m.get("schema")?)?;
        let schema = schema(Field::root(log, &schema_file, &types))?;
        let bundles = m.optional("bundles").map(|b| spines.bundles(b)).transpose();
        let entries = m.get("prefabs")?.indexed()?;
        m.leave(&["resource", "source", "unread", "absent"]);
        m.close();
        let mut last = ("", "");
        every(entries.map(|item| {
            let entry = entry(item, last, &parse)?;
            let (name, _, key, _, _) = entry;
            last = (name, key);
            let file = dir.join(name).join(format!("{key}.json"));
            visit(entry, file, &schema, spines)
        }))?;
        bundles?;
        Ok(schema)
    }

    fn record<'a>(
        &mut self,
        (_, kind, key, bundle, digest): Entry<'a>,
        file: PathBuf,
        schema: &BTreeMap<String, Type>,
        spines: &mut Spines<'a>,
    ) -> Checked<()> {
        let log = digest.log;
        let (text, value) = checked(log, &file, digest)?;
        let seen = Seen::default();
        let h = || -> Result<_> {
            let h = hierarchy(&file, &value, schema, &seen)?;
            // The talent/skill catalogue checks component headers before any squad exists.
            // Combat uses a separate Seen, so these reads cannot mask a missing runtime read.
            if matches!(
                kind,
                RecordKind::Prefab(AssetKind::Character | AssetKind::Skill) | RecordKind::Module
            ) {
                for c in h.components.values() {
                    let d = &c.data;
                    if c.name.ends_with(".BlockedToggleChecker") {
                        d.flag("_useBlockAsMin")?;
                    }
                    if !modes::is_ability(c) {
                        continue;
                    }
                    if c.name.ends_with(".GlobalAuraAbility") {
                        d.bits("_interval")?;
                    }
                    if d.declares("_interruptableSubAbilityIndice") {
                        for index in d.get("_interruptableSubAbilityIndice")?.elements()? {
                            index.field.int()?;
                        }
                    }
                    d.get("_metadata")?.get("namedAsAlias")?.field.string()?;
                    d.flag("_attachPassiveBuffsOnDummy")?;
                    if d.declares("_cooldownKey") {
                        d.get("_cooldownKey")?.field.string()?;
                    }
                }
            }
            Ok(h)
        };
        let fail = |failure| log.report(failure);
        match kind {
            RecordKind::Enemy => {
                self.record_unit(key, &file, h(), false).map_err(fail)?;
                self.enemies.insert(key.into(), text);
            }
            RecordKind::Tile => {
                let verdict = tile::read(key, &h().map_err(fail)?);
                self.tiles.insert(key.into(), TileRecord { text, verdict });
            }
            RecordKind::Prefab(asset) => {
                let h = if asset == AssetKind::Character {
                    self.record_unit(key, &file, h(), true).map_err(fail)?
                } else {
                    Some(h().map_err(fail)?)
                };
                if let Some(h) = h {
                    let read = self.record_prefab(asset, key, &file, &h);
                    read.map_err(fail)?;
                }
                self.assets.insert((asset, key.into()), text);
            }
            RecordKind::Dynamic => {
                h().map_err(fail)?;
                self.dynamics.insert(key.into(), text);
            }
            RecordKind::Module => {
                let part = h().and_then(|h| ModulePart::read(&h)).map_err(fail)?;
                self.module_records.insert(key.into(), text);
                self.modules.insert(key.into(), part);
            }
            RecordKind::Data(asset) => {
                if asset == AssetKind::Bake {
                    let unit = key
                        .strip_suffix("_defaultskin")
                        .or_else(|| key.strip_suffix("_default"))
                        .unwrap_or(key);
                    self.fighter(unit).animations.bake(&file, &value);
                } else {
                    spines.insert(key, bundle, file, value).map_err(fail)?;
                }
                self.assets.insert((asset, key.into()), text);
            }
        }
        Ok(())
    }

    /// A broken reference anywhere in a unit's record, hierarchy links included, stays with the
    /// unit: every query about it reports the reference, and `None` is returned. Any other error
    /// fails the open, as does a broken reference in a record without a unit.
    fn record_unit<'a>(
        &mut self,
        key: &str,
        file: &Path,
        h: Result<Hierarchy<'a>>,
        character: bool,
    ) -> Result<Option<Hierarchy<'a>>> {
        let (unit, h) = match h.and_then(|h| Ok((modes::resolve(file, &h)?, h))) {
            Ok((graph, h)) => {
                let fighter = self.fighter(key);
                fighter.unit(&h, &graph, character);
                (Ok(graph), Some(h))
            }
            Err(Failure::Reference(e)) => (Err(e), None),
            Err(e) => return Err(e),
        };
        self.units.insert(key.into(), unit);
        Ok(h)
    }

    fn fighter(&mut self, key: &str) -> &mut FighterData {
        self.fighters.entry(key.into()).or_default()
    }

    fn record_prefab(
        &mut self,
        asset: AssetKind,
        key: &str,
        file: &Path,
        h: &Hierarchy<'_>,
    ) -> Result<()> {
        if asset == AssetKind::Skill {
            let skill = SkillPrefab::read(file, h)?;
            self.skills.insert(key.into(), skill);
        }
        if asset == AssetKind::Skin {
            if let Some(key) = key.strip_suffix("_defaultskin") {
                self.fighter(key).graphic(h, true);
            }
        }
        Ok(())
    }

    /// Whether a run can deploy the operator `id`, whatever its modes.
    fn check_operator(&self, log: &Log, id: &str) -> Checked<()> {
        let skin = format!("{id}_defaultskin");
        let known = |fighter: &FighterData| fighter.class.is_some();
        if self.fighters.get(id).is_some_and(|f| f.local_graphic) {
            self.check_unit(log, id)?;
            return self.missing_skeletons(log, id).map_or(Ok(()), Err);
        }
        if !self.fighters.get(id).is_some_and(known)
            || self.asset_record(AssetKind::Skin, &skin).is_none()
        {
            let rule = "require a registered character prefab and default skin";
            return Err(log.refuse(&self.manifest, id, Cards(rule)));
        }
        if self.fighters[id].has_faces() {
            Ok(())
        } else {
            Err(self.missing_skeletons(log, id).unwrap_or_else(|| {
                let rule = "require two distinct local spine faces with unique pathIDs";
                log.refuse(&self.manifest, skin, Abilities(rule))
            }))
        }
    }

    pub fn enemy_keys(&self) -> impl Iterator<Item = &str> {
        self.enemies.keys().map(String::as_str)
    }

    pub(super) fn manifest(&self) -> &Path {
        &self.manifest
    }

    /// Whether the enemy itself can be read, without its modes, skills and talents, of which
    /// [`GameData::load_enemy`](super::GameData::load_enemy) judges all.
    pub fn admit_enemy(&self, prefab_key: &str) -> std::result::Result<(), read::LoadError> {
        Log::load(|log| self.enemy(log, prefab_key).map(|_| ()))
    }

    /// The modes of an enemy or character prefab, in `_modes` order.
    pub fn modes(&self, key: &str) -> std::result::Result<&[UnitMode], read::LoadError> {
        Log::load(|log| self.graph(log, key).map(|g| &*g.modes))
    }

    pub(super) fn graph(&self, log: &Log, key: &str) -> Checked<&Graph> {
        match self.units.get(key) {
            Some(Ok(graph)) => Ok(graph),
            Some(Err(e)) => Err(log.report(Failure::Reference(e.clone()))),
            None => {
                let rule = Data("require an enemy or character prefab");
                Err(log.refuse(&self.manifest, key, rule))
            }
        }
    }

    pub(super) fn skill(&self, key: &str) -> Option<&SkillPrefab> {
        self.skills.get(key)
    }

    /// What the prefab says of the talents of an operator, in the order of `Graph::talents`.
    pub(super) fn talents(&self, character: &str) -> &[Judged<TalentPrefab>] {
        let fighter = self.fighters.get(character);
        fighter.map_or(&[], |fighter| &fighter.talents)
    }

    /// What the prefab says of the skills of an enemy, in the order of `Graph::enemy_skills`.
    pub(super) fn enemy_skills(&self, key: &str) -> &[Judged<EnemySkillPrefab>] {
        let fighter = self.fighters.get(key);
        fighter.map_or(&[], |fighter| &fighter.enemy_skills)
    }

    /// The `_traitAbility` of an operator.
    pub(super) fn own_trait(&self, character: &str) -> Option<&TraitPrefab> {
        let fighter = self.fighters.get(character);
        fighter.map(|fighter| &fighter.own_trait)
    }

    /// The part of a module by its `resKey`.
    pub(super) fn module_part(&self, log: &Log, part: &PartPrefab) -> Checked<&ModulePart> {
        let PartPrefab {
            file, path, key, ..
        } = part;
        match self.modules.get(key) {
            Some(Ok(part)) => Ok(part),
            Some(Err(broken)) => Err(log.broken(file, &format!("{path} {key} "), broken)),
            None => Err(log.refuse(file, path, Data("require this module prefab"))),
        }
    }

    pub(super) fn talent_prefab(&self, key: &str, d: &Talent) -> Option<&Judged<TalentPrefab>> {
        let graph = self.units.get(key)?.as_ref().ok()?;
        let i = graph.talents.iter().position(|t| std::ptr::eq(t, d))?;
        self.talents(key).get(i)
    }
    pub(super) fn talent_class(
        &self,
        key: &str,
        d: &Talent,
    ) -> Option<&dyn crate::entity::TalentClass> {
        if let Some(Ok(ModulePart::Talent(part))) = self.modules.get(key) {
            return Some(part.1.class.as_ref());
        }
        self.talent_prefab(key, d)?
            .as_ref()
            .ok()
            .map(|p| p.class.as_ref())
    }

    /// The records of whatever a member can launch a projectile from.
    pub(super) fn launchers<'a>(
        &'a self,
        character: &'a str,
        parameters: &'a MemberParameters,
        parts: &'a PartPrefabs,
    ) -> impl Iterator<Item = &'a str> {
        let skill = parameters.skill.as_ref();
        let skill = skill.and_then(|skill| skill.prefab_key.as_deref());
        let skill = skill.and_then(|key| self.asset_record(AssetKind::Skill, key));
        let parts = parts.talents.iter().chain(&parts.trait_ability);
        let parts = parts.filter_map(|part| self.module_records.get(&part.key));
        let own = self.asset_record(AssetKind::Character, character);
        own.into_iter()
            .chain(skill)
            .chain(parts.map(String::as_str))
    }

    /// The talent that this part of the module of a member adds.
    pub(super) fn module_talent(
        &self,
        log: &Log,
        part: Option<&PartPrefab>,
    ) -> Checked<Option<(&Talent, &TalentPrefab)>> {
        let Some(part) = part else {
            return Ok(None);
        };
        match self.module_part(log, part)? {
            ModulePart::Talent(talent) => Ok(Some((&talent.0, &talent.1))),
            ModulePart::Trait(_) => {
                Err(log.refuse(&part.file, &part.path, Data("require a talent")))
            }
        }
    }

    /// Every buff that the abilities of `character` name, its trait, the talents that
    /// these `parameters` unlock, their skill and these `parts` of its module.
    pub(super) fn requests<'a>(
        &'a self,
        character: &str,
        parameters: &MemberParameters,
        parts: &PartPrefabs,
    ) -> impl Iterator<Item = &'a Request> {
        let known = self
            .units
            .get(character)
            .and_then(|unit| unit.as_ref().ok());
        let known = known.into_iter().flat_map(|graph| &graph.talents);
        let known = known.zip(self.talents(character));
        let active = known.filter(|(known, _)| parameters.keyed(&known.key).is_some());
        let talents = active.flat_map(|(_, talent)| talent);
        let talents = talents.flat_map(TalentPrefab::buffs);
        let parts = parts.talents.iter().chain(&parts.trait_ability);
        let parts = parts.filter_map(|part| self.modules.get(&part.key)?.as_ref().ok());
        let own_trait = self.own_trait(character).into_iter();
        let own_trait = own_trait.flat_map(TraitPrefab::buffs);
        let commons = self.fighters.get(character).into_iter();
        let commons = commons.flat_map(|f| {
            f.actives
                .iter()
                .flat_map(ActivePrefab::buffs)
                .chain(&f.overlap_buffs)
        });
        let buffs = talents.chain(own_trait).chain(commons);
        let skill = parameters.skill.as_ref();
        let skill = skill.and_then(|skill| self.skill(skill.prefab_key.as_deref()?));
        let buffs = buffs.chain(parts.flat_map(ModulePart::buffs));
        buffs.chain(skill.into_iter().flat_map(SkillPrefab::buffs))
    }

    /// The enemies that the talents of `character` with these `parameters` bring into a level.
    pub(super) fn extra_enemies<'a>(
        &'a self,
        character: &str,
        parameters: &'a MemberParameters,
    ) -> impl Iterator<Item = &'a str> {
        let known = self.units.get(character);
        let known = known.and_then(|unit| unit.as_ref().ok()).into_iter();
        let known = known
            .flat_map(|graph| &graph.talents)
            .zip(self.talents(character));
        known.flat_map(|(own, talent)| {
            let talent = talent.as_ref().ok().zip(parameters.keyed(&own.key));
            talent.map_or(Vec::new(), |(talent, row)| {
                talent.class.extra_enemies(&row.board.blackboard)
            })
        })
    }

    pub fn enemy_record(&self, key: &str) -> Option<&str> {
        self.enemies.get(key).map(String::as_str)
    }

    pub fn tile_record(&self, key: &str) -> Option<&str> {
        self.tiles.get(key).map(|r| r.text.as_str())
    }

    /// What `record` holds, by the names of the fields.
    pub(super) fn named(&self, record: &str) -> Value {
        fn named(node: &Value, value: &Value) -> Value {
            let fields = node[3].as_array().map_or(&[][..], Vec::as_slice);
            match value {
                Value::Array(items) if fields.first().is_some_and(|own| own[0] == "Array") => {
                    let item = |item| named(&fields[0][3][1], item);
                    items.iter().map(item).collect()
                }
                Value::Array(items) => {
                    let names = fields
                        .iter()
                        .filter_map(|own| Some((own, own[1].as_str()?)));
                    let pair = |((own, name), item): ((&Value, &str), _)| {
                        (name.to_owned(), named(own, item))
                    };
                    Value::Object(names.zip(items).map(pair).collect())
                }
                _ => value.clone(),
            }
        }
        let record: Value = serde_json::from_str(record).expect("opening the data has read it");
        let objects = record.as_array().into_iter().flatten();
        let object = |object: &Value| {
            let class = self.schema.get(object[1].as_str()?)?;
            Some(named(&class.tree, &object[2]))
        };
        objects.filter_map(object).collect()
    }

    pub fn asset_record(&self, kind: AssetKind, key: &str) -> Option<&str> {
        self.assets.get(&(kind, key.into())).map(String::as_str)
    }

    pub(crate) fn tile(&self, key: &str) -> Option<&Judged<tile::Definition>> {
        self.tiles.get(key).map(|r| &r.verdict)
    }

    pub(crate) fn enemy(&self, log: &Log, key: &str) -> Checked<&EnemyPrefab> {
        if !self.enemies.contains_key(key) {
            let rule = Enemies("SPAWN requires an enemy prefab");
            return Err(log.refuse(&self.manifest, format!("enemy {key}"), rule));
        }
        self.graph(log, key)?;
        let own = self.fighters[key].enemy.as_ref();
        let own = own.expect("a resolved enemy is read");
        own.as_ref()
            .map_err(|broken| self.broken(log, key, "", broken))
    }
}

struct Type {
    mono: bool,
    tree: Value,
}

fn schema(root: Field<'_>) -> Checked<BTreeMap<String, Type>> {
    let mut types = BTreeMap::new();
    for item in root.items()? {
        let mut o = item.object()?;
        let key = o.get("type")?;
        let name = key.string()?;
        if name.is_empty()
            || types
                .last_key_value()
                .is_some_and(|(prev, _): (&String, _)| prev.as_str() >= name)
        {
            return Err(key.shape("strictly increasing nonempty type key"));
        }
        let mono = o.get("class")?.string()? == "MonoBehaviour";
        let tree = o.get("tree")?.value;
        o.leave(&["script", "assembly"]);
        o.close();
        types.insert(
            name.to_owned(),
            Type {
                mono,
                tree: tree.clone(),
            },
        );
    }
    Ok(types)
}

/// A value outside a load, whose caller decides what an error means.
fn plain<'a>(file: &'a Path, value: &'a Value) -> Field<'a, &'static str, ()> {
    Field {
        log: (),
        file,
        path: "",
        value,
    }
}

#[derive(Clone)]
enum ObjectPath<'p> {
    Root(usize, &'p str),
    Member(&'p Self, &'static str),
    Element(&'p Self, usize),
}

impl std::fmt::Display for ObjectPath<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Root(i, name) => write!(f, "objects[{i}].{name}"),
            Self::Member(parent, name) => write!(f, "{parent}.{name}"),
            Self::Element(parent, i) => write!(f, "{parent}[{i}]"),
        }
    }
}

#[derive(Clone)]
struct Slot<'a, 'p> {
    field: Field<'a, ObjectPath<'p>, ()>,
    node: &'a Value,
    seen: &'a Seen,
}

impl<'a, 'p> Slot<'a, 'p> {
    fn get(&self, name: &'static str) -> Result<Slot<'a, '_>> {
        let path = ObjectPath::Member(&self.field.path, name);
        let file = self.field.file;
        let (i, node) = self.node[3]
            .as_array()
            .and_then(|fields| fields.iter().enumerate().find(|(_, n)| n[1] == name))
            .ok_or_else(|| shape(file, path.to_string(), "named schema field"))?;
        let value = self
            .field
            .value
            .get(i)
            .ok_or_else(|| shape(file, path.to_string(), "positional field"))?;
        self.seen.add(value);
        Ok(Slot {
            field: Field {
                log: (),
                path,
                value,
                file,
            },
            node,
            seen: self.seen,
        })
    }

    fn typed(&self, ty: &'static str) -> Result<&Field<'a, ObjectPath<'p>, ()>> {
        if self.node[0] != ty {
            return Err(self.field.shape(ty));
        }
        Ok(&self.field)
    }

    fn elements(&self) -> Result<impl Iterator<Item = Slot<'a, '_>>> {
        let array = &self.node[3][0];
        if array[0] != "Array" {
            return Err(self.field.shape("schema array"));
        }
        let node = &array[3][1];
        Ok(self
            .field
            .array()?
            .iter()
            .enumerate()
            .map(move |(i, value)| Slot {
                field: Field {
                    path: ObjectPath::Element(&self.field.path, i),
                    value,
                    ..self.field
                },
                node,
                seen: self.seen,
            }))
    }

    fn bits(&self, name: &'static str) -> Result<u32> {
        self.get(name)?.typed("float")?.bits()
    }

    fn vector<const N: usize>(&self, axes: [&'static str; N]) -> Result<[u32; N]> {
        let mut bits = [0; N];
        for (dst, axis) in bits.iter_mut().zip(axes) {
            *dst = self.bits(axis)?;
        }
        Ok(bits)
    }

    fn flag(&self, name: &'static str) -> Result<u8> {
        let slot = self.get(name)?;
        u8::try_from(slot.typed("UInt8")?.int()?).map_err(|_| slot.field.shape("UInt8 integer"))
    }

    /// Enemy.BodyDirectionPolicy (cs 476747): four ways or two.
    fn body_policy(&self) -> Result<bool> {
        let policy = self.get("_bodyDirectionPolicy")?;
        match policy.typed("int")?.int()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(policy.field.shape("body direction policy 0 or 1")),
        }
    }

    // Prefab indices 0/1/2 map to native masks 1/2/4: index 2 is neutral, mask 2 is enemy.
    fn side(&self) -> Result<BattleSide> {
        let side = self.get("_sideTypeIndex")?;
        match side.typed("int")?.int()? {
            0 => Ok(BattleSide::Ally),
            1 => Ok(BattleSide::Enemy),
            2 => Ok(BattleSide::Neutral),
            _ => Err(side.field.shape("side index 0, 1 or 2")),
        }
    }

    fn pointer(&self) -> Result<(i32, i64)> {
        if !self.node[0]
            .as_str()
            .is_some_and(|t| t.starts_with("PPtr<"))
            || self.field.array()?.len() != 2
        {
            return Err(self.field.shape("PPtr [m_FileID,m_PathID]"));
        }
        Ok((
            self.get("m_FileID")?.typed("int")?.int()?,
            self.get("m_PathID")?.typed("SInt64")?.i64()?,
        ))
    }

    fn broken(&self, problem: ReferenceProblem) -> Failure {
        match self.pointer() {
            Ok((file_id, path_id)) => Failure::Reference(ReferenceError {
                file: self.field.file.into(),
                path: self.field.path.to_string(),
                file_id,
                path_id,
                problem,
            }),
            Err(e) => e,
        }
    }

    /// What `ids` holds for the local object this PPtr names, or `None` for null.
    fn target(&self, ids: &HashMap<i64, usize>) -> Result<Option<usize>> {
        match self.pointer()? {
            (0, 0) => Ok(None),
            (0, id) => match ids.get(&id) {
                Some(&index) => Ok(Some(index)),
                None => Err(self.broken(ReferenceProblem::Missing)),
            },
            _ => Err(self.broken(ReferenceProblem::External)),
        }
    }

    fn required(&self, ids: &HashMap<i64, usize>) -> Result<usize> {
        let missing = || self.broken(ReferenceProblem::Missing);
        self.target(ids)?.ok_or_else(missing)
    }
}

/// An object of a prefab whose reader is that of a table too.
struct Raw<'a>(&'a Faults<'a>, &'a Slot<'a, 'a>);

impl Raw<'_> {
    /// The `slot` that has the field `name`, if `read` takes it.
    fn take<T>(
        &self,
        name: &'static str,
        read: impl FnOnce(&Slot<'_, '_>) -> Result<T>,
    ) -> Checked<T> {
        let read = self.1.get(name).and_then(|slot| read(&slot));
        read.map_err(|_| self.0.reject(name, Data("require a field of its type")))
    }
}

/// Whoever takes the component closes it with all that is below it.
impl Fields for Raw<'_> {
    fn reject(&self, name: &'static str, rule: Rule) -> Reported {
        self.0.reject(name, rule)
    }
    fn truth(&mut self, name: &'static str) -> Checked<bool> {
        match self.1.flag(name) {
            Ok(flag @ 0..=1) => Ok(flag == 1),
            _ => Err(self.0.reject(name, Data("require 0 or 1"))),
        }
    }
    fn wide(&mut self, name: &'static str) -> Checked<i64> {
        self.take(name, |s| s.field.i64())
    }
    fn whole(&mut self, name: &'static str) -> Checked<i32> {
        self.take(name, |slot| slot.field.int())
    }
    fn real(&mut self, name: &'static str) -> Checked<f32> {
        let bits = self.take(name, |slot| slot.field.bits());
        let number = bits.map(f32::from_bits)?;
        let finite = number.is_finite().then_some(number);
        finite.ok_or_else(|| self.0.reject(name, Data("require a finite number")))
    }
    fn word(&mut self, name: &'static str) -> Checked<Option<String>> {
        let word = self.take(name, |slot| slot.field.string().map(str::to_owned))?;
        Ok(Some(word).filter(|word| !word.is_empty()))
    }
    fn words(&mut self, name: &'static str) -> Checked<Vec<String>> {
        self.take(name, |slot| {
            let words = slot.elements()?;
            words.map(|w| w.field.string().map(str::to_owned)).collect()
        })
    }
    fn numbers(&mut self, name: &'static str) -> Checked<Vec<i32>> {
        self.take(name, |slot| {
            slot.elements()?.map(|number| number.field.int()).collect()
        })
    }
    fn member(&mut self, name: &'static str, names: &[(&str, i32)], rule: Rule) -> Checked<i32> {
        let number = self.whole(name)?;
        let known = names.iter().any(|&(_, known)| known == number);
        known
            .then_some(number)
            .ok_or_else(|| self.0.reject(name, rule))
    }
    fn number(&mut self, name: &'static str, _: &[(&str, i32)]) -> Checked<i32> {
        self.whole(name)
    }
    fn members(
        &mut self,
        name: &'static str,
        names: &[(&str, i32)],
        rule: Rule,
    ) -> Checked<Vec<i32>> {
        let numbers = self.numbers(name)?;
        let known = |number| names.iter().any(|&(_, known)| known == number);
        let all = names.is_empty() || numbers.iter().all(|&number| known(number));
        all.then_some(numbers)
            .ok_or_else(|| self.0.reject(name, rule))
    }
    fn mask(&mut self, name: &'static str, names: &[(&str, i32)]) -> Checked<i32> {
        let bits = known_bits(self.whole(name)?, names);
        bits.ok_or_else(|| self.0.reject(name, MASK))
    }
    fn below(&mut self, name: &'static str, read: Reader<'_>) -> Checked<()> {
        let missing = |_| self.0.reject(name, Data("require an object"));
        let slot = self.1.get(name).map_err(missing)?;
        read(&mut Raw(&self.0.below(&format!("{name}.")), &slot))
    }
    fn each(&mut self, name: &'static str, read: Reader<'_>) -> Checked<()> {
        let missing = |_| self.0.reject(name, Data("require a list"));
        let list = self.1.get(name).map_err(missing)?;
        let items = list.elements().map_err(missing)?.enumerate();
        let each = every(items.map(|(i, item)| {
            let f = self.0.below(&format!("{name}[{i}]."));
            read(&mut Raw(&f, &item))
        }));
        each.map(|_| ())
    }
    fn ignore(&mut self, why: Unused, names: &[&'static str]) {
        self.1.ignore(why, names);
    }
}

/// The BuffData of whatever gives a buff in this `place`.
fn request(f: &Faults<'_>, d: &Slot<'_, '_>, place: Place) -> Checked<Request> {
    let request = crate::parts::buff::request(&mut Raw(f, d), place)?;
    if let Request::Own(data) = &request {
        place(f, data);
    }
    Ok(request)
}

pub(super) struct Enemy {
    pub class: Judged<Arc<dyn UnitClass>>,
    pub side: BattleSide,
    pub sideways: bool,
    pub height: u32,
    pub block: i32,
}

pub(super) struct Rigidbody {
    pub kind: i32,
    pub simulated: bool,
    pub auto_mass: bool,
    pub mass: u32,
    pub drag: u32,
    pub gravity: u32,
    pub interpolate: i32,
    pub constraints: i32,
    /// `m_CollisionDetection`, without which it is discrete.
    pub continuous: bool,
}

pub(super) enum Kind<'a> {
    Enemy(Enemy),
    BasicCharacter {
        class: Arc<dyn UnitClass>,
        /// `_withdrawCostRecoverRatio`.
        refund: f32,
    },
    Skeleton(i32, i64),
    Rigidbody2D(Rigidbody),
    CircleCollider2D {
        radius: u32,
        offset: [u32; 2],
        trigger: bool,
    },
    BoxCollider2D {
        trigger: bool,
        offset: [u32; 2],
        size: [u32; 2],
    },
    CapsuleCollider2D {
        trigger: bool,
        offset: [u32; 2],
        size: [u32; 2],
        direction: i32,
    },
    SingleSpineAnimator {
        skeleton: Option<usize>,
    },
    Tile {
        class: crate::parts::tile::New,
        key: &'a str,
        height: u32,
        offset: u32,
        forced_collider: u8,
    },
    Other,
}

pub(super) struct Component<'a> {
    id: i64,
    data: Slot<'a, 'a>,
    pub name: &'a str,
    pub mono: bool,
    pub owner: usize,
    pub kind: Kind<'a>,
}

pub(super) struct Node<'a> {
    pub name: &'a str,
    pub active: bool,
    /// Of Unity.
    pub layer: i32,
    pub parent: Option<usize>,
    pub position: [u32; 3],
    pub rotation: [u32; 4],
    pub scale: [u32; 3],
}

/// Keys follow the links, never the record position: each GameObject in pre-order, its components
/// right after it.
pub(super) struct Hierarchy<'a> {
    ids: HashMap<i64, usize>,
    pub nodes: Vec<Node<'a>>,
    pub components: BTreeMap<usize, Component<'a>>,
}

impl Hierarchy<'_> {
    /// The GameObject `node` and those above it.
    pub(super) fn chain(&self, node: usize) -> impl Iterator<Item = usize> + '_ {
        std::iter::successors(Some(node), |&n| self.nodes[n].parent)
    }
}

struct PrefabObject<'a> {
    id: i64,
    name: &'a str,
    mono: bool,
    data: Slot<'a, 'a>,
}

impl<'a> PrefabObject<'a> {
    fn kind(&self, ids: &HashMap<i64, usize>) -> Result<Kind<'a>> {
        let d = &self.data;
        if let Some(unit) = self.unit()? {
            return Ok(unit);
        }
        Ok(match self.name {
            "Spine.Unity.SkeletonAnimation" => {
                let (file, id) = d.get("skeletonDataAsset")?.pointer()?;
                Kind::Skeleton(file, id)
            }
            "Rigidbody2D" => Kind::Rigidbody2D(Rigidbody {
                kind: d.get("m_BodyType")?.typed("int")?.int()?,
                simulated: d.get("m_Simulated")?.typed("bool")?.bool()?,
                auto_mass: d.get("m_UseAutoMass")?.typed("bool")?.bool()?,
                mass: d.bits("m_Mass")?,
                drag: d.bits("m_LinearDrag")?,
                gravity: d.bits("m_GravityScale")?,
                interpolate: d.get("m_Interpolate")?.typed("int")?.int()?,
                constraints: d.get("m_Constraints")?.typed("int")?.int()?,
                continuous: d.get("m_CollisionDetection")?.typed("int")?.int()? != 0,
            }),
            "CircleCollider2D" => Kind::CircleCollider2D {
                radius: d.bits("m_Radius")?,
                offset: d.get("m_Offset")?.vector(["x", "y"])?,
                trigger: d.get("m_IsTrigger")?.typed("bool")?.bool()?,
            },
            "BoxCollider2D" => Kind::BoxCollider2D {
                trigger: d.get("m_IsTrigger")?.typed("bool")?.bool()?,
                offset: d.get("m_Offset")?.vector(["x", "y"])?,
                size: d.get("m_Size")?.vector(["x", "y"])?,
            },
            "CapsuleCollider2D" => Kind::CapsuleCollider2D {
                trigger: d.get("m_IsTrigger")?.typed("bool")?.bool()?,
                offset: d.get("m_Offset")?.vector(["x", "y"])?,
                size: d.get("m_Size")?.vector(["x", "y"])?,
                direction: d.get("m_Direction")?.typed("int")?.int()?,
            },
            "Torappu.Battle.SingleSpineAnimator" => Kind::SingleSpineAnimator {
                skeleton: d.get("_skeleton")?.target(ids)?,
            },
            name => match TILES.iter().find(|(own, _)| *own == name) {
                Some((_, class)) => Kind::Tile {
                    class: *class,
                    key: d.get("_tileKey")?.typed("string")?.string()?,
                    height: d.bits("_height")?,
                    offset: d.bits("_locateHeightOffset")?,
                    forced_collider: d.flag("_forceBoxCollider")?,
                },
                None => Kind::Other,
            },
        })
    }

    /// A class of units, which [`UNITS`] names.
    fn unit(&self) -> Result<Option<Kind<'a>>> {
        let d = &self.data;
        let Some(&(_, kind, read)) = UNITS.iter().find(|(name, ..)| *name == self.name) else {
            return Ok(None);
        };
        let class = Faults::read(|f| read(&mut Raw(f, d)));
        Ok(Some(match kind {
            UnitKind::Character => {
                let refund = f32::from_bits(d.bits("_withdrawCostRecoverRatio")?);
                let class = class.map_err(|broken| {
                    let (field, rule) = &broken[0];
                    let path = format!("{}.{field}", d.field.path);
                    shape(d.field.file, path, rule.map(Rule::text).unwrap_or_default())
                })?;
                if !refund.is_finite() {
                    return Err(shape(
                        d.field.file,
                        "_withdrawCostRecoverRatio".into(),
                        "require a finite number",
                    ));
                }
                Kind::BasicCharacter { class, refund }
            }
            UnitKind::Enemy => Kind::Enemy(Enemy {
                class,
                side: d.side()?,
                sideways: d.body_policy()?,
                height: d.bits("_height")?,
                block: d.get("_blockVolume")?.typed("int")?.int()?,
            }),
        }))
    }
}

struct Objects<'a> {
    ids: HashMap<i64, usize>,
    list: Vec<PrefabObject<'a>>,
}

impl<'a> Objects<'a> {
    fn read(
        root: &Field<'a, &'static str, ()>,
        schema: &'a BTreeMap<String, Type>,
        seen: &'a Seen,
    ) -> Result<Self> {
        let items = root.array()?;
        let mut ids = HashMap::with_capacity(items.len());
        let mut list = Vec::with_capacity(items.len());
        for (i, item) in items.iter().enumerate() {
            let error = |expected| shape(root.file, format!("objects[{i}]"), expected);
            let Some([id, key, value]) = item.as_array().map(Vec::as_slice) else {
                return Err(error("[pathID,type,value]"));
            };
            let field = |name, value| Field {
                log: (),
                path: ObjectPath::Root(i, name),
                value,
                file: root.file,
            };
            let id = field("pathID", id).i64()?;
            if id == 0 || ids.insert(id, i).is_some() {
                return Err(error("unique nonzero pathID"));
            }
            let name = field("type", key).string()?;
            let ty = schema
                .get(name)
                .ok_or_else(|| error("type declared in schema"))?;
            let data = Slot {
                field: field(name, value),
                node: &ty.tree,
                seen,
            };
            list.push(PrefabObject {
                id,
                name,
                mono: ty.mono,
                data,
            });
        }
        Ok(Self { ids, list })
    }

    /// The index of the object a link names, which must be a Transform or a GameObject.
    fn linked(&self, link: &Slot<'a, '_>, class: &'static str) -> Result<usize> {
        let index = link.required(&self.ids)?;
        let actual = self.list[index].name;
        if actual != class {
            return Err(link.broken(ReferenceProblem::Class {
                expected: class,
                actual: actual.into(),
            }));
        }
        Ok(index)
    }

    /// The one Transform without a father.
    fn root(&self, record: &Field<'a, &'static str, ()>) -> Result<usize> {
        let mut root = None;
        let transforms = self.list.iter().enumerate();
        for (i, t) in transforms.filter(|(_, o)| o.name == "Transform") {
            let father = t.data.get("m_Father")?;
            if father.target(&self.ids)?.is_none() && root.replace(i).is_some() {
                return Err(father.field.shape("parent Transform; one root is allowed"));
            }
        }
        root.ok_or_else(|| record.shape("one root Transform without m_Father"))
    }
}

fn hierarchy<'a>(
    file: &'a Path,
    record: &'a Value,
    schema: &'a BTreeMap<String, Type>,
    seen: &'a Seen,
) -> Result<Hierarchy<'a>> {
    let root = plain(file, record);
    let objects = Objects::read(&root, schema, seen)?;
    let mut ids = HashMap::with_capacity(objects.list.len());
    let mut visit = |object: &PrefabObject<'a>| {
        let key = ids.len();
        match ids.insert(object.id, key) {
            None => Ok(key),
            Some(_) => Err(object.data.field.shape("one link from the hierarchy")),
        }
    };
    let mut nodes = Vec::new();
    let mut found = Vec::new();
    let mut pending = vec![(objects.root(&root)?, None)];
    while let Some((transform, parent)) = pending.pop() {
        let t = &objects.list[transform].data;
        let go = objects.linked(&t.get("m_GameObject")?, "GameObject")?;
        let object = &objects.list[go];
        visit(object)?;
        let mut own = false;
        let pairs = object.data.get("m_Component")?;
        for pair in pairs.elements()? {
            let link = pair.get("component")?;
            let index = link.required(&objects.ids)?;
            let c = &objects.list[index];
            // A GameObject has no m_GameObject, so it cannot pass as a component.
            let owner = c.data.get("m_GameObject")?;
            if owner.required(&objects.ids)? != go {
                return Err(owner.field.shape("owning GameObject"));
            }
            own |= index == transform;
            if c.name == "Transform" && index != transform {
                return Err(link.field.shape("one Transform"));
            }
            found.push((visit(c)?, c, nodes.len()));
        }
        if !own {
            return Err(pairs.field.shape("one Transform"));
        }
        let start = pending.len();
        for child in t.get("m_Children")?.elements()? {
            let index = objects.linked(&child, "Transform")?;
            let father = objects.list[index].data.get("m_Father")?;
            if father.required(&objects.ids)? != transform {
                return Err(father.field.shape("Transform that lists it in m_Children"));
            }
            pending.push((index, Some(nodes.len())));
        }
        pending[start..].reverse();
        nodes.push(Node {
            name: object.data.get("m_Name")?.typed("string")?.string()?,
            active: object.data.get("m_IsActive")?.typed("bool")?.bool()?,
            layer: object.data.get("m_Layer")?.typed("unsigned int")?.int()?,
            parent,
            position: t.get("m_LocalPosition")?.vector(["x", "y", "z"])?,
            rotation: t.get("m_LocalRotation")?.vector(["x", "y", "z", "w"])?,
            scale: t.get("m_LocalScale")?.vector(["x", "y", "z"])?,
        });
    }
    if let Some(lost) = objects.list.iter().find(|o| !ids.contains_key(&o.id)) {
        return Err(lost
            .data
            .field
            .shape("object linked from the root GameObject"));
    }
    let mut components = BTreeMap::new();
    for (key, c, owner) in found {
        let component = Component {
            id: c.id,
            name: c.name,
            mono: c.mono,
            owner,
            data: c.data.clone(),
            kind: c.kind(&ids)?,
        };
        components.insert(key, component);
    }
    Ok(Hierarchy {
        ids,
        nodes,
        components,
    })
}

// 2FDB1E4 appends under a parent, not at the end of the component walk.
#[test]
fn a_module_grants_between_its_parent_and_the_next_component() {
    use super::assembly::Assembly;
    use super::parameters::{Conversion, MemberTables};
    use crate::engine::BlackboardValue::Number;
    use crate::parts::buff::BuffTable;
    let log = Log::default();
    let data = Path::new("data");
    let tables = MemberTables::open(&log, data).unwrap();
    let m = super::Member {
        character: "char_143_ghost".into(),
        card: 1,
        phase: 2,
        level: 50,
        potential: 0,
        favor: 0,
        skill: 0,
        skill_level: 1,
        module: Some(super::Module {
            id: "uniequip_002_ghost".into(),
            level: 2,
        }),
    };
    let row = tables
        .convert(&log, &m, &tables.character_file, Conversion::default())
        .unwrap();
    let mut prefabs = PrefabData::open(Path::new("prefab_data")).unwrap();
    let mut last = prefabs
        .units
        .remove("char_284_spot")
        .unwrap()
        .unwrap()
        .talents
        .remove(0);
    let graph = prefabs
        .units
        .get_mut(&m.character)
        .unwrap()
        .as_mut()
        .unwrap();
    let first = &mut graph.talents[0];
    first.object.clone_from(&row.prefabs.talents[0].original);
    first.parent = vec![0];
    first.order = vec![0, 0];
    first.scaled = true;
    first.scale_keys = Some(vec!["x".into(), "attack@x".into()]);
    first.attack_index = Some(modes::ModeIndices {
        index: 0,
        extra: vec![],
    });
    last.key = "3".into();
    last.order = vec![1, 0];
    graph.talents.push(last);
    let mut p = row.parameters;
    let mut third = p.talents[0].clone();
    third.prefab_key = Some("3".into());
    p.talents.insert(1, third);
    for (c, n) in p.talents.iter_mut().zip([1., 3., 2.]) {
        c.board.blackboard.put("order", Number(n));
    }
    let first = &mut p.talents[0].board.blackboard;
    first.put("x", Number(3.));
    first.put("attack@x", Number(3.));
    let buffs = BuffTable::new(data);
    for (parts, expected) in [(0, &[1., 3.][..]), (1, &[1., 2., 3.][..])] {
        let mut p = p.clone();
        if parts == 0 {
            p.talents.pop();
        }
        for scale in [1., 2.] {
            p.skill
                .as_mut()
                .unwrap()
                .board
                .blackboard
                .put("talent_scale", Number(scale));
            let (_, plan) = Assembly::member(
                &prefabs,
                &buffs,
                &m,
                p.clone(),
                &row.prefabs.talents[..parts],
            );
            let grants: Vec<_> = plan
                .talents
                .iter()
                .map(|t| t.working.number("order").unwrap())
                .collect();
            assert_eq!(grants, expected);
            // 2A87044 projects attack@ from the original board, not the scaled talent copy.
            assert_eq!(plan.talents[0].working.number("x"), Some(3. * scale));
            assert_eq!(plan.mode_boards[0].number("x"), Some(3.));
        }
    }
}

#[test]
fn attack_clips_follow_the_skeleton_references_not_the_asset_names() {
    let data = PrefabData::open(Path::new("prefab_data")).unwrap();
    // Two different external file indices point to the same skeleton, without a bake.
    for key in ["enemy_5056_yrnorm", "enemy_5068_iznsbr"] {
        let (clip, _) = data.fighters[key].animations.plays("Attack").unwrap();
        assert_eq!(clip.duration, Some(1.), "{key}");
        assert_eq!(clip.event, None, "{key}");
    }
    for (key, duration, event) in [
        ("enemy_1037_lunsbr", 0x3f800000, 0x3ecccccd),
        ("enemy_1043_zomsbr", 0x3f800000, 0x3ecccccd),
        ("enemy_1043_zomsbr_2", 0x3f800000, 0x3ecccccd),
        ("enemy_1044_zomstr", 0x3fc44444, 0x3f5dddde),
        ("enemy_1061_zomshd", 0x3f800000, 0x3eeeeeef),
    ] {
        let (clip, _) = data.fighters[key].animations.plays("Attack").unwrap();
        assert_eq!(clip.duration.map(f32::to_bits), Some(duration), "{key}");
        assert_eq!(clip.event.map(f32::to_bits), Some(event), "{key}");
    }
}

#[test]
fn real_enemy_prefabs_decode_initial_side_and_class() {
    let log = &Log::default();
    let dir = Path::new("prefab_data");
    let file = dir.join("schema.json");
    let types = log.json(&file).unwrap();
    let schema = schema(Field::root(log, &file, &types)).unwrap();
    let thing = |mode, accepts, sp| {
        format!("PropLikeEnemy {{ mode: {mode}, accepts: {accepts}, has_sp: {sp} }}")
    };
    let common = || "EnemyClass".to_owned();
    for (key, side, class) in [
        ("enemy_1007_slime", BattleSide::Enemy, common()),
        ("enemy_3001_upeopl", BattleSide::Neutral, common()),
        ("enemy_3004_speople", BattleSide::Neutral, common()),
        ("enemy_1313_wdfmr", BattleSide::Enemy, common()),
        (
            "enemy_10059_cjgfod",
            BattleSide::Neutral,
            thing("None", "None", false),
        ),
        (
            "enemy_1204_msfhu",
            BattleSide::Enemy,
            thing("None", "Some(2)", false),
        ),
        (
            "enemy_1288_duskls",
            BattleSide::Enemy,
            thing("Some(1)", "None", false),
        ),
        (
            "enemy_9023_acdums",
            BattleSide::Enemy,
            thing("None", "None", true),
        ),
    ] {
        let file = dir.join(format!("enemy/{key}.json"));
        let record = log.json(&file).unwrap();
        let seen = Seen::default();
        let h = hierarchy(&file, &record, &schema, &seen).unwrap();
        let read = h.components.values().find_map(|c| match &c.kind {
            Kind::Enemy(unit) if c.owner == 0 => {
                Some((unit.side, format!("{:?}", unit.class.as_ref().unwrap())))
            }
            _ => None,
        });
        assert_eq!(read, Some((side, class)), "{key}");
    }
}
