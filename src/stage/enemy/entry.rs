//! The enemies of a level by the keys that its actions use.
use super::EnemyData;
use super::data::{EnemyLayers, EnemyRow};
use crate::read::Rule::{Data, Levels, Waves};
use crate::read::{Field, LoadError, Log, Result, every};
use crate::stage::level::SCRIPTS;
use crate::stage::parameters::EnemyLayer;
use crate::stage::prefab::EnemyPrefab;
use crate::stage::squad::fighters;
use crate::stage::{GameData, PrefabData};
use std::sync::Arc;

/// One enemy as a level has it. Its three names are not derived from each other: a level can have the prefab of
/// one enemy under several keys, and the data of another.
#[derive(Clone)]
pub(crate) struct EnemyEntry {
    /// EnemyData.keyInLevel 443BF50: the ID of the reference. Actions, branches and scripts have this.
    pub level_key: Arc<str>,
    pub prefab_key: Arc<str>,
    pub data: Arc<EnemyData>,
    pub prefab: Arc<EnemyPrefab>,
}

/// In the order of LevelData.enemyDbRefs, then of its own enemies (2A2D4BC).
#[derive(Clone, Default)]
pub(crate) struct EnemyEntries(pub Vec<EnemyEntry>);

impl EnemyEntries {
    /// The place of the enemy that an action names.
    pub fn position(&self, level_key: &str) -> Option<usize> {
        self.0.iter().position(|own| &*own.level_key == level_key)
    }
}

impl GameData {
    /// LevelData.EnemyDbReference.GetEnemyData 40739F4.
    fn resolve<'a>(&'a self, reference: Field<'a>) -> Result<(&'a str, EnemyLayers<'a>)> {
        let log = reference.log;
        let mut reference = reference.object()?;
        let (id, uses) = (reference.string("id"), reference.bool("useDb"));
        let (level, own) = (reference.int("level"), reference.get("overwrittenData"));
        reference.close();
        let (id, level, own) = (id?, level?, own?);
        let layers = if uses? {
            let mut layers = self.enemy_layers(log, id, level)?;
            layers.overwrite(own)?;
            layers
        } else {
            let rule = "require overwrittenData when useDb is false";
            own.require(!own.value.is_null(), Data(rule))?;
            EnemyLayers::own(EnemyRow::read(own, EnemyLayer::Stage, false)?)
        };
        Ok((id, layers))
    }

    fn entry(
        &self,
        log: &Log,
        prefabs: &PrefabData,
        id: &str,
        layers: &EnemyLayers<'_>,
    ) -> Result<EnemyEntry> {
        let data = layers.merge(id)?;
        let prefab_key: Arc<str> = data.parameters.prefab_key.as_str().into();
        if [id, &*prefab_key]
            .iter()
            .any(|key| self.enemy_scripts.contains(*key))
        {
            let rule = Levels("require enemy id and prefab key without scripts");
            log.refuse(&self.root.join(SCRIPTS), "levelScriptDataEnemyDict", rule);
        }
        if data.not_count_in_total {
            let rule = Waves("require false or undefined");
            log.refuse(&self.enemy_file, format!("{id}.notCountInTotal"), rule);
        }
        let prefab = prefabs.enemy(log, &prefab_key)?;
        if prefab.delay != 0. {
            // The clock of the wave has it appear so much earlier (2A2DF5C).
            let rule = Waves("require an enemy that appears without a delay");
            prefabs.reject(log, &prefab_key, "_delayToBorn", rule);
        }
        Ok(EnemyEntry {
            level_key: id.into(),
            prefab: Arc::new(prefab.clone()),
            prefab_key,
            data: Arc::new(data),
        })
    }

    /// The enemy as the database has it.
    pub(in crate::stage) fn database_enemy(
        &self,
        log: &Log,
        prefabs: &PrefabData,
        id: &str,
        level: i32,
    ) -> Result<EnemyEntry> {
        let layers = self.enemy_layers(log, id, level)?;
        self.entry(log, prefabs, id, &layers)
    }

    /// Whether the enemy of the database can fight in a level that has it as it is.
    pub fn load_enemy(
        &self,
        prefabs: &PrefabData,
        id: &str,
        level: i32,
    ) -> std::result::Result<(), LoadError> {
        Log::load(|log| {
            let entry = self.database_enemy(log, prefabs, id, level)?;
            let fighters = fighters(
                log,
                self,
                prefabs,
                Default::default(),
                &mut vec![entry],
                &self.enemy_file,
            )?;
            // With what it puts on tiles itself.
            let tokens = fighters.squad.into_iter().map(|own| own.map(|_| ()));
            let enemies = fighters.enemies.into_iter().map(|own| own.map(|_| ()));
            tokens.chain(enemies).collect()
        })
    }

    /// The enemies of the database.
    pub fn enemy_ids(&self) -> impl Iterator<Item = &str> {
        self.enemies.keys().map(|id| &**id)
    }

    /// Scheduler._LoadEnemies 2A2D4BC: the references, then the enemies that the level describes itself, of which
    /// one is left out whose key is taken.
    fn enemy_rows<'a>(
        &'a self,
        refs: &Field<'a>,
        own: Option<Field<'a>>,
    ) -> Result<Vec<(String, EnemyLayers<'a>)>> {
        let mut keys = Vec::<&str>::new();
        let rows = every(refs.indexed()?.map(|at| {
            let (id, layers) = self.resolve(at.clone())?;
            // Dictionary.Add throws.
            at.require(!keys.contains(&id), Data("require distinct enemy ids"))?;
            keys.push(id);
            Ok((id.to_owned(), layers))
        }));
        let mut rows = rows?;
        if let Some(own) = own.filter(|own| !own.value.is_null()) {
            for at in own.indexed()? {
                let name = |name: &str| at.value[name].as_str().filter(|own| !own.is_empty());
                let key = name("alias").or_else(|| name("key"));
                let key = key.ok_or_else(|| at.reject(Data("require a key")))?;
                if !rows.iter().any(|(id, _)| id == key) {
                    let row = EnemyRow::read(at.clone(), EnemyLayer::Stage, true)?;
                    rows.push((key.to_owned(), EnemyLayers::own(row)));
                }
            }
        }
        Ok(rows)
    }

    /// The enemies of a level. One that `used` does not name is only resolved.
    pub(in crate::stage) fn enemy_entries(
        &self,
        prefabs: &PrefabData,
        refs: &Field<'_>,
        own: Option<Field<'_>>,
        used: impl Fn(&str) -> bool,
    ) -> Result<EnemyEntries> {
        let rows = self.enemy_rows(refs, own)?;
        let entries = every(rows.iter().filter_map(|(id, layers)| {
            let entry = || self.entry(refs.log, prefabs, id, layers);
            // Nothing asks an enemy that no action names for what a run would lack.
            used(id).then(entry)
        }))?;
        Ok(EnemyEntries(entries))
    }

    /// The parameters of an enemy database entry.
    pub(in crate::stage) fn enemy_parameters(
        &self,
        log: &Log,
        id: &str,
        level: i32,
    ) -> Result<EnemyData> {
        self.enemy_layers(log, id, level)?.merge(id)
    }

    /// The parameters of the enemy that the level `stage_id` has under the key `id` (keyInLevel).
    pub(in crate::stage) fn stage_enemy_parameters(
        &self,
        log: &Log,
        stage_id: &str,
        id: &str,
    ) -> Result<EnemyData> {
        let (file, value, _) = self.read_level(log, stage_id)?;
        let list = |name: &str| Field {
            path: name.into(),
            ..Field::root(log, &file, &value[name])
        };
        let refs = list("enemyDbRefs");
        let rows = self.enemy_rows(&refs, Some(list("enemies")))?;
        let own = rows.iter().find(|(key, _)| key == id);
        let missing = || refs.reject(Data("require an enemy of the level with this key"));
        own.ok_or_else(missing)?.1.merge(id)
    }
}
