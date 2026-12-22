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
    /// The ability on its own object, which receives the whole talent board (2A78E54, 2A77B60).
    pub ability: Option<Arc<Ability>>,
    /// The indices of the modes whose slots receive its attack entries, in order: a root talent or
    /// one of that mode (2A78964), subject to `_attackBlackboardModeIndex` (2A87044).
    pub attack_modes: Vec<usize>,
    /// The skill indices it is limited to; empty for no limit (2A78734).
    pub(in crate::stage) skills: Vec<i32>,
    /// The first set switch that joins its board with the selected skill's.
    pub(in crate::stage) skill_switch: Option<&'static str>,
}

/// What a unit prefab configures by reference.
pub(in crate::stage) struct Graph {
    pub modes: Vec<UnitMode>,
    pub abilities: Vec<UnitAbility>,
    /// In hierarchy order, which is the order of assignment.
    pub talents: Vec<Talent>,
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

/// Matches exactly the 50 TargetSelector subclasses in schema.json.
fn is_selector(class: &str) -> bool {
    class
        .strip_prefix("Torappu.Battle.")
        .is_some_and(|n| n.contains("Selector") && !n.starts_with("Abilities."))
        && selector_source(class).is_none()
}

impl<'a> Slot<'a, '_> {
    fn declares(&self, name: &str) -> bool {
        self.node[3]
            .as_array()
            .is_some_and(|fields| fields.iter().any(|f| f[1] == name))
    }

    fn broken(&self, (file_id, path_id): (i32, i64), problem: ReferenceProblem) -> LoadError {
        LoadError::Reference(ReferenceError {
            file: self.field.file.into(),
            path: self.field.path.to_string(),
            file_id,
            path_id,
            problem,
        })
    }

    /// The component this PPtr names, or `None` for null.
    fn component<'h>(
        &self,
        h: &'h Hierarchy<'a>,
        expected: &'static str,
        accepts: impl Fn(&Component<'a>) -> bool,
    ) -> Result<Option<&'h Component<'a>>> {
        let target = self.pointer()?;
        if target == (0, 0) {
            return Ok(None);
        }
        if target.0 != 0 {
            return Err(self.broken(target, ReferenceProblem::External));
        }
        let index = h
            .ids
            .get(&target.1)
            .ok_or_else(|| self.broken(target, ReferenceProblem::Missing))?;
        match h.components.get(index) {
            Some(c) if accepts(c) => Ok(Some(c)),
            // Every local object outside `components` is a GameObject.
            other => {
                let actual = other.map_or("GameObject", |c| c.name).into();
                Err(self.broken(target, ReferenceProblem::Class { expected, actual }))
            }
        }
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

fn integers(slot: &Slot<'_, '_>) -> Result<Vec<i32>> {
    slot.elements()?.map(|n| n.typed("int")?.int()).collect()
}

fn talent(
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    owners: &[usize],
    ability: Option<Arc<Ability>>,
) -> Result<Talent> {
    let d = &c.data;
    let name = d.get("_overwriteTalentKey")?.typed("string")?.string()?;
    // UnitMode._InitTalents (2BD5C44) claims every talent below the mode's object.
    let mode = std::iter::successors(Some(c.owner), |&n| h.nodes[n].parent)
        .find_map(|node| owners.iter().position(|&owner| owner == node));
    let mut attack_modes = Vec::new();
    let mut skill_switch = None;
    // Exactly the Talent subclasses override GenerateAttackBlackboard; the base returns null.
    if d.declares("_attackBlackboardModeIndex") {
        let index = d.get("_attackBlackboardModeIndex")?.typed("int")?.int()?;
        let extra = integers(&d.get("_extraAttackBlackboardModeIndices")?)?;
        let admits = |i: usize| {
            index < 0
                || std::iter::once(&index)
                    .chain(&extra)
                    .any(|&n| n as usize == i)
        };
        attack_modes = (0..owners.len())
            .filter(|&i| mode.is_none_or(|m| m == i) && admits(i))
            .collect();
        for (name, applies) in [
            // BasicTalent._CreateBlackboard (2A77F20) reads the skill's board.
            ("_applyTalentScale", true),
            ("_applyBlackboardBySkill", true),
            ("_applyStrBlackboardBySkill", true),
            // Character._PreprocessTalents (2B6C2C8) adds root talents to it.
            ("_influenceSkillBlackboard", mode.is_none()),
        ] {
            if d.flag(name)? != 0 && applies {
                skill_switch.get_or_insert(name);
            }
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
        skills: integers(&d.get("_checkValidBySkillIndex")?)?,
        skill_switch,
    })
}

/// The root unit's modes in list order, and its talents.
pub(super) fn resolve(file: &Path, h: &Hierarchy<'_>) -> Result<Graph> {
    let unit = h
        .components
        .values()
        .find(|c| c.owner == 0 && c.data.declares("_modes"))
        .ok_or_else(|| shape(file, "objects[0]".into(), "root unit with _modes"))?;
    let mut abilities = BTreeMap::new();
    // Exactly the 89 Ability subclasses in schema.json serialize `_metadata`.
    let is_ability = |c: &Component<'_>| c.data.declares("_metadata");
    let mut define = |c: &Component<'_>| -> Result<Arc<Ability>> {
        if let Some(known) = abilities.get(&c.id) {
            return Ok(Arc::clone(known));
        }
        let metadata = c.data.get("_metadata")?;
        let definition = Arc::new(Ability {
            path_id: c.id,
            class: c.name.into(),
            blackboard_prefix: metadata
                .get("blackboardPrefix")?
                .typed("string")?
                .string()?
                .into(),
        });
        abilities.insert(c.id, Arc::clone(&definition));
        Ok(definition)
    };
    let mut ability = |slot: Slot<'_, '_>| {
        let c = slot.component(h, "Ability", is_ability)?;
        c.map(&mut define).transpose()
    };
    let list = unit.data.get("_modes")?;
    let mut owners = Vec::new();
    let modes = list
        .elements()?
        .map(|slot| {
            let mode = slot
                .component(h, "UnitMode", |c| c.name == "Torappu.Battle.UnitMode")?
                .ok_or_else(|| slot.broken((0, 0), ReferenceProblem::Missing))?;
            owners.push(mode.owner);
            let trigger = mode
                .data
                .get("_attackTrigger")?
                .component(h, "TargetTrigger", |c| selector_source(c.name).is_some())?;
            Ok(UnitMode {
                path_id: mode.id,
                combat: ability(mode.data.get("_combat")?)?,
                attack: ability(mode.data.get("_attack")?)?,
                trigger: trigger
                    .map(|t| -> Result<_> {
                        Ok(Trigger {
                            path_id: t.id,
                            class: t.name.into(),
                            selector: t.data.selector(h, t)?.map(|s| Selector {
                                path_id: s.id,
                                class: s.name.into(),
                            }),
                        })
                    })
                    .transpose()?,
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
    Ok(Graph {
        modes,
        abilities: others,
        talents,
    })
}

#[test]
fn class_predicates_cover_every_schema_class_of_their_native_base() {
    let types = read::json(Path::new("prefab_data/schema.json")).unwrap();
    let count = |accepts: &dyn Fn(&str) -> bool| {
        let types = types.as_array().unwrap().iter();
        types
            .filter(|t| accepts(t["type"].as_str().unwrap()))
            .count()
    };
    assert_eq!(count(&|c| selector_source(c).is_some()), 18);
    assert_eq!(count(&is_selector), 50);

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
