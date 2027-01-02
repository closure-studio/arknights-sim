//! What the tables say of one enemy: rows of the database and what a level writes over them.
use crate::engine::{Attribute, Blackboard, Panel};
use crate::entity::{IMMUNITIES, Masks};
use crate::read::Rule::{self, Data};
use crate::read::{Field, Log, Reported, Result, Unused, every};
use crate::stage::GameData;
use crate::stage::map::MotionMode;
use crate::stage::parameters::{
    Attributes, Board, EnemyLayer, LISTED, Source, SpData, attribute_fields, constructed, fp_value,
    immune, write,
};
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub struct EnemyParameters {
    /// The last defined `prefabKey`.
    pub prefab_key: String,
    /// Its layers are empty when no layer has entries.
    pub talent: Board,
    pub skills: Vec<EnemySkill>,
}

impl EnemyParameters {
    /// What its talents and its skills read.
    pub(in crate::stage) fn boards(&self) -> impl Iterator<Item = &Blackboard> {
        let skills = self.skills.iter().filter_map(|skill| skill.board.as_ref());
        std::iter::once(&self.talent)
            .chain(skills)
            .map(|board| &board.blackboard)
    }
}

/// EnemyData once every layer has written it.
#[derive(Clone)]
pub(crate) struct EnemyData {
    pub motion: MotionMode,
    pub life_reduction: i32,
    pub level_type: i32,
    /// What its level adds to its maximum of each element.
    pub extra_ep: i32,
    pub not_count_in_total: bool,
    pub attributes: Attributes,
    pub range_radius: f32,
    /// How far an ability that traces a target looks for one, if its board does not say it.
    pub view_radius: f32,
    pub block_volume: Option<i32>,
    pub immunities: Masks,
    /// SourceApplyWay by bits.
    pub way: u8,
    pub tags: Arc<[String]>,
    pub sp: Option<SpData>,
    pub parameters: EnemyParameters,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnemySkill {
    pub prefab_key: String,
    /// The last layer that lists the skill sets every field except the merged board.
    pub layer: EnemyLayer,
    pub priority: i32,
    pub cooldown: f32,
    pub init_cooldown: f32,
    pub sp_cost: i32,
    pub board: Option<Board>,
}

/// Those that every entry of the enemy database lists beside them.
const LISTED_OF_ENEMIES: [Attribute; 5] = [
    Attribute::EpDamageResistance,
    Attribute::EpResistance,
    Attribute::HitratePhysical,
    Attribute::HitrateMagical,
    Attribute::EpBreakRecoverSpeed,
];

type Merged = (Vec<EnemyLayer>, Blackboard);

fn overlay(board: &mut Merged, delta: &Field<'_>, layer: EnemyLayer) -> Result<()> {
    let (layers, blackboard) = board;
    blackboard.overlay(delta)?;
    layers.push(layer);
    Ok(())
}

pub(in crate::stage) fn is_empty(list: &Field<'_>) -> Result<bool> {
    Ok(list.value.is_null() || list.array()?.is_empty())
}

/// One database entry or `overwrittenData`. A member that is present but undefined is `None`.
pub(super) struct EnemyRow<'a> {
    data: Field<'a>,
    pub(super) layer: EnemyLayer,
    pub(super) prefab_key: Option<&'a str>,
    pub(super) motion: Option<i32>,
    /// Whether `applyWay` has RANGED.
    pub(super) way: Option<u8>,
    pub(super) tags: Option<Arc<[String]>>,
    pub(super) life_reduction: Option<i32>,
    pub(super) level_type: Option<i32>,
    pub(super) not_count_in_total: Option<bool>,
    pub(super) range_radius: Option<f32>,
    pub(super) view_radius: Option<f32>,
    pub(super) block_volume: Option<i32>,
    /// Whether it has each of [`IMMUNITIES`].
    pub(super) immunities: [Option<bool>; IMMUNITIES.len()],
    pub(super) attributes: [Option<f32>; Panel::LEN],
    // These have no `m_defined`: an empty one leaves the earlier layer as it is.
    pub(super) talent: Field<'a>,
    pub(super) skills: Field<'a>,
    pub(super) sp_data: Field<'a>,
}

impl<'a> EnemyRow<'a> {
    /// Every database entry lists every member. Some `overwrittenData` omit motion,
    /// notCountInTotal, blockVolume, tauntLevel and the members from epDamageResistance on;
    /// those stay undefined, as in a default Undefinable.
    ///
    /// The enemies that a level describes itself are `plain`: each member is the value itself. No shipped one has the
    /// members that came later, which stay undefined as well.
    pub(super) fn read(data: Field<'a>, layer: EnemyLayer, plain: bool) -> Result<Self> {
        let database = layer != EnemyLayer::Stage;
        let form = Form { plain };
        let mut o = data.clone().object()?;
        let listed = o
            .get("attributes")
            .and_then(Field::object)
            .and_then(|mut a| {
                let values = every(attribute_fields().map(|(slot, row)| {
                    let own = row.attribute;
                    let listed = LISTED.contains(&own) && own != Attribute::TauntLevel;
                    let listed = listed || database && LISTED.contains(&own);
                    let listed = listed || database && LISTED_OF_ENEMIES.contains(&own);
                    let value = form.read(a.member(row.field, listed)?, fp_value)?;
                    Ok((slot, value.map(|v| write(slot, v))))
                }));
                let block_volume = a.member("blockVolume", database);
                let block_volume = block_volume.and_then(|f| form.read(f, |f| f.int()));
                let immunities = every(IMMUNITIES.iter().enumerate().map(|(at, (name, _))| {
                    let own = a.member(name, *name == "stunImmune")?;
                    Ok((at, form.read(own, |f| f.bool())?))
                }));
                a.ignore(Unused::Native, &["spRecoveryPerSec"]);
                if plain {
                    a.ignore(Unused::Native, &["maxDeckStackCnt"]);
                }
                a.close_enemy();
                let mut attributes = [None; Panel::LEN];
                for (slot, value) in values? {
                    attributes[slot] = value;
                }
                let mut own = [None; IMMUNITIES.len()];
                for (at, value) in immunities? {
                    own[at] = value;
                }
                Ok((attributes, block_volume?, own))
            });
        let prefab_key = o
            .get(if plain { "key" } else { "prefabKey" })
            .and_then(|f| form.read(Some(f), |f| f.string()));
        let motion = o
            .member("motion", database)
            .and_then(|f| form.read(f, |f| f.int()));
        let way = o
            .member("applyWay", database)
            .and_then(|f| form.read(f, apply_way));
        let tags = o
            .member("enemyTags", database)
            .and_then(|f| form.read(f, tags));
        let life_reduction = o.get("lifePointReduce");
        let life_reduction = life_reduction.and_then(|f| form.read(Some(f), |f| f.int()));
        let level_type = o
            .member("levelType", database)
            .and_then(|f| form.read(f, |f| f.int()));
        let not_count = o.member("notCountInTotal", database);
        let not_count = not_count.and_then(|f| form.read(f, |f| f.bool()));
        let range_radius = o
            .get("rangeRadius")
            .and_then(|f| form.read(Some(f), fp_value));
        let view_radius = o
            .member("viewRadius", database)
            .and_then(|f| form.read(f, fp_value));
        let (talent, skills) = (o.get("talentBlackboard"), o.get("skills"));
        let sp_data = o.get("spData");
        o.ignore(Unused::Battle, &["name", "description", "numOfExtraDrops"]);
        if plain {
            o.leave(&["alias"]); // Of the reference that it makes.
            o.ignore(Unused::Native, &["m_runtimeData"]);
        }
        o.close_enemy();
        let (attributes, block_volume, immunities) = listed?;
        Ok(Self {
            data,
            layer,
            prefab_key: prefab_key?,
            motion: motion?,
            way: way?,
            tags: tags?,
            life_reduction: life_reduction?,
            level_type: level_type?,
            not_count_in_total: not_count?,
            range_radius: range_radius?,
            view_radius: view_radius?,
            block_volume,
            immunities,
            attributes,
            talent: talent?,
            skills: skills?,
            sp_data: sp_data?,
        })
    }

    pub(super) fn reject(&self, member: &str, rule: Rule) -> Reported {
        let path = format!("{}.{member}", self.data.path);
        self.data.log.refuse(self.data.file, path, rule)
    }
}

/// SourceApplyWay, by bits.
fn apply_way(way: &Field<'_>) -> Result<u8> {
    match way.int()? {
        known @ 0..=3 => Ok(known as u8),
        _ => Err(way.shape("NONE (0), MELEE (1), RANGED (2) or ALL (3)")),
    }
}

/// A defined null has no tag (2B7FA5C).
fn tags(list: &Field<'_>) -> Result<Arc<[String]>> {
    if list.value.is_null() {
        return Ok(Arc::default());
    }
    let tag = |tag: Field<'_>| Ok(tag.string()?.to_owned());
    Ok(every(list.indexed()?.map(tag))?.into())
}

/// Whether each member is the value itself, or an Undefinable of it.
#[derive(Clone, Copy)]
struct Form {
    plain: bool,
}

impl Form {
    fn read<'a, T>(
        self,
        f: Option<Field<'a>>,
        read: fn(&Field<'a>) -> Result<T>,
    ) -> Result<Option<T>> {
        let Some(f) = f else { return Ok(None) };
        if self.plain {
            return read(&f).map(Some);
        }
        let mut o = f.object()?;
        let value = match o.bool("m_defined") {
            Ok(true) => o.get("m_value").and_then(|f| read(&f)).map(Some),
            Ok(false) => {
                o.ignore(Unused::Native, &["m_value"]); // Serialized storage is inactive.
                Ok(None)
            }
            Err(reported) => {
                o.leave(&["m_value"]);
                Err(reported)
            }
        };
        o.close();
        value
    }
}

/// The layers that make one enemy, the later over the earlier: rows of the database up to a level (442F718), then
/// what a level writes over them (40739F4).
pub(super) struct EnemyLayers<'a>(pub(super) Vec<EnemyRow<'a>>);

impl<'a> EnemyLayers<'a> {
    /// An enemy that a level describes itself, or whose reference does not use the database.
    pub(super) fn own(row: EnemyRow<'a>) -> Self {
        Self(vec![row])
    }

    pub(super) fn overwrite(&mut self, data: Field<'a>) -> Result<()> {
        if !data.value.is_null() {
            self.0.push(EnemyRow::read(data, EnemyLayer::Stage, false)?);
        }
        Ok(())
    }

    /// EnemyDatabase.ApplyDefinedData (442FA2C): the last layer that defines a member sets it.
    fn last<T>(&self, read: impl Fn(&EnemyRow<'a>) -> Option<T>) -> Option<T> {
        self.0.iter().rev().find_map(read)
    }

    fn attributes(&self) -> Attributes {
        let mut a = constructed();
        for (slot, value) in a.iter_mut().enumerate() {
            *value = self.last(|row| row.attributes[slot]).unwrap_or(*value);
        }
        a
    }

    /// What it is immune to for good.
    fn immunities(&self) -> Masks {
        immune(|at| self.last(|row| row.immunities[at]) == Some(true))
    }

    /// What no layer defines is as EnemyData..ctor 442F958 leaves it.
    pub(super) fn merge(&self, id: &str) -> Result<EnemyData> {
        let reject = |member: &str, rule| {
            let row = self.0.last().expect("an enemy has a layer");
            row.reject(member, Data(rule))
        };
        let motion = self.last(|row| row.motion);
        let motion = match motion.unwrap_or(0) {
            0 => Ok(MotionMode::Walk),
            1 => Ok(MotionMode::Fly),
            _ => Err(reject("motion", "require WALK (0) or FLY (1)")),
        };
        let life_reduction = self.last(|row| row.life_reduction).unwrap_or(1);
        let life_reduction = if life_reduction >= 0 {
            Ok(life_reduction)
        } else {
            let rule = "require non-negative integer life reduction";
            Err(reject("lifePointReduce", rule))
        };
        let level = self.last(|row| row.level_type).unwrap_or(0);
        let extra_ep = extra_ep(level);
        let extra_ep = extra_ep.ok_or_else(|| reject("levelType", "require NORMAL, ELITE or BOSS"));
        // Its own key gives it none (442F7D4, 4073B74).
        let prefab_key = self.last(|row| row.prefab_key);
        let prefab_key = prefab_key.ok_or_else(|| reject("prefabKey", "require one"));
        let mut talent = Merged::default();
        let mut skills = Vec::new();
        for row in &self.0 {
            if !is_empty(&row.talent)? {
                overlay(&mut talent, &row.talent, row.layer)?;
            }
            if !row.skills.value.is_null() {
                for skill in row.skills.indexed()? {
                    apply_skill(&mut skills, skill, row.layer)?;
                }
            }
        }
        // 443152C: only one that is there replaces the whole.
        let sp = self.0.iter().rev().find(|row| !row.sp_data.value.is_null());
        let sp = sp
            .map(|row| SpData::of_enemy(row.sp_data.clone()))
            .transpose();
        let (layers, blackboard) = talent;
        let source = |skill: &str, layers| Source::EnemySkill {
            enemy: id.into(),
            skill: skill.into(),
            layers,
        };
        let skills = skills.into_iter().map(|(skill, board)| EnemySkill {
            board: board.map(|(layers, blackboard)| Board {
                source: source(&skill.prefab_key, layers),
                blackboard,
            }),
            ..skill
        });
        Ok(EnemyData {
            motion: motion?,
            life_reduction: life_reduction?,
            level_type: level,
            extra_ep: extra_ep?,
            not_count_in_total: self.last(|row| row.not_count_in_total).unwrap_or(false),
            attributes: self.attributes(),
            range_radius: self.last(|row| row.range_radius).unwrap_or(-1.),
            view_radius: self.last(|row| row.view_radius).unwrap_or(-1.),
            block_volume: self.last(|row| row.block_volume),
            immunities: self.immunities(),
            way: self.last(|row| row.way).unwrap_or(1),
            tags: self.last(|row| row.tags.clone()).unwrap_or_default(),
            sp: sp?,
            parameters: EnemyParameters {
                prefab_key: prefab_key?.into(),
                talent: Board {
                    source: Source::EnemyTalent {
                        enemy: id.into(),
                        layers,
                    },
                    blackboard,
                },
                skills: skills.collect(),
            },
        })
    }
}

/// Consts.ENEMY_EXTRA_EP (26860A8), by EnemyLevelType.
pub(crate) fn extra_ep(level: i32) -> Option<i32> {
    [0, 0, 1000].get(usize::try_from(level).ok()?).copied()
}

// _ApplySkillData (4430BD8): a listed skill replaces the one with its exact key and moves to
// the end; two nonempty boards merge. A key repeated inside one list follows the same rule.
fn apply_skill(
    skills: &mut Vec<(EnemySkill, Option<Merged>)>,
    row: Field<'_>,
    layer: EnemyLayer,
) -> Result<()> {
    let mut row = row.object()?;
    let key = row.string("prefabKey");
    let (priority, sp_cost) = (row.int("priority"), row.int("spCost"));
    let (cooldown, init_cooldown) = (row.float("cooldown"), row.float("initCooldown"));
    let delta = row.get("blackboard");
    row.close();
    let (key, delta) = (key?, delta?);
    let skill = EnemySkill {
        prefab_key: key.into(),
        layer,
        priority: priority?,
        cooldown: cooldown?,
        init_cooldown: init_cooldown?,
        sp_cost: sp_cost?,
        board: None,
    };
    let earlier = skills.iter().position(|(s, _)| s.prefab_key == key);
    let earlier = earlier.map(|i| skills.remove(i).1);
    let board = match earlier {
        Some(board) if !is_empty(&delta)? => {
            let mut board = board
                .filter(|(_, b)| !b.entries().is_empty())
                .unwrap_or_default();
            overlay(&mut board, &delta, layer)?;
            Some(board)
        }
        _ if delta.value.is_null() => None,
        _ => Some((vec![layer], Blackboard::read(&delta)?)),
    };
    skills.push((skill, board));
    Ok(())
}

impl GameData {
    /// EnemyDatabase._TryGetEnemyData (442F718, 442F898): the rows of `id` from its first one to `level`, which
    /// must be there. A negative level takes the first row alone.
    pub(super) fn enemy_layers<'a>(
        &'a self,
        log: &'a Log,
        id: &str,
        level: i32,
    ) -> Result<EnemyLayers<'a>> {
        let missing = || {
            let rule = "require an enemy database id with an entry at the requested level";
            log.refuse(&self.enemy_file, id, Data(rule))
        };
        let value = self.enemies.get(id).ok_or_else(missing)?;
        let rows = Field {
            path: format!("{id}.value"),
            ..Field::root(log, &self.enemy_file, value)
        };
        let mut layers = EnemyLayers(Vec::new());
        // Any row can be the one of the level (442F898), but those from the first higher one on give nothing
        // (442F814).
        let (mut found, mut before) = (false, true);
        for (i, row) in rows.indexed()?.enumerate() {
            let mut row = row.object()?;
            let own = row.int("level")?;
            let data = row.get("enemyData");
            row.close();
            found |= level < 0 || own == level;
            before &= if level < 0 { i == 0 } else { own <= level };
            if before {
                let layer = EnemyLayer::Database(own);
                layers.0.push(EnemyRow::read(data?, layer, false)?);
            }
        }
        if found { Ok(layers) } else { Err(missing()) }
    }
}

/// Every immunity that an enemy has by its data counts for the flag or the combination that its field names,
/// and the last layer that defines it decides. All but `stunImmune` were read and dropped.
#[test]
fn each_immunity_of_an_enemy_is_that_of_the_last_layer() {
    let data = GameData::open(std::path::Path::new("data/gamedata")).unwrap();
    let log = Log::default();
    let file = std::path::Path::new("enemies");
    let plain = &data.enemies.get("enemy_1007_slime").unwrap()[0]["enemyData"];
    let with = |name: &str, value: bool| {
        let mut row = plain.clone();
        row["attributes"][name] = serde_json::json!({ "m_defined": true, "m_value": value });
        row
    };
    for (name, masks) in IMMUNITIES {
        let [off, on] = [with(name, false), with(name, true)];
        for (rows, expected) in [([&off, &on], masks), ([&on, &off], Masks::default())] {
            let read = |row| EnemyRow::read(Field::root(&log, file, row), EnemyLayer::Stage, false);
            let layers = EnemyLayers(rows.map(|row| read(row).unwrap()).into());
            assert_eq!(layers.immunities(), expected, "{name}");
        }
    }
}
