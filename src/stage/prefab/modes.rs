use super::*;
use std::sync::Arc;

/// One ability component. Slots that name the same path ID share one definition.
#[derive(Debug, PartialEq, Eq)]
pub struct Ability {
    pub path_id: i64,
    pub class: String,
    pub blackboard_prefix: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Selector {
    pub path_id: i64,
    pub class: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Trigger {
    pub path_id: i64,
    pub class: String,
    /// The native `selector` property; most trigger classes have none.
    pub selector: Option<Selector>,
}

/// One entry of the root unit's `_modes`. `None` is a slot serialized as null.
#[derive(Debug, PartialEq, Eq)]
pub struct UnitMode {
    pub path_id: i64,
    pub combat: Option<Arc<Ability>>,
    pub attack: Option<Arc<Ability>>,
    pub trigger: Option<Trigger>,
    /// `_generalAbilities`, which receive the mode's board too; native skips null (2BCAA20).
    pub general: Vec<Arc<Ability>>,
}

/// An ability the root unit refers to outside its modes, such as `_commonAbilities[0]`.
#[derive(Debug, PartialEq, Eq)]
pub struct UnitAbility {
    pub field: String,
    pub ability: Arc<Ability>,
}

/// Every ability field of a root unit in schema.json besides `_modes`.
const UNIT_ABILITIES: [&str; 6] = [
    "_closeToBallAbility",
    "_commonAbilities",
    "_searchBallAbility",
    "_searchTargetAbility",
    "_searchTeammateAbility",
    "_traitAbility",
];

/// One BasicTalent component below the root unit.
#[derive(Debug, PartialEq, Eq)]
pub struct Talent {
    pub path_id: i64,
    pub class: String,
    /// `_overwriteTalentKey`, else the name of its object (2A777EC). Tables address it by this key.
    pub key: String,
    /// The index of the mode it lies below; `None` for a root talent.
    pub mode: Option<usize>,
    /// The ability on its own object, which receives the talent board (2A78E54, 2A77B60) reduced
    /// by its own prefix.
    pub ability: Option<Arc<Ability>>,
    /// The indices of the modes whose slots receive its attack entries, in order: a root talent or
    /// one of that mode (2A78964), subject to `_attackBlackboardModeIndex` (2A87044).
    pub attack_modes: Vec<usize>,
    /// `_defaultModeIndex` of a root talent, if the unit has such a mode (2B6C990). It counts as soon
    /// as the key is unlocked, whatever `skills` says (2B5FCFC, then 2B5FD8C).
    pub(in crate::stage) default_mode: Option<usize>,
    /// The skill indices it is limited to; empty for no limit (2A78734).
    pub(in crate::stage) skills: Vec<i32>,
    /// `_applyTalentScale`: the `talent_scale` of the selected skill multiplies its numbers.
    pub(in crate::stage) scaled: bool,
    pub(in crate::stage) scale_keys: Option<Vec<String>>,
    pub(in crate::stage) scale_modes: Vec<i32>,
    pub(in crate::stage) numbers: bool,
    pub(in crate::stage) strings: bool,
    pub(in crate::stage) influence: bool,
    pub(in crate::stage) raw: bool,
    pub(in crate::stage) borrow_range: bool,
    pub(in crate::stage) write_range: bool,
    pub(in crate::stage) override_parent: bool,
    pub(in crate::stage) override_default: bool,
    pub(in crate::stage) cross_mode: bool,
    pub(in crate::stage) explicit_key: bool,
    pub(in crate::stage) object: String,
    pub(in crate::stage) parent: Vec<usize>,
    pub(in crate::stage) order: Vec<usize>,
    pub(in crate::stage) attack_index: Option<ModeIndices>,
}

/// One EnemySkill below the root of an enemy. Its data name it by the name of its object.
pub(in crate::stage) struct EnemySkillPart {
    pub path_id: i64,
    pub key: String,
    /// The mode that it lies below (Enemy.OnAwake 2B8C694).
    pub mode: Option<usize>,
    pub ability: Arc<Ability>,
}

/// What a unit prefab configures by reference.
pub(in crate::stage) struct Graph {
    pub modes: Vec<UnitMode>,
    pub abilities: Vec<UnitAbility>,
    /// In hierarchy order, which is the order of assignment.
    pub talents: Vec<Talent>,
    /// In hierarchy order too, with those whose object is off.
    pub enemy_skills: Vec<EnemySkillPart>,
    pub direction: Vec<usize>,
    pub bodies: Vec<Vec<usize>>,
    pub flow: Vec<super::flow::Formula>,
}

enum SelectorSource {
    None,
    /// SelectorTrigger.Awake (2B49758) takes the selector on its own GameObject.
    Owner,
    /// GroupTrigger.get_selector (2B45BA8).
    Override,
}

/// The 18 TargetTrigger subclasses in schema.json; `None` for any other class.
fn selector_source(class: &str) -> Option<SelectorSource> {
    Some(match class.strip_prefix("Torappu.Battle.")? {
        "SelectorTrigger"
        | "EntityOnRouteTrigger"
        | "RangedSelectorTrigger"
        | "SelectorOrAlwaysTrigger"
        | "SelectorTriggerWithCertainCondition" => SelectorSource::Owner,
        "GroupTrigger" => SelectorSource::Override,
        "AlwaysTrigger"
        | "BuffTrigger"
        | "CardWithProperCountTrigger"
        | "DeckCardAddBuffTrigger"
        | "GainCardTrigger"
        | "HpRatioTrigger"
        | "LegionDangerLevelUpgradeTrigger"
        | "LegionFindLibraryCardTrigger"
        | "LevelBranchTrigger"
        | "NeverTrigger"
        | "TileTrigger"
        | "TileTriggerWithCertainCondition" => SelectorSource::None,
        _ => return None,
    })
}

/// Matches exactly the 52 TargetSelector subclasses in schema.json.
pub(super) fn is_selector(class: &str) -> bool {
    class
        .strip_prefix("Torappu.Battle.")
        .is_some_and(|n| n.contains("Selector") && !n.starts_with("Abilities."))
        && selector_source(class).is_none()
}

/// Range references belong to the battle namespace, not to the behaviours and validators using them.
pub(super) fn is_range(class: &str) -> bool {
    class.strip_prefix("Torappu.Battle.").is_some_and(|name| {
        !name.contains('.')
            && !name.contains("Selector")
            && (name.ends_with("Range") || name == "CrossTileRangeWithDist")
    })
}

impl<'a> Slot<'a, '_> {
    pub(super) fn declares(&self, name: &str) -> bool {
        self.node[3]
            .as_array()
            .is_some_and(|fields| fields.iter().any(|f| f[1] == name))
    }

    /// The component this PPtr names, or `None` for null.
    pub(super) fn component<'h>(
        &self,
        h: &'h Hierarchy<'a>,
        expected: &'static str,
        accepts: impl Fn(&Component<'a>) -> bool,
    ) -> Result<Option<&'h Component<'a>>> {
        let Some(index) = self.target(&h.ids)? else {
            return Ok(None);
        };
        match h.components.get(&index) {
            Some(c) if accepts(c) => Ok(Some(c)),
            // Every local object outside `components` is a GameObject.
            other => {
                let actual = other.map_or("GameObject", |c| c.name).into();
                Err(self.broken(ReferenceProblem::Class { expected, actual }))
            }
        }
    }

    /// The TargetTrigger this PPtr names, or `None` for null.
    pub(super) fn trigger(&self, h: &Hierarchy<'a>) -> Result<Option<Trigger>> {
        let trigger = self.component(h, "TargetTrigger", |c| selector_source(c.name).is_some())?;
        let read = |t: &Component<'a>| {
            let selector = t.data.selector(h, t)?.map(|s| Selector {
                path_id: s.id,
                class: s.name.into(),
            });
            Ok(Trigger {
                path_id: t.id,
                class: t.name.into(),
                selector,
            })
        };
        trigger.map(read).transpose()
    }

    fn selector<'h>(
        &self,
        h: &'h Hierarchy<'a>,
        trigger: &Component<'a>,
    ) -> Result<Option<&'h Component<'a>>> {
        match selector_source(trigger.name) {
            Some(SelectorSource::Owner) => Ok(h
                .components
                .values()
                .find(|c| c.owner == trigger.owner && is_selector(c.name))),
            Some(SelectorSource::Override) if self.flag("_isOverrideSelector")? != 0 => self
                .get("_overrideSelector")?
                .component(h, "TargetSelector", |c| is_selector(c.name)),
            _ => Ok(None),
        }
    }
}

/// The modes that an index and its extra ones name.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::stage) struct ModeIndices {
    pub(in crate::stage) index: i32,
    pub(in crate::stage) extra: Vec<i32>,
}

impl ModeIndices {
    pub(super) fn read(d: &Slot<'_, '_>, index: &'static str, extra: &'static str) -> Result<Self> {
        Ok(Self {
            index: d.get(index)?.typed("int")?.int()?,
            extra: integers(&d.get(extra)?)?,
        })
    }

    pub(super) fn attack(d: &Slot<'_, '_>) -> Result<Self> {
        let extra = "_extraAttackBlackboardModeIndices";
        Self::read(d, "_attackBlackboardModeIndex", extra)
    }

    pub fn lists(&self, mode: usize) -> bool {
        let mut listed = std::iter::once(&self.index).chain(&self.extra);
        listed.any(|&n| n as usize == mode)
    }

    /// GetAttackBlackboard of a talent (2A87044) and a skill (2A57DEC): a negative index names all.
    pub fn feeds(&self, mode: usize) -> bool {
        self.index < 0 || self.lists(mode)
    }
}

pub(super) fn integers(slot: &Slot<'_, '_>) -> Result<Vec<i32>> {
    slot.elements()?.map(|n| n.typed("int")?.int()).collect()
}

impl Ability {
    fn read(c: &Component<'_>) -> Result<Self> {
        let metadata = c.data.get("_metadata")?;
        let prefix = metadata.get("blackboardPrefix")?;
        Ok(Self {
            path_id: c.id,
            class: c.name.into(),
            blackboard_prefix: prefix.typed("string")?.string()?.into(),
        })
    }
}

/// Exactly the 89 Ability subclasses in schema.json serialize `_metadata`.
pub(super) fn is_ability(c: &Component<'_>) -> bool {
    c.data.declares("_metadata")
}

/// The talent of a prefab without modes, if it has one, and its `_defaultModeIndex`.
pub(super) fn lone_talent(h: &Hierarchy<'_>) -> Result<Option<Talent>> {
    let mut components = h.components.values();
    let found = components.find(|c| c.data.declares("_overwriteTalentKey"));
    let read = |c: &Component<'_>| {
        let mut own = h.components.values().filter(|a| a.owner == c.owner);
        let ability = own.find(|a| is_ability(a)).map(Ability::read).transpose()?;
        // Only Talent subclasses declare a default mode. talent() reads it for those.
        talent(h, c, &[], ability.map(Arc::new))
    };
    found.map(read).transpose()
}

pub(super) fn sub_talents(h: &Hierarchy<'_>) -> Result<Vec<Talent>> {
    h.components
        .values()
        .filter(|c| c.name.ends_with(".ConstrainedTalent"))
        .map(|c| {
            let ability = h
                .components
                .values()
                .find(|a| a.owner == c.owner && is_ability(a))
                .map(Ability::read)
                .transpose()?;
            talent(h, c, &[], ability.map(Arc::new))
        })
        .collect()
}

pub(super) fn talent(
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    owners: &[usize],
    ability: Option<Arc<Ability>>,
) -> Result<Talent> {
    let d = &c.data;
    let name = d.get("_overwriteTalentKey")?.typed("string")?.string()?;
    // UnitMode._InitTalents (2BD5C44) claims every talent below the mode's object.
    let mode = h
        .chain(c.owner)
        .find_map(|node| owners.iter().position(|&owner| owner == node));
    let mut attack_modes = Vec::new();
    let mut default_mode = None;
    let mut scaled = false;
    let mut attack_index = None;
    let mut scale_keys = None;
    let mut scale_modes = Vec::new();
    let flag = |name| -> Result<bool> { Ok(d.declares(name) && d.flag(name)? != 0) };
    // Exactly the Talent subclasses override GenerateAttackBlackboard; the base returns null.
    if d.declares("_attackBlackboardModeIndex") {
        let attack = ModeIndices::attack(d)?;
        attack_modes = (0..owners.len())
            .filter(|&i| mode.is_none_or(|m| m == i) && attack.feeds(i))
            .collect();
        attack_index = Some(attack);
        let index = d.get("_defaultModeIndex")?.typed("int")?.int()?;
        let index = usize::try_from(index).ok().filter(|_| mode.is_none());
        default_mode = index.filter(|&index| owners.is_empty() || index < owners.len());
        // BasicTalent._CreateBlackboard (2A77F20) reads the skill's board.
        scaled = d.flag("_applyTalentScale")? != 0;
        if flag("_scaleCertainKeyFlag")? {
            scale_keys = Some(
                d.get("_scaleCertainKeyList")?
                    .elements()?
                    .map(|s| s.field.string().map(str::to_owned))
                    .collect::<Result<_>>()?,
            );
        }
        if flag("_scaleCertainMode")? {
            scale_modes = integers(&d.get("_scaleModeIndices")?)?;
        }
    }
    Ok(Talent {
        path_id: c.id,
        class: c.name.into(),
        key: if name.is_empty() {
            h.nodes[c.owner].name
        } else {
            name
        }
        .into(),
        mode,
        ability,
        attack_modes,
        default_mode,
        skills: integers(&d.get("_checkValidBySkillIndex")?)?,
        scaled,
        scale_keys,
        scale_modes,
        attack_index,
        numbers: flag("_applyBlackboardBySkill")?,
        strings: flag("_applyStrBlackboardBySkill")?,
        influence: flag("_influenceSkillBlackboard")?,
        raw: flag("_fromRawDataToSkill")?,
        borrow_range: flag("_applyTalentRange")?,
        write_range: flag("_writeRangeIdToProjectileBlackboard")?,
        override_parent: flag("_overwriteParentRangeId")?,
        override_default: flag("_overrideDefaultRangeId")?,
        cross_mode: flag("_affectWhenNotRootTalent")?,
        explicit_key: !name.is_empty(),
        object: h.nodes[c.owner].name.into(),
        order: path(h, c.owner),
        parent: h.nodes[c.owner]
            .parent
            .map(|i| path(h, i))
            .unwrap_or_default(),
    })
}

fn path(h: &Hierarchy<'_>, node: usize) -> Vec<usize> {
    let mut path: Vec<_> = h.chain(node).collect();
    path.reverse();
    path
}

/// The root unit's modes in list order, and its talents.
pub(super) fn resolve(file: &Path, h: &Hierarchy<'_>) -> Result<Graph> {
    let unit = h
        .components
        .values()
        .find(|c| c.owner == 0 && c.data.declares("_modes"))
        .ok_or_else(|| shape(file, "objects[0]".into(), "root unit with _modes"))?;
    let mut abilities = BTreeMap::new();
    let mut define = |c: &Component<'_>| -> Result<Arc<Ability>> {
        if let Some(known) = abilities.get(&c.id) {
            return Ok(Arc::clone(known));
        }
        let definition = Arc::new(Ability::read(c)?);
        abilities.insert(c.id, Arc::clone(&definition));
        Ok(definition)
    };
    let mut ability = |slot: Slot<'_, '_>| {
        let c = slot.component(h, "Ability", is_ability)?;
        c.map(&mut define).transpose()
    };
    let list = unit.data.get("_modes")?;
    let mut owners = Vec::new();
    let modes: Vec<UnitMode> = list
        .elements()?
        .map(|slot| {
            let mode = slot
                .component(h, "UnitMode", |c| {
                    matches!(
                        c.name,
                        "Torappu.Battle.UnitMode"
                            | "Torappu.Battle.TokenMode"
                            | "Torappu.Battle.TrapMode"
                    )
                })?
                .ok_or_else(|| slot.broken(ReferenceProblem::Missing))?;
            owners.push(mode.owner);
            Ok(UnitMode {
                path_id: mode.id,
                combat: ability(mode.data.get("_combat")?)?,
                attack: ability(mode.data.get("_attack")?)?,
                trigger: mode.data.get("_attackTrigger")?.trigger(h)?,
                general: mode
                    .data
                    .get("_generalAbilities")?
                    .elements()?
                    .filter_map(|slot| ability(slot).transpose())
                    .collect::<Result<_>>()?,
            })
        })
        .collect::<Result<_>>()?;
    let mut others = Vec::new();
    for name in UNIT_ABILITIES {
        if !unit.data.declares(name) {
            continue;
        }
        let field = unit.data.get(name)?;
        let slots = if name == "_commonAbilities" {
            let named = |(i, slot)| (format!("{name}[{i}]"), slot);
            field.elements()?.enumerate().map(named).collect()
        } else {
            vec![(name.to_owned(), field)]
        };
        for (field, slot) in slots {
            // Unit.InitCommonAbilities skips null too (2BCADEC).
            if let Some(ability) = ability(slot)? {
                others.push(UnitAbility { field, ability });
            }
        }
    }
    let talents = h
        .components
        .values()
        .filter(|c| c.data.declares("_overwriteTalentKey"))
        .map(|c| {
            let mut own = h.components.values().filter(|a| a.owner == c.owner);
            let ability = own.find(|a| is_ability(a)).map(&mut define).transpose()?;
            talent(h, c, &owners, ability)
        })
        .collect::<Result<_>>()?;
    let skills = h.components.values();
    let skills = skills.filter(|c| {
        c.data.declares("_resetMainAbilityCdWhenCastEnd") && !c.data.declares("_modes")
    });
    let enemy_skills = skills
        .map(|c| {
            let mut own = h.components.values().filter(|a| a.owner == c.owner);
            let ability = own.find(|a| is_ability(a)).map(&mut define).transpose()?;
            let ability = ability.ok_or_else(|| c.data.broken(ReferenceProblem::Missing))?;
            let mut above = h.chain(c.owner);
            Ok(EnemySkillPart {
                path_id: c.id,
                key: h.nodes[c.owner].name.into(),
                mode: above.find_map(|node| owners.iter().position(|&owner| owner == node)),
                ability,
            })
        })
        .collect::<Result<_>>()?;
    let direction = h
        .nodes
        .iter()
        .position(|n| n.name == "Direction")
        .map(|i| path(h, i))
        .unwrap_or_else(|| path(h, 0));
    let bodies = modes
        .iter()
        .zip(&owners)
        .map(|(mode, &owner)| {
            let c = &h.components[&h.ids[&mode.path_id]];
            let body = c
                .data
                .get("_bodyTransform")
                .and_then(|s| s.target(&h.ids))?;
            Ok(path(
                h,
                body.and_then(|k| h.components.get(&k))
                    .map_or(owner, |c| c.owner),
            ))
        })
        .collect::<Result<_>>()?;
    let flow = super::flow::read(h, unit)?;
    Ok(Graph {
        direction,
        bodies,
        flow,
        modes,
        abilities: others,
        talents,
        enemy_skills,
    })
}

#[test]
fn class_predicates_cover_every_schema_class_of_their_native_base() {
    let schema = Log::default().json(Path::new("prefab_data/schema.json"));
    let types = schema.unwrap();
    let count = |accepts: &dyn Fn(&str) -> bool| {
        let types = types.as_array().unwrap().iter();
        types
            .filter(|t| accepts(t["type"].as_str().unwrap()))
            .count()
    };
    assert_eq!(count(&|c| selector_source(c).is_some()), 18);
    assert_eq!(count(&is_selector), 52);
    assert_eq!(count(&is_range), 14);

    let mut fields = BTreeSet::new();
    for class in types.as_array().unwrap() {
        let own = class["tree"][3].as_array().unwrap();
        if own.iter().any(|f| f[1] == "_modes") {
            let refers = |f: &&Value| f.to_string().contains("\"PPtr<$Ability>\"");
            fields.extend(own.iter().filter(refers).map(|f| f[1].as_str().unwrap()));
        }
    }
    assert!(fields.into_iter().eq(UNIT_ABILITIES));
}
