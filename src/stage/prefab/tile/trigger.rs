use super::*;
use crate::engine::{RangeData, action::ActionList};
use crate::parts::{
    effect::Index,
    tile::trigger::{self, Button, Cast, Creep},
};

pub(super) fn range(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    base: &Component<'_>,
) -> Checked<Option<(usize, RangeData)>> {
    let (own, name) = match base.name {
        CAST | CREEP => {
            let (key, kind) = if base.name == CAST {
                ("_extraTargetRange", "Torappu.Battle.PhysicsRange")
            } else {
                ("_creepRange", "Torappu.Battle.ConstBoxRange")
            };
            let range = ability::reference(f, h, &base.data, key)?
                .and_then(|i| h.components.get(&i))
                .filter(|c| c.name == kind)
                .ok_or_else(|| f.reject(key, Levels("require a local range of the tile's type")))?;
            (range, key)
        }
        BUTTON => {
            let range = h
                .components
                .values()
                .find(|c| c.name == "Torappu.Battle.GlobalRange")
                .ok_or_else(|| f.reject("range", Levels("require a GlobalRange")))?;
            (range, "range")
        }
        _ => return Ok(None),
    };
    let (id, range) = search::range(f, h, own.owner)?;
    if id != own.id || h.nodes[own.owner].parent != Some(base.owner) {
        return Err(f.reject(name, Levels("require the range directly under the tile")));
    }
    Ok(Some((own.owner, range)))
}

// A tile record is decoded before a level supplies action templates.
pub(super) fn effects(f: &Faults<'_>, base: &Component<'_>) -> Checked<Arc<Index>> {
    let bad = || {
        f.reject(
            "effect_index.json",
            Data("require a readable effect index beside the tile directory"),
        )
    };
    let root = base
        .data
        .field
        .file
        .parent()
        .and_then(Path::parent)
        .ok_or_else(bad)?;
    Log::load(|log| match Index::open(log, root)? {
        Some(index) => Ok(index),
        None => Ok(Index::open(log, &root.join("actions"))?.unwrap_or_default()),
    })
    .map_err(|_| bad())
}
fn effect(r: &mut dyn Fields, index: &Index, key: &'static str) -> Checked<String> {
    let name = r.word(key)?.unwrap_or_default();
    if !name.is_empty() && !index.knows(&name) {
        return Err(r.reject(
            key,
            Data("require an effect or explicit null in effect_index.json"),
        ));
    }
    Ok(name)
}
fn actions(f: &Faults<'_>, d: &Slot<'_, '_>, key: &'static str) -> Checked<Value> {
    let bad = || f.reject(key, Data("require a serialized action list"));
    let slot = d.get(key).map_err(|_| bad())?;
    slot.unset(f, Levels, &["SerializedObjectReferences"]);
    let raw = slot
        .get("SerializedState")
        .and_then(|v| v.field.string())
        .map_err(|_| bad())?;
    serde_json::from_str(raw).map_err(|_| bad())
}
fn list(f: &Faults<'_>, base: &Component<'_>, key: &'static str) -> Checked<ActionList> {
    let list = actions(f, &base.data, key)?;
    Log::load(|log| trigger::action_list(Field::root(log, base.data.field.file, &list), key))
        .map_err(|err| {
            let own = f.below(&format!("{key}.SerializedState"));
            for failure in err.failures() {
                match failure {
                    Failure::Refused { path, rule, .. } => {
                        own.reject(path, *rule);
                    }
                    Failure::Unread { path, .. } => {
                        own.unread(path);
                    }
                    Failure::Unregistered { path, class, .. } => {
                        own.below(path).unregistered(class);
                    }
                    _ => {}
                }
            }
            own.reject("", Levels("require a supported tile action list"))
        })
}
pub(super) fn run_actions(f: &Faults<'_>, base: &Component<'_>) -> Checked<Arc<dyn TileClass>> {
    Ok(Arc::new(trigger::RunActionsForTile {
        start: list(f, base, "_actionsOnGameStart")?,
        over: list(f, base, "_actionsOnGameOver")?,
    }))
}
pub(super) fn cast(
    f: &Faults<'_>,
    base: &Component<'_>,
    extra: RangeData,
) -> Checked<Arc<dyn TileClass>> {
    let mut r = Raw(f, &base.data);
    let mut options = None;
    r.below("_targetOptions", &mut |o| {
        options = Some(crate::parts::target::options::target_options(o)?);
        Ok(())
    })?;
    let side = match r.whole("_sourceSide")? {
        0 => None,
        mask => Some(
            BattleSide::from_mask(mask)
                .ok_or_else(|| f.reject("_sourceSide", Data("require NONE or one side bit")))?,
        ),
    };
    for key in ["_actionsOnTrigger", "_actionsToSlot"] {
        let v = actions(f, &base.data, key)?;
        if !v.is_null() && !v.as_array().is_some_and(Vec::is_empty) {
            return Err(f.reject(key, Levels("require no additional tile actions")));
        }
    }
    let actions = list(f, base, "_actions")?;
    let index = effects(f, base)?;
    Ok(Arc::new(Cast {
        options: Arc::new(options.unwrap()),
        side,
        extra,
        actions,
        max: r.whole("_castMaxCnt")?,
        combat: r.truth("_onlyCombatEnemyInExtraRange")?,
        cast: effect(&mut r, &index, "_castEffect")?,
        hit: effect(&mut r, &index, "_hitEffect")?,
        index,
    }))
}

pub(super) fn creep(
    f: &Faults<'_>,
    base: &Component<'_>,
    range: RangeData,
    modes: usize,
) -> Checked<Arc<dyn TileClass>> {
    let mut r = Raw(f, &base.data);
    let mut stop = None;
    r.below("_stopCreepCharacterOption", &mut |o| {
        stop = Some(crate::parts::target::options::target_options(o)?);
        Ok(())
    })?;
    let mut mode = |key| {
        let n = r.whole(key)? as usize;
        if n >= modes {
            return Err(f.reject(key, Levels("require a dynamic buff mode")));
        }
        Ok(n)
    };
    let normal = mode("_defaultMode")?;
    let active = mode("_creepMode")?;
    let index = effects(f, base)?;
    // 2EF6FA8 → 68E9F20 uses UnityEngine.Random, not a battle stream.
    let mut count = 0;
    r.each("_creepDirectionEffects", &mut |group| {
        count += 1;
        group.ignore(Unused::Native, &["direction"]);
        group.each("effects", &mut |pair| {
            pair.ignore(Unused::Battle, &["weight"]);
            let key = effect(pair, &index, "effect")?;
            if !key.is_empty() && !index.visual_only(&key) {
                return Err(pair.reject("effect", Levels("require a purely visual creep effect")));
            }
            Ok(())
        })
    })?;
    if count != 5 {
        return Err(f.reject(
            "_creepDirectionEffects",
            Levels("require four directions and E_NUM"),
        ));
    }
    Ok(Arc::new(Creep {
        stop: Arc::new(stop.unwrap()),
        range,
        normal,
        active,
        protect: r.real("_creepProtectTime")?,
    }))
}

pub(super) fn button(
    f: &Faults<'_>,
    base: &Component<'_>,
) -> Checked<(Arc<dyn TileClass>, Option<Grants>)> {
    let index = effects(f, base)?;
    let mut r = Raw(f, &base.data);
    let mut request = None;
    r.below("_buff", &mut |v| {
        request = Some(crate::parts::buff::request(v, talent::anywhere)?);
        Ok(())
    })?;
    let mut effects = vec![];
    r.each("_effects", &mut |pair| {
        let dir = pair.whole("direction")?;
        if !(0..4).contains(&dir) {
            return Err(pair.reject("direction", Data("require a cardinal direction")));
        }
        pair.below("effect", &mut |e| {
            e.ignore(Unused::Battle, &["direction", "offset"]);
            effects.push((dir, effect(e, &index, "key")?));
            Ok(())
        })
    })?;
    r.ignore(Unused::Battle, &["_infoKey"]);
    let read = |r: &mut dyn Fields, k: &'static str| {
        r.word(k)?
            .filter(|s| !s.is_empty())
            .ok_or_else(|| r.reject(k, Data("require a blackboard key")))
    };
    let button = Button {
        mass: r.whole("_activateMass")?,
        block: r.whole("_activateBlockCnt")?,
        block_key: read(&mut r, "_activateBlockCntKey")?,
        direction: read(&mut r, "_sourceDirectionKey")?,
        signal: read(&mut r, "_buttonSignalKey")?,
        effects,
        index,
    };
    // Compile the controller buff through Effects::terrain. No occupant receives it on entry.
    let options = OptionsData {
        side: 0,
        any_side: false,
        motion: (false, false),
        category: 0,
        advanced: false,
        excluded_buffs: vec![],
        unit_types: None,
        ignore_target_free: false,
        only_some: false,
        spared: Default::default(),
        ignore_motion: false,
        ignore_ally_free: false,
        ignore_heal_free: false,
        excluded_flag: None,
        contained_flag: None,
        professions: 0,
        purpose: 0,
    };
    let grants = Grants {
        options: Arc::new(options),
        side: None,
        clear: false,
        mode: 0,
        groups: vec![vec![request.unwrap()]],
        enemy_switch: false,
    };
    Ok((Arc::new(button), Some(grants)))
}
