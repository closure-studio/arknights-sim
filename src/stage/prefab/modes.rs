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

/// The root unit's modes in list order.
pub(super) fn resolve(file: &Path, h: &Hierarchy<'_>) -> Result<Vec<UnitMode>> {
    let unit = h
        .components
        .values()
        .find(|c| c.owner == 0 && c.data.declares("_modes"))
        .ok_or_else(|| shape(file, "objects[0]".into(), "root unit with _modes"))?;
    let mut abilities = BTreeMap::new();
    let mut ability = |slot: Slot<'_, '_>| -> Result<Option<Arc<Ability>>> {
        // Exactly the 89 Ability subclasses in schema.json serialize `_metadata`.
        let Some(c) = slot.component(h, "Ability", |c| c.data.declares("_metadata"))? else {
            return Ok(None);
        };
        if let Some(known) = abilities.get(&c.id) {
            return Ok(Some(Arc::clone(known)));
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
        Ok(Some(definition))
    };
    let list = unit.data.get("_modes")?;
    list.elements()?
        .map(|slot| {
            let mode = slot
                .component(h, "UnitMode", |c| c.name == "Torappu.Battle.UnitMode")?
                .ok_or_else(|| slot.broken((0, 0), ReferenceProblem::Missing))?;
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
            })
        })
        .collect()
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
}
