use crate::engine::{BattleController as B, InstanceId as Id};
use crate::read::{Field, Fields, Log, Result, Rule::Data};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    sync::Arc,
};

pub(crate) const FILE: &str = "effect_index.json";
pub(crate) type Effect = Arc<str>;
#[derive(Debug)]
enum Play {
    Rotate {
        axes: Vec<(f32, f32)>,
        owner: bool,
    },
    Group {
        keys: Vec<String>,
        include_self: bool,
        owner: bool,
    },
}
#[derive(Debug, Default)]
pub(crate) struct Index {
    effects: BTreeMap<String, Option<Vec<Play>>>,
    pub(crate) line_emitters: Option<BTreeSet<String>>,
    replace: BTreeMap<String, BTreeMap<String, String>>,
    whitelist: BTreeMap<String, Vec<String>>,
}
impl Index {
    pub fn open(log: &Log, dir: &Path) -> Result<Option<Arc<Self>>> {
        let file = dir.join(FILE);
        if matches!(file.try_exists(), Ok(false)) {
            return Ok(None);
        }
        let value = log.json(&file)?;
        let mut index = Self::read(Field::root(log, &file, &value))?;
        // Unlike the draw list, the export's component inventory distinguishes lines from particles.
        let file = dir.join("sources.json");
        if !matches!(file.try_exists(), Ok(false)) {
            let value = log.json(&file)?;
            let mut rows = Field::root(log, &file, &value)
                .object()?
                .get("effects")?
                .object()?;
            let mut lines = BTreeSet::new();
            for (key, steps) in &index.effects {
                if steps.is_none() {
                    continue;
                }
                let mut row = rows.get(key)?.object()?;
                if row
                    .words("scripts")?
                    .iter()
                    .any(|name| name == "LineEffectEmitterDynamic")
                {
                    lines.insert(key.clone());
                }
            }
            index.line_emitters = Some(lines);
        }
        Ok(Some(Arc::new(index)))
    }
    pub(crate) fn read(f: Field<'_>) -> Result<Self> {
        let mut root = f.clone().object()?;
        let mut index = Self::default();
        if let Some(pairs) = root.optional("replace") {
            for (unit, fields) in pairs.members()? {
                let mut map = BTreeMap::new();
                for (key, value) in fields.members()? {
                    map.insert(key.to_owned(), value.string()?.into());
                }
                index.replace.insert(unit.to_owned(), map);
            }
        }
        if let Some(lists) = root.optional("whitelist") {
            for (unit, list) in lists.members()? {
                index.whitelist.insert(
                    unit.to_owned(),
                    list.items()?
                        .map(|k| k.string().map(str::to_owned))
                        .collect::<Result<_>>()?,
                );
            }
        }
        for (key, entry) in root.get("effects")?.members()? {
            if entry.value.is_null() {
                index.effects.insert(key.into(), None);
                continue;
            }
            let mut steps = vec![];
            for step in entry.items()? {
                let mut o = step.object()?;
                steps.push(match o.string("$type")? {
                    "EffectRandomRotate" => {
                        let mut axes = vec![];
                        for axis in ['X', 'Y', 'Z'] {
                            let range = format!("_rotateAlong{axis}Axis");
                            if o.bool(&range)? {
                                axes.push((
                                    o.float(&format!("_minRotateAngleAlong{axis}Axis"))?,
                                    o.float(&format!("_maxRotateAngleAlong{axis}Axis"))?,
                                ));
                            } else {
                                o.leave(&[
                                    &format!("_minRotateAngleAlong{axis}Axis"),
                                    &format!("_maxRotateAngleAlong{axis}Axis"),
                                ]);
                            }
                        }
                        o.leave(&["_rotateYFlipLOrR"]);
                        Play::Rotate {
                            axes,
                            owner: !o.bool("_ignoreOwnerValid")?,
                        }
                    }
                    "EmitterRandomGroup" => {
                        let world = o.bool("_dontCheckOwner")?;
                        let parent = o.bool("_useMainEffectPos")?;
                        o.leave(&["_finishEffectWhenSelfFinish"]);
                        Play::Group {
                            keys: o.words("_effectPickFrom")?,
                            include_self: !o.bool("_selfExcluded")?,
                            owner: !world && !parent,
                        }
                    }
                    _ => return Err(o.reject("$type", Data("require an indexed effect component"))),
                });
                o.close();
            }
            index.effects.insert(key.into(), Some(steps));
        }
        root.close();
        f.require(
            index.whitelist.is_empty() || index.effects.contains_key("common_empty"),
            Data("require indexed common_empty"),
        )?;
        let mut done = BTreeSet::new();
        let mut redirected: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (from, to) in index.replace.values().flatten() {
            if !to.is_empty() && from != to {
                redirected.entry(from).or_default().push(to);
            }
        }
        for key in index.effects.keys() {
            index
                .check(key, &redirected, &mut vec![], &mut done)
                .map_err(|key| {
                    f.reject(Data(if key.is_empty() {
                        "require acyclic effect groups"
                    } else {
                        "require indexed emitter children"
                    }))
                })?;
        }
        for key in index.replace.values().flat_map(|m| m.values()) {
            f.require(
                key.is_empty() || index.effects.contains_key(key),
                Data("require indexed replacement effect"),
            )?;
        }
        Ok(index)
    }
    fn check<'a>(
        &'a self,
        key: &'a str,
        redirected: &BTreeMap<&str, Vec<&'a str>>,
        path: &mut Vec<&'a str>,
        done: &mut BTreeSet<&'a str>,
    ) -> std::result::Result<(), &'a str> {
        if key.is_empty() || done.contains(key) {
            return Ok(());
        }
        if path.contains(&key) {
            return Err("");
        }
        path.push(key);
        if let Some(steps) = self.effects.get(key).ok_or(key)? {
            for step in steps {
                if let Play::Group { keys, .. } = step {
                    for k in keys {
                        self.check(k, redirected, path, done)?;
                        for replacement in redirected.get(k.as_str()).into_iter().flatten() {
                            self.check(replacement, redirected, path, done)?;
                        }
                        if !self.whitelist.is_empty() {
                            self.check("common_empty", redirected, path, done)?;
                        }
                    }
                }
            }
        }
        path.pop();
        done.insert(key);
        Ok(())
    }
    pub fn knows(&self, key: &str) -> bool {
        self.effects.contains_key(key)
    }
    pub(crate) fn visual_only(&self, key: &str) -> bool {
        self.effects
            .get(key)
            .is_some_and(|steps| steps.as_ref().is_none_or(Vec::is_empty))
    }
    pub(crate) fn visual_on_any_unit(&self, key: &str) -> bool {
        self.visual_only(key)
            && (self.whitelist.is_empty() || self.visual_only("common_empty"))
            && self
                .replace
                .values()
                .filter_map(|m| m.get(key))
                .all(|k| k.is_empty() || self.visual_only(k))
    }
    pub fn replaced<'a>(&'a self, b: &B, key: &'a str, source: Option<Id>) -> &'a str {
        source
            .filter(|&id| b.is_character(id))
            .and_then(|id| self.replace.get(b.unit_key(id)))
            .and_then(|m| m.get(key))
            .map_or(key, String::as_str)
    }
    /// BattleUtil.TryHookEffect 2BF9C94 with the pairs of a skin (2B68528). None for a skin outside the
    /// built-in ones, whose prefab and pairs no loader reads.
    pub fn hooked<'a>(&'a self, skin: &str, key: &'a str) -> Option<&'a str> {
        if skin.contains('@') {
            return None;
        }
        let unit = skin.split('#').next().unwrap_or_default();
        let to = self.replace.get(unit).and_then(|pairs| pairs.get(key));
        Some(to.map_or(key, String::as_str))
    }
    pub fn create(
        &self,
        b: &mut B,
        key: &str,
        source: Option<Id>,
        target: Option<Id>,
        hold: bool,
    ) -> Option<Effect> {
        let mut key = self.replaced(b, key, source);
        // 26E0DC0 uses the locatable overload; only 26E24E8 asks the target to ignore.
        if !hold
            && target
                .filter(|&id| b.is_character(id) || b.is_enemy(id))
                .and_then(|id| self.whitelist.get(b.unit_key(id)))
                .is_some_and(|keys| !keys.iter().any(|k| k == key))
        {
            key = "common_empty";
        }
        if key.is_empty() {
            return None;
        }
        let steps = self
            .effects
            .get(key)
            .unwrap_or_else(|| panic!("{FILE}: unindexed effect {key}"))
            .as_ref()?;
        let owner = if hold { source } else { target };
        for step in steps {
            match step {
                Play::Rotate {
                    axes,
                    owner: required,
                } if !required || owner.is_some() => {
                    for &(min, max) in axes {
                        b.random_trivial().range_float(min, max);
                    }
                }
                Play::Group {
                    keys,
                    include_self,
                    owner: required,
                } if !required || owner.is_some() => {
                    if keys.is_empty()
                        || *include_self
                            && b.random_trivial().dice(1. / (keys.len() + 1) as f32).hit
                    {
                        continue;
                    }
                    if let Some(child) = b.random_trivial().uniform(keys).filter(|k| !k.is_empty())
                    {
                        self.create(b, child, owner, owner, false);
                    }
                }
                _ => {}
            }
        }
        Some(key.into())
    }
}
