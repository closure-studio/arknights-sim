use super::parameters::{MemberParameters, PartPrefab, PartPrefabs};
use crate::engine::UnitClass;
use crate::entity::BattleSide;
use crate::parts::buff::{Place, Request};
use crate::parts::tile::TILES;
use crate::parts::unit::{UNITS, UnitKind};
use crate::read::Rule::{Abilities, Cards, Data, Enemies};
use crate::read::{
    self, Broken, Failure, Fault, Faults, Field, Fields, Log, MASK, Reader, ReferenceError,
    ReferenceProblem, Reported, Rule, Topic, Unused, every, known_bits, shape,
};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

struct Record {
    file: Arc<Path>,
    /// The one that lists it, at `index`.
    manifest: Arc<Path>,
    bundle: Option<Arc<str>>,
    zero_mix: bool,
    mix: Option<Arc<crate::entity::SpineMix>>,
    digest: Arc<str>,
    index: usize,
    loaded: OnceLock<std::result::Result<Box<Loaded>, read::LoadError>>,
}

impl Record {
    fn contents(&self, log: &Log) -> Checked<(String, Value)> {
        let path = format!("prefabs[{}].fnv1a64", self.index);
        checked(log, &self.file, &self.manifest, path, &self.digest)
    }

    /// The same one, not yet read: what a unit makes of its record depends on others.
    fn unread(&self) -> Self {
        Self {
            file: Arc::clone(&self.file),
            manifest: Arc::clone(&self.manifest),
            bundle: self.bundle.clone(),
            zero_mix: self.zero_mix,
            mix: self.mix.clone(),
            digest: Arc::clone(&self.digest),
            index: self.index,
            loaded: OnceLock::new(),
        }
    }
}

struct Loaded {
    text: String,
    value: Value,
    part: Part,
    tree: Arc<colliders::Tree>,
}

enum Part {
    Unit(Box<FighterData>),
    Tile(Box<Judged<tile::Definition>>),
    Skill(Box<SkillPrefab>),
    Module(Box<Judged<ModulePart>>),
    Scripts(Vec<Script>),
    Raw,
}

pub(crate) struct Script {
    pub name: String,
    pub fields: Value,
}

impl Script {
    pub fn object<'a>(&'a self, log: &'a Log, file: &'a Path) -> Checked<read::Object<'a>> {
        let mut field = Field::root(log, file, &self.fields);
        field.path.clone_from(&self.name);
        let mut o = field.object()?;
        o.serialized();
        o.ignore(
            Unused::Native,
            &["m_GameObject", "m_Enabled", "m_Script", "m_Name"],
        );
        Ok(o)
    }
}

/// A record that is not what its schema says stops its own reading. Whoever opens it reports that, and
/// whoever asks for a unit reports the broken reference in it.
type Result<T> = std::result::Result<T, Failure>;
/// What a check finds in a record that is what its schema says goes to its [`Log`] or [`Faults`].
type Checked<T> = read::Result<T>;
/// What a run reads in a record, or everything in it that no run executes.
pub(in crate::stage) type Judged<T> = std::result::Result<T, Vec<Broken>>;

/// The directories and kinds in the export manifest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AssetKind {
    Bake,
    Character,
    DynamicAbility,
    Enemy,
    EnvSystem,
    GlobalBuff,
    Module,
    Projectile,
    Skill,
    Skin,
    Spine,
    Tile,
    Token,
}

const KINDS: [(&str, AssetKind); 13] = [
    ("bake", AssetKind::Bake),
    ("character", AssetKind::Character),
    ("dynamicability", AssetKind::DynamicAbility),
    ("enemy", AssetKind::Enemy),
    ("envsystem", AssetKind::EnvSystem),
    ("globalbuff", AssetKind::GlobalBuff),
    ("module", AssetKind::Module),
    ("projectile", AssetKind::Projectile),
    ("skill", AssetKind::Skill),
    ("skin", AssetKind::Skin),
    ("spine", AssetKind::Spine),
    ("tile", AssetKind::Tile),
    ("token", AssetKind::Token),
];
const KIND_NAMES: &str = "bake, character, dynamicability, enemy, envsystem, globalbuff, module, projectile, skill, skin, spine, tile or token";

fn record_file(dir: &Path, kind: &str, key: &str) -> PathBuf {
    let folder = if matches!(kind, "bake" | "spine") {
        "animation"
    } else {
        "prefabs"
    };
    dir.join(folder).join(kind).join(format!("{key}.json"))
}

pub struct PrefabData {
    resource: String,
    pub(crate) effects: Option<Arc<crate::parts::effect::Index>>,
    schema: Arc<BTreeMap<String, Type>>,
    schema_digest: String,
    pub(crate) manifest: PathBuf,
    records: BTreeMap<AssetKind, BTreeMap<Arc<str>, Record>>,
    externals: Arc<BTreeMap<String, Vec<String>>>,
    pub(super) scene_heights: Arc<BTreeMap<String, SceneHeight>>,
    legacy: Arc<legacy::Index>,
    /// The skeletons by their bundle and path ID.
    local: Arc<BTreeMap<(String, i64), String>>,
}

/// `own` and the rows of `base` that it lacks.
fn over<K: Clone + Ord, V: Clone>(
    own: BTreeMap<K, V>,
    base: Option<&Arc<BTreeMap<K, V>>>,
) -> Arc<BTreeMap<K, V>> {
    match base {
        Some(base) if own.is_empty() => Arc::clone(base),
        Some(base) => {
            let mut all = BTreeMap::clone(base);
            all.extend(own);
            Arc::new(all)
        }
        None => Arc::new(own),
    }
}

fn checked(
    log: &Log,
    file: &Path,
    manifest: &Path,
    path: String,
    digest: &str,
) -> Checked<(String, Value)> {
    let text = log.text(file)?;
    let hash = text.bytes().fold(0xcbf29ce484222325, |state, byte| {
        (state ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    if digest != format!("{hash:016x}") {
        return Err(log.shape(
            manifest,
            path,
            "matching FNV-1a64 as 16 lowercase hex digits",
        ));
    }
    let value = log.parse(file, text.as_bytes())?;
    Ok((text, value))
}

#[derive(Clone)]
pub(super) struct SceneHeight {
    pub highland: f32,
    pub baked: BTreeMap<(i32, i32), f32>,
}

fn scene_heights(field: Field<'_>, resource: &str) -> Checked<BTreeMap<String, SceneHeight>> {
    let mut root = field.object()?;
    let version = root.get("resource")?;
    version.require(
        version.string()? == resource,
        Data("require the manifest resource"),
    )?;
    let mut heights = BTreeMap::new();
    let mut last = "";
    let levels = root.get("levels")?;
    for row in levels.indexed()? {
        let mut row = row.object()?;
        let key = row.get("level")?;
        let name = key.string()?;
        let Some((_, stem)) = name.rsplit_once('/') else {
            return Err(key.shape("a scene level path"));
        };
        if name <= last
            || name
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return Err(key.shape("strictly increasing scene level paths"));
        }
        last = name;
        let bundle = row.get("bundle")?;
        bundle.require(
            bundle.string()? == format!("scenes/{name}/{stem}.ab"),
            Data("require this level's scene bundle"),
        )?;
        let md5 = row.get("md5")?;
        let hex = md5.string()?;
        md5.require(
            hex.len() == 32 && hex.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f')),
            Data("require 32 lowercase MD5 digits"),
        )?;
        let field = row.get("height")?;
        let height = f32::from_bits(field.bits()?);
        field.require(
            height.is_finite() && height >= 0.,
            Data("require finite nonnegative highland height"),
        )?;
        let mut baked = BTreeMap::new();
        if let Some(cells) = row.optional("baked") {
            for cell in cells.nonempty()? {
                let mut fields = cell.object()?;
                let pos = (fields.int("row")?, fields.int("col")?);
                let value = fields.get("height")?;
                let bits = value.bits()?;
                value.require(
                    pos.0 >= 0
                        && pos.1 >= 0
                        && baked.last_key_value().is_none_or(|(last, _)| pos > *last)
                        && (bits == 0 || bits == height.to_bits()),
                    Data("require sorted unique baked tiles with zero or scene height"),
                )?;
                baked.insert(pos, f32::from_bits(bits));
                fields.close();
            }
        }
        heights.insert(
            name.to_owned(),
            SceneHeight {
                highland: height,
                baked,
            },
        );
        row.close();
    }
    levels.require(!heights.is_empty(), Data("require at least one scene"))?;
    root.close();
    Ok(heights)
}

#[test]
fn sparse_scene_heights_are_ordered_and_bounded() {
    let mut table = serde_json::json!({"resource":"v", "levels":[{
        "level":"a/b", "bundle":"scenes/a/b/b.ab", "md5":"0".repeat(32), "height":"3e800000",
        "baked":[{"row":0,"col":1,"height":"00000000"},{"row":1,"col":0,"height":"3e800000"}]
    }]});
    let load = |value: &Value| {
        scene_heights(
            Field::root(&Log::default(), Path::new("heights.json"), value),
            "v",
        )
    };
    let heights = load(&table).unwrap();
    assert_eq!(heights["a/b"].baked[&(0, 1)], 0.);
    assert_eq!(heights["a/b"].baked[&(1, 0)], 0.25);
    table["levels"][0]["baked"][1]["row"] = 0.into();
    assert!(load(&table).is_err());
    table["levels"][0]["baked"][1]["row"] = 1.into();
    table["levels"][0]["baked"][1]["height"] = "3f800000".into();
    assert!(load(&table).is_err());
}

type Entry<'a> = (&'a str, AssetKind, &'a str, Option<&'a str>, Field<'a>);

fn entry<'a>(item: Field<'a>, last: (&str, &str)) -> Checked<Entry<'a>> {
    let mut item = item.object()?;
    let field = item.get("kind")?;
    let kind = field.string()?;
    let &(_, parsed) = KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .ok_or_else(|| field.shape(KIND_NAMES))?;

    let name = item.get("key")?;
    let key = name.string()?;
    if key.is_empty()
        || !key.bytes().enumerate().all(|(i, b)| {
            b.is_ascii_alphanumeric() || b"_-".contains(&b) || i > 0 && b".[]& #".contains(&b)
        })
    {
        return Err(name.shape("a prefab key matching the exporter"));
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
            fn nullable(&mut self, name: &'static str) -> Checked<Option<String>> {
                self.raw().nullable(name)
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
mod legacy;
pub use legacy::LegacyClip;
pub(crate) mod colliders;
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
pub(crate) use combat::AnimationPlan;
pub(in crate::stage) use combat::{Beside, FighterData};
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
pub(in crate::stage) use talent::{ModulePart, TalentPrefab};
use unread::Seen;
impl PrefabData {
    pub(crate) fn unit_effects(&self) -> Option<&Arc<crate::parts::effect::Index>> {
        self.effects.as_ref()
    }

    /// A partial index can stand in for the global one only if no routing can draw.
    pub(crate) fn visual_action(&self, key: &str) -> bool {
        !key.is_empty()
            && self
                .effects
                .as_ref()
                .is_some_and(|index| index.visual_on_any_unit(key))
    }

    pub fn resource(&self) -> &str {
        &self.resource
    }

    pub fn open(dir: &Path) -> std::result::Result<Self, read::LoadError> {
        Log::load(|log| Self::read(log, dir, None))
    }

    /// Opens an export that only needs the records in which it differs from `base`. A schema with the digest
    /// of that of `base` is not read again, and need not be there.
    pub fn open_over(dir: &Path, base: &Self) -> std::result::Result<Self, read::LoadError> {
        Log::load(|log| Self::read(log, dir, Some(base)))
    }

    /// Leaves out every record of this kind.
    pub fn without(mut self, kind: AssetKind) -> Self {
        self.records.remove(&kind);
        self
    }

    fn read(log: &Log, dir: &Path, base: Option<&Self>) -> Checked<Self> {
        let manifest = dir.join("manifest.json");
        let value = log.json(&manifest)?;
        let mut m = Field::root(log, &manifest, &value).object()?;
        let format = m.get("format")?;
        if format.string()? != "battle-asset-data" {
            return Err(format.shape("current battle asset format"));
        }
        let id = m.get("static_id")?;
        if id.string()?.len() != 64 || !id.string()?.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err(id.shape("static JSON SHA-256"));
        }
        let rules = m.get("rules")?;
        if rules.string()?.is_empty() {
            return Err(rules.shape("non-empty export rules"));
        }
        let inventory = m.get("files")?;
        let files = inventory
            .value
            .as_object()
            .ok_or_else(|| inventory.shape("file inventory"))?;
        let schema_file = dir.join("schema.json");
        let digest = m.get("schema")?;
        let schema_digest = digest.string()?.to_owned();
        let schema = match base.filter(|base| base.schema_digest == schema_digest) {
            Some(base) => Arc::clone(&base.schema),
            None => {
                let path = digest.path.clone();
                let (_, types) = checked(log, &schema_file, &manifest, path, &schema_digest)?;
                Arc::new(schema(log, &schema_file, types)?)
            }
        };
        let mut externals = BTreeMap::new();
        for b in m.get("bundles")?.indexed()? {
            let mut b = b.object()?;
            let name = b.get("name")?;
            let files = every(
                b.get("externals")?
                    .indexed()?
                    .map(|file| file.string().map(str::to_owned)),
            )?;
            b.close();
            if externals.insert(name.string()?.to_owned(), files).is_some() {
                return Err(name.shape("unique bundle name"));
            }
        }
        let mut zero_mix = BTreeSet::new();
        for field in m.get("zeroMixBundles")?.indexed()? {
            let name = field.string()?;
            if !externals.contains_key(name) || !zero_mix.insert(name) {
                return Err(field.shape("a unique bundle from bundles"));
            }
        }
        let entries = m.get("prefabs")?.indexed()?;
        let version = m.get("resource")?;
        let resource = version.string()?;
        if resource.is_empty() || base.is_some_and(|p| p.resource != resource) {
            return Err(version.shape("matching non-empty resource version"));
        }
        let heights = if let Some(digest) = m.optional("sceneHeights") {
            let file = dir.join("scenes/heights.json");
            let (_, table) = checked(log, &file, &manifest, digest.path.clone(), digest.string()?)?;
            scene_heights(Field::root(log, &file, &table), resource)?
        } else {
            BTreeMap::new()
        };
        m.leave(&["source", "unread", "absent"]);
        m.close();
        let mut last = ("", "");
        let listed: Arc<Path> = manifest.as_path().into();
        let mut records = BTreeMap::<_, BTreeMap<Arc<str>, Record>>::new();
        let mut local = BTreeMap::new();
        every(entries.enumerate().map(|(index, item)| {
            let (name, kind, key, bundle, digest) = entry(item, last)?;
            last = (name, key);
            let file = record_file(dir, name, key);
            if kind == AssetKind::Spine {
                let pair = key.split_once('_').and_then(|(cab, id)| {
                    Some((cab.strip_prefix("CAB-")?, id.parse::<i64>().ok()?))
                });
                if let Some((bundle, (_, id))) = bundle.zip(pair) {
                    let id = (bundle.to_owned(), id);
                    if local.insert(id, key.to_owned()).is_some() {
                        return Err(log.shape(
                            &file,
                            "skeletonDataAsset.pathID".into(),
                            "unique pathID in its bundle",
                        ));
                    }
                }
            }
            let record = Record {
                file: file.into(),
                manifest: Arc::clone(&listed),
                bundle: bundle.map(Arc::from),
                zero_mix: bundle.is_some_and(|name| zero_mix.contains(name)),
                mix: None,
                index,
                digest: digest.string()?.into(),
                loaded: OnceLock::new(),
            };
            records.entry(kind).or_default().insert(key.into(), record);
            Ok(())
        }))?;
        if files.contains_key("animation/mixes.json") {
            let mix_file = dir.join("animation/mixes.json");
            let value = log.json(&mix_file)?;
            animation::mixes(
                Field::root(log, &mix_file, &value),
                resource,
                records.entry(AssetKind::Spine).or_default(),
            )?;
        }
        for (&kind, rows) in base.iter().flat_map(|base| &base.records) {
            let rows = rows
                .iter()
                .map(|(key, row)| (Arc::clone(key), row.unread()));
            let own = records.insert(kind, rows.collect());
            let all = records.entry(kind).or_default();
            all.extend(own.into_iter().flatten());
        }
        let legacy = if files.contains_key("animation/legacy/clips.json")
            || files.contains_key("provenance/legacy.json")
        {
            Arc::new(legacy::open(log, dir, resource)?)
        } else {
            base.map(|p| Arc::clone(&p.legacy)).unwrap_or_default()
        };
        let effects = if files.contains_key("effects/index.json") {
            Some(crate::parts::effect::Index::open(log, dir)?)
        } else {
            base.and_then(|p| p.effects.clone())
        };
        Ok(Self {
            resource: resource.to_owned(),
            manifest,
            schema,
            schema_digest,
            records,
            externals: over(externals, base.map(|base| &base.externals)),
            scene_heights: over(heights, base.map(|p| &p.scene_heights)),
            legacy,
            local: over(local, base.map(|base| &base.local)),
            effects,
        })
    }

    /// The names of assets fold case, those of pools do not. The exporter writes prefabs in lower case and
    /// skeletons as they are.
    fn entry(&self, kind: AssetKind, key: &str) -> Option<&Record> {
        let records = self.records.get(&kind)?;
        records.get(key).or_else(|| {
            let upper = key.bytes().any(|b| b.is_ascii_uppercase());
            upper.then(|| records.get(key.to_lowercase().as_str()))?
        })
    }

    fn load(&self, log: &Log, kind: AssetKind, key: &str) -> Checked<Option<&Loaded>> {
        let Some(record) = self.entry(kind, key) else {
            return Ok(None);
        };
        let loaded = record.loaded.get_or_init(|| {
            Log::load(|log| {
                let (text, value) = record.contents(log)?;
                let (part, tree) = self.decode(log, kind, key, record, &value, None)?;
                Ok(Box::new(Loaded {
                    text,
                    value,
                    part,
                    tree,
                }))
            })
        });
        loaded
            .as_deref()
            .map(Some)
            .map_err(|e| log.report_all(e.failures().iter().cloned()))
    }

    fn decode(
        &self,
        log: &Log,
        kind: AssetKind,
        key: &str,
        record: &Record,
        value: &Value,
        skin: Option<&str>,
    ) -> Checked<(Part, Arc<colliders::Tree>)> {
        use AssetKind::*;
        let file = &record.file;
        if matches!(kind, Bake | Spine) {
            return Ok((Part::Raw, Arc::default()));
        }
        let seen = Seen::default();
        let h = || -> Result<_> {
            let h = hierarchy(file, value, &self.schema, &seen)?;
            if matches!(kind, Character | Token | Skill | Module) {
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
        if matches!(kind, Enemy | Character | Token) {
            let mut fighter = Box::<FighterData>::default();
            let mut tree = Arc::default();
            match h().and_then(|h| Ok((modes::resolve(file, &h)?, h))) {
                Ok((graph, h)) => {
                    tree =
                        colliders::Tree::read(self, &h, key, kind, Some(&graph)).map_err(fail)?;
                    fighter.unit(&h, &graph, kind);
                    fighter.graph = Some(Ok(graph));
                    fighter.bind_graphic(log, self, key, &h, skin)?;
                }
                Err(Failure::Reference(e)) => fighter.graph = Some(Err(e)),
                Err(e) => return Err(fail(e)),
            }
            return Ok((Part::Unit(fighter), tree));
        }
        let h = h().map_err(fail)?;
        let tree = colliders::Tree::read(self, &h, key, kind, None).map_err(fail)?;
        let part = match kind {
            EnvSystem | GlobalBuff => {
                let mut scripts = Vec::new();
                for c in h.components.values().filter(|c| c.name != "Transform") {
                    let name = common::short(c.name).to_owned();
                    if !c.mono || (kind == GlobalBuff && (c.owner != 0 || !scripts.is_empty())) {
                        return Err(Field::root(log, file, value).unregistered(&name));
                    }
                    let fields = Self::fields(c.data.node, c.data.field.value);
                    scripts.push(Script { name, fields });
                }
                Part::Scripts(scripts)
            }
            Tile => Part::Tile(Box::new(tile::read(key, &h, self))),
            // Some skill assets are standalone talents, not castable skills.
            Skill
                if h.nodes.len() == 1
                    && !h
                        .components
                        .values()
                        .any(|c| c.data.declares("_maxTriggerTime"))
                    && modes::lone_talent(&h)
                        .map_err(fail)?
                        .is_some_and(|t| t.ability.is_some()) =>
            {
                Part::Raw
            }
            Skill => Part::Skill(Box::new(SkillPrefab::read(file, &h).map_err(fail)?)),
            Module => Part::Module(Box::new(ModulePart::read(&h).map_err(fail)?)),
            _ => Part::Raw,
        };
        Ok((part, tree))
    }

    pub(super) fn tree(
        &self,
        log: &Log,
        kind: AssetKind,
        key: &str,
    ) -> Checked<Arc<colliders::Tree>> {
        Ok(self
            .load(log, kind, key)?
            .expect("resolved prefab")
            .tree
            .clone())
    }

    fn unit_kind(&self, key: &str) -> Option<AssetKind> {
        [AssetKind::Character, AssetKind::Token, AssetKind::Enemy]
            .into_iter()
            .find(|kind| self.entry(*kind, key).is_some())
    }

    fn unit(&self, log: &Log, key: &str) -> Checked<Option<&FighterData>> {
        let Some(kind) = self.unit_kind(key) else {
            return Ok(None);
        };
        match &self.load(log, kind, key)?.unwrap().part {
            Part::Unit(unit) => Ok(Some(unit)),
            _ => unreachable!(),
        }
    }

    pub(in crate::stage) fn fighter(&self, key: &str) -> &FighterData {
        self.unit(&Log::default(), key)
            .expect("checked unit")
            .expect("resolved unit")
    }

    /// Whether a run can deploy the operator `id`, whatever its modes.
    fn check_operator(&self, log: &Log, id: &str) -> Checked<()> {
        let skin = format!("{id}_defaultskin");
        let known = |fighter: &FighterData| fighter.class.is_some();
        let fighter = self.unit(log, id)?;
        if fighter.is_some_and(|f| f.local_graphic) {
            self.check_unit(log, id)?;
            return self.missing_skeletons(log, id).map_or(Ok(()), Err);
        }
        if !fighter.is_some_and(known) || self.entry(AssetKind::Skin, &skin).is_none() {
            let rule = "require a registered character prefab and default skin";
            return Err(log.refuse(&self.manifest, id, Cards(rule)));
        }
        if fighter.unwrap().has_faces() {
            Ok(())
        } else {
            Err(self.missing_skeletons(log, id).unwrap_or_else(|| {
                let rule = "require a distinct local spine with a unique pathID for each face";
                log.refuse(&self.manifest, skin, Abilities(rule))
            }))
        }
    }

    pub fn enemy_keys(&self) -> impl Iterator<Item = &str> {
        self.records
            .get(&AssetKind::Enemy)
            .into_iter()
            .flat_map(|rows| rows.keys())
            .map(|key| &**key)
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
        match self.unit(log, key)?.and_then(|f| f.graph.as_ref()) {
            Some(Ok(graph)) => Ok(graph),
            Some(Err(e)) => Err(log.report(Failure::Reference(e.clone()))),
            None => {
                let rule = Data("require an enemy or character prefab");
                Err(log.refuse(&self.manifest, key, rule))
            }
        }
    }

    pub(super) fn skill(&self, log: &Log, key: &str) -> Option<&SkillPrefab> {
        match &self.load(log, AssetKind::Skill, key).ok()??.part {
            Part::Skill(skill) => Some(skill),
            Part::Raw => None,
            _ => unreachable!(),
        }
    }

    fn module(&self, log: &Log, key: &str) -> Checked<Option<&Judged<ModulePart>>> {
        Ok(self.load(log, AssetKind::Module, key)?.map(|record| {
            let Part::Module(part) = &record.part else {
                unreachable!()
            };
            part.as_ref()
        }))
    }

    /// What the prefab says of the talents of an operator, in the order of `Graph::talents`.
    pub(super) fn talents(&self, character: &str) -> &[Judged<TalentPrefab>] {
        &self.fighter(character).talents
    }

    /// What the prefab says of the skills of an enemy, in the order of `Graph::enemy_skills`.
    pub(super) fn enemy_skills(&self, key: &str) -> &[Judged<EnemySkillPrefab>] {
        &self.fighter(key).enemy_skills
    }

    /// The part of a module by its `resKey`.
    pub(super) fn module_part(&self, log: &Log, part: &PartPrefab) -> Checked<&ModulePart> {
        let PartPrefab {
            file, path, key, ..
        } = part;
        match self.module(log, key)? {
            Some(Ok(part)) => Ok(part),
            Some(Err(broken)) => Err(log.broken(file, &format!("{path} {key} "), broken)),
            None => Err(log.refuse(file, path, Data("require this module prefab"))),
        }
    }

    pub(super) fn talent_prefab(&self, key: &str, d: &Talent) -> Option<&Judged<TalentPrefab>> {
        let fighter = self.unit(&Log::default(), key).ok()??;
        let graph = fighter.graph.as_ref()?.as_ref().ok()?;
        let i = graph.talents.iter().position(|t| std::ptr::eq(t, d))?;
        fighter.talents.get(i)
    }
    pub(super) fn talent_class(
        &self,
        key: &str,
        d: &Talent,
    ) -> Option<&dyn crate::entity::TalentClass> {
        if let Some(Ok(module)) = self.module(&Log::default(), key).ok()? {
            return Some(module.talent.as_ref()?.1.class.as_ref());
        }
        self.talent_prefab(key, d)?
            .as_ref()
            .ok()
            .map(|p| p.class.as_ref())
    }

    /// The records of whatever a member can launch a projectile from.
    pub(super) fn launchers<'a>(
        &'a self,
        log: &'a Log,
        character: &'a str,
        parameters: &'a MemberParameters,
        parts: &'a PartPrefabs,
    ) -> impl Iterator<Item = &'a Value> {
        let skill = parameters
            .skill
            .as_ref()
            .and_then(|skill| skill.prefab_key.as_deref());
        let skill = skill.and_then(|key| self.value(log, AssetKind::Skill, key).ok().flatten());
        let parts = parts.talents.iter().chain(&parts.trait_ability);
        let parts =
            parts.filter_map(|part| self.value(log, AssetKind::Module, &part.key).ok().flatten());
        let own = self
            .unit_kind(character)
            .and_then(|kind| self.value(log, kind, character).ok().flatten());
        own.into_iter().chain(skill).chain(parts)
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
        match &self.module_part(log, part)?.talent {
            Some((talent, prefab)) => Ok(Some((talent, prefab))),
            None => Err(log.refuse(&part.file, &part.path, Data("require a talent"))),
        }
    }

    /// The enemies that the talents of `character` with these `parameters` bring into a level.
    pub(super) fn extra_enemies<'a>(
        &'a self,
        character: &str,
        parameters: &'a MemberParameters,
    ) -> impl Iterator<Item = &'a str> {
        let known = self
            .unit(&Log::default(), character)
            .ok()
            .flatten()
            .into_iter()
            .flat_map(|f| {
                f.graph
                    .iter()
                    .flatten()
                    .flat_map(|g| &g.talents)
                    .zip(&f.talents)
            });
        known.flat_map(|(own, talent)| {
            let talent = talent.as_ref().ok().zip(parameters.keyed(&own.key));
            talent.map_or(Vec::new(), |(talent, row)| {
                talent.class.extra_enemies(&row.board.blackboard)
            })
        })
    }

    pub fn enemy_record(&self, key: &str) -> Option<&str> {
        self.asset_record(AssetKind::Enemy, key)
    }

    pub fn tile_record(&self, key: &str) -> Option<&str> {
        self.asset_record(AssetKind::Tile, key)
    }

    fn fields(node: &Value, value: &Value) -> Value {
        let fields = node[3].as_array().map_or(&[][..], Vec::as_slice);
        match value {
            Value::String(s) if node[0] == "float" => u32::from_str_radix(s, 16)
                .ok()
                .filter(|_| s.len() == 8)
                .map(|bits| Value::from(f32::from_bits(bits)))
                .unwrap_or_else(|| value.clone()),
            Value::Array(items) if fields.first().is_some_and(|own| own[0] == "Array") => {
                let item = |item| Self::fields(&fields[0][3][1], item);
                items.iter().map(item).collect()
            }
            Value::Array(items) => {
                let names = fields
                    .iter()
                    .filter_map(|own| Some((own, own[1].as_str()?)));
                let pair = |((own, name), item): ((&Value, &str), _)| {
                    (name.to_owned(), Self::fields(own, item))
                };
                Value::Object(names.zip(items).map(pair).collect())
            }
            _ => value.clone(),
        }
    }

    pub(crate) fn scripts(
        &self,
        log: &Log,
        kind: AssetKind,
        key: &str,
    ) -> Checked<(&Path, &[Script])> {
        let key = key.to_lowercase();
        let name = KINDS.iter().find(|(_, k)| *k == kind).unwrap().0;
        let Some(record) = self.load(log, kind, &key)? else {
            return Err(log.refuse(
                &self.manifest,
                format!("{name}/{key}"),
                Data("require this level prefab"),
            ));
        };
        let file = &self.entry(kind, &key).unwrap().file;
        match &record.part {
            Part::Scripts(scripts) if !scripts.is_empty() => Ok((file, scripts)),
            _ => Err(log.refuse(file, key, Data("require a level component"))),
        }
    }

    pub(super) fn dynamic_record(&self, log: &Log, key: &str) -> Checked<&Value> {
        self.value(log, AssetKind::DynamicAbility, key)?
            .ok_or_else(|| {
                log.refuse(
                    &self.manifest,
                    format!("dynamicability/{key}"),
                    Rule::Levels("require a dynamic ability prefab"),
                )
            })
    }

    pub(super) fn named(&self, record: &Value) -> Value {
        let objects = record.as_array().into_iter().flatten();
        let object = |object: &Value| {
            let class = self.schema.get(object[1].as_str()?)?;
            Some(Self::fields(&class.tree, &object[2]))
        };
        objects.filter_map(object).collect()
    }

    pub(super) fn contains(&self, kind: AssetKind, key: &str) -> bool {
        self.entry(kind, key).is_some()
    }

    pub(super) fn value(&self, log: &Log, kind: AssetKind, key: &str) -> Checked<Option<&Value>> {
        Ok(self.load(log, kind, key)?.map(|r| &r.value))
    }

    /// Distinguish an unlisted key from an unreadable or damaged record.
    pub fn record(
        &self,
        kind: AssetKind,
        key: &str,
    ) -> std::result::Result<Option<&str>, read::LoadError> {
        Log::load(|log| Ok(self.load(log, kind, key)?.map(|r| r.text.as_str())))
    }

    pub fn asset_record(&self, kind: AssetKind, key: &str) -> Option<&str> {
        self.record(kind, key).ok().flatten()
    }

    pub(crate) fn tile(&self, log: &Log, key: &str) -> Checked<Option<&Judged<tile::Definition>>> {
        Ok(self.load(log, AssetKind::Tile, key)?.map(|r| {
            let Part::Tile(tile) = &r.part else {
                unreachable!()
            };
            tile.as_ref()
        }))
    }

    pub(crate) fn enemy(&self, log: &Log, key: &str) -> Checked<&EnemyPrefab> {
        if !self.contains(AssetKind::Enemy, key) {
            let rule = Enemies("SPAWN requires an enemy prefab");
            return Err(log.refuse(&self.manifest, format!("enemy {key}"), rule));
        }
        self.graph(log, key)?;
        let own = self.fighter(key).enemy.as_ref();
        let own = own.expect("a resolved enemy is read");
        own.as_ref()
            .map_err(|broken| self.broken(log, key, "", broken))
    }
}

#[derive(Clone)]
struct Type {
    mono: bool,
    tree: Value,
}

fn schema(log: &Log, file: &Path, mut value: Value) -> Checked<BTreeMap<String, Type>> {
    let mut types = BTreeMap::new();
    let items = value
        .as_array_mut()
        .ok_or_else(|| log.shape(file, String::new(), "array"))?;
    for item in items {
        let mut field = Field::root(log, file, item);
        field.path.push_str("[]");
        let mut o = field.object()?;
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
        o.get("tree")?;
        o.leave(&["script", "assembly"]);
        o.close();
        types.insert(
            name.to_owned(),
            Type {
                mono,
                tree: item["tree"].take(),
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
        // Unity encodes step tangents as infinity, also allowed by BattleAssetExporter.
        if matches!(name, "inSlope" | "outSlope") && number.is_infinite() {
            return Ok(number);
        }
        let finite = number.is_finite().then_some(number);
        finite.ok_or_else(|| self.0.reject(name, Data("require a finite number")))
    }
    fn nullable(&mut self, name: &'static str) -> Checked<Option<String>> {
        self.take(name, |slot| slot.field.string().map(str::to_owned))
            .map(Some)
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
    pub name: &'static str,
    pub class: Judged<Arc<dyn UnitClass>>,
    pub side: BattleSide,
    pub sideways: bool,
    pub height: u32,
    pub block: i32,
}

pub(super) struct Rigidbody {
    pub kind: i32,
    pub sleeping: i32,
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
        name: &'static str,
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
    SingleSpineAnimator,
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

    /// Collider axes and origin relative to an ancestor (Unity 570310, 579F70).
    fn frame(
        &self,
        node: usize,
        root: usize,
        facing: impl Fn(usize) -> Option<u8>,
    ) -> (crate::entity::Frame, f32) {
        let mut axes = [[1., 0., 0.], [0., 1., 0.]];
        let mut plain = axes;
        let mut origin = [0.; 3];
        for n in self.chain(node).take_while(|&n| n != root) {
            let own = &self.nodes[n];
            let rotation = own.rotation.map(f32::from_bits);
            let [scale, place] = [own.scale, own.position].map(|v| v.map(f32::from_bits));
            let turn = |v: [f32; 3]| match facing(n) {
                None => crate::entity::rotate(rotation, v),
                Some(d) => {
                    let (x, y) = crate::engine::turned_up((v[0], v[1]), (4 - d) % 4);
                    [x, y, v[2]]
                }
            };
            let turned = |v: [f32; 3]| turn([0, 1, 2].map(|i| v[i] * scale[i]));
            axes = axes.map(turned);
            plain = plain.map(turn);
            let at = turned(origin);
            origin = [0, 1, 2].map(|i| at[i] + place[i]);
        }
        let along = |i: usize| (0..3).map(|k| axes[i][k] * plain[i][k]).sum::<f32>();
        let frame = crate::entity::Frame {
            axes: axes.map(|[x, y, _]| (x, y)),
            x_depth: axes[0][2],
            lossy: [along(0), along(1)],
            origin: (origin[0], origin[1]),
        };
        (frame, origin[2])
    }
}

struct PrefabObject<'a> {
    id: i64,
    name: &'a str,
    mono: bool,
    data: Slot<'a, 'a>,
}

impl<'a> PrefabObject<'a> {
    fn kind(&self) -> Result<Kind<'a>> {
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
                sleeping: {
                    let mode = d.get("m_SleepingMode")?;
                    match mode.typed("int")?.int()? {
                        n @ 0..=2 => n,
                        _ => return Err(mode.field.shape("NeverSleep, StartAwake or StartAsleep")),
                    }
                },
                simulated: d.get("m_Simulated")?.typed("bool")?.bool()?,
                auto_mass: d.get("m_UseAutoMass")?.typed("bool")?.bool()?,
                mass: d.bits("m_Mass")?,
                drag: d.bits("m_LinearDrag")?,
                gravity: d.bits("m_GravityScale")?,
                interpolate: d.get("m_Interpolate")?.typed("int")?.int()?,
                constraints: d.get("m_Constraints")?.typed("int")?.int()?,
                continuous: d.get("m_CollisionDetection")?.typed("int")?.int()? != 0,
            }),
            "CircleCollider2D" | "CircleCollider2D+PhysicsMaterial2D" => Kind::CircleCollider2D {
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
            "Torappu.Battle.SingleSpineAnimator" => Kind::SingleSpineAnimator,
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
        let Some(&(name, kind, read)) = UNITS.iter().find(|(name, ..)| *name == self.name) else {
            return Ok(None);
        };
        let name = common::short(name);
        let class = Faults::read(|f| read(&mut Raw(f, d)));
        Ok(Some(match kind {
            UnitKind::Character => {
                let refund = f32::from_bits(d.bits("_withdrawCostRecoverRatio")?);
                let class = class.map_err(|broken| {
                    let (field, fault) = &broken[0];
                    let path = format!("{}.{field}", d.field.path);
                    let expected = match fault {
                        Fault::Rule(rule) => rule.text(),
                        Fault::Unread | Fault::Unregistered(_) => "",
                    };
                    shape(d.field.file, path, expected)
                })?;
                if !refund.is_finite() {
                    return Err(shape(
                        d.field.file,
                        "_withdrawCostRecoverRatio".into(),
                        "require a finite number",
                    ));
                }
                Kind::BasicCharacter {
                    name,
                    class,
                    refund,
                }
            }
            UnitKind::Enemy => Kind::Enemy(Enemy {
                name,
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
            // The pool switches the root on, whatever the prefab says (49FC8F8).
            active: object.data.get("m_IsActive")?.typed("bool")?.bool()? || parent.is_none(),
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
            kind: c.kind()?,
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
    let data = Path::new("data/gamedata");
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
        skin: None,
        module: Some(super::Module {
            id: "uniequip_002_ghost".into(),
            level: 2,
        }),
    };
    let row = tables
        .convert(&log, &m, &tables.character_file, Conversion::default())
        .unwrap();
    let mut prefabs = PrefabData::open(Path::new("data/prefabs")).unwrap();
    fn test_graph<'a>(data: &'a mut PrefabData, key: &str) -> &'a mut Graph {
        data.graph(&Log::default(), key).unwrap();
        let record = data
            .records
            .get_mut(&AssetKind::Character)
            .unwrap()
            .get_mut(key)
            .unwrap();
        let Part::Unit(unit) = &mut record.loaded.get_mut().unwrap().as_mut().unwrap().part else {
            unreachable!()
        };
        unit.graph.as_mut().unwrap().as_mut().unwrap()
    }
    let mut last = test_graph(&mut prefabs, "char_284_spot").talents.remove(0);
    let graph = test_graph(&mut prefabs, &m.character);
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
                None,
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
fn legacy_clip_tracks_the_parent_not_the_renderer() {
    let data = PrefabData::open(Path::new("data/prefabs")).unwrap();
    let skin = data.entry(AssetKind::Skin, "skin_emp_wild").unwrap();
    let bundle = skin.bundle.as_deref().unwrap();
    let id = -1112310606206907090_i64;
    assert!(data.legacy_clip(bundle, 0, id).is_none());
    let emp = data.legacy_clip(bundle, 4, id).unwrap();
    assert_eq!((emp.name.as_str(), emp.wrap_mode), ("Take 001", 0));
    assert_eq!(emp.first.to_bits(), 0x3f2aaaaa);
    assert_eq!(emp.last.to_bits(), 0x40288889);
    assert_eq!(emp.paths.len(), 30);
    assert!(emp.paths.iter().any(|p| p == "S_common_emp_joint_00"));
    assert!(!emp.paths.iter().any(|p| p.ends_with("/S_common_emp_00")));
    let file = Path::new("data/prefabs/animation/legacy/clips.json");
    let index = Log::default().json(file).unwrap();
    let clip = index["clips"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["pathID"] == id)
        .unwrap();
    let tracks = clip["curves"].as_array().unwrap();
    assert_eq!(tracks.len(), 3);
    assert!(tracks.iter().all(|t| t["path"] == "S_common_emp_joint_00"));
}

#[test]
fn attack_clips_follow_the_skeleton_references_not_the_asset_names() {
    let data = PrefabData::open(Path::new("data/prefabs")).unwrap();
    // Two external file indices point to the same skeleton.
    for key in ["enemy_5056_yrnorm", "enemy_5068_iznsbr"] {
        let clips = &data.fighter(key).animations;
        assert_eq!(clips.duration("Attack"), Some(1.), "{key}");
        assert_eq!(clips.attack("Attack"), Some(0.4), "{key}");
    }
    for (key, duration, event) in [
        ("enemy_1037_lunsbr", 0x3f800000, 0x3ecccccd),
        ("enemy_1043_zomsbr", 0x3f800000, 0x3ecccccd),
        ("enemy_1043_zomsbr_2", 0x3f800000, 0x3ecccccd),
        ("enemy_1044_zomstr", 0x3fc44444, 0x3f5dddde),
        ("enemy_1061_zomshd", 0x3f800000, 0x3eeeeeef),
    ] {
        let clips = &data.fighter(key).animations;
        assert_eq!(
            clips.duration("Attack").map(f32::to_bits),
            Some(duration),
            "{key}"
        );
        assert_eq!(
            clips.attack("Attack").map(f32::to_bits),
            Some(event),
            "{key}"
        );
    }
}

#[test]
fn real_enemy_prefabs_decode_initial_side_and_class() {
    let log = &Log::default();
    let dir = Path::new("data/prefabs");
    let file = dir.join("schema.json");
    let types = log.json(&file).unwrap();
    let schema = schema(log, &file, types).unwrap();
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
        let file = record_file(dir, "enemy", key);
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
