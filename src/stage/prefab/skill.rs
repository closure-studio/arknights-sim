//! Skill graph discovery. Abilities, including groups, are built by the regular component reader.
use super::common::short;
use super::modes::{ModeIndices, is_ability};
use super::search::TriggerPrefab;
use super::*;
use crate::engine::Validator;
use crate::entity::{Family, SkillBehaviour, SkillClass, SkillFields};
use crate::parts::{SKILL_BEHAVIOURS, SKILLS, find};
use crate::read::Rule::Skills;
use std::ops::Range;

pub(in crate::stage) struct SkillPrefab {
    attack: ModeIndices,
    pub range: ModeIndices,
    pub sub: Vec<Talent>,
    pub usage: u8,
    pub writes_duration: bool,
    pub default_mode: Option<usize>,
    pub part: Judged<SkillPart>,
}

pub(crate) struct SkillPart {
    pub class: Arc<dyn SkillClass>,
    pub family: Family,
    pub fields: Arc<SkillFields>,
    pub(in crate::stage) trigger: Option<TriggerPrefab>,
    pub(in crate::stage) hide_range: bool,
    pub(in crate::stage) display: Option<(i64, crate::engine::RangeData)>,
    pub main: i64,
    pub other_roots: Vec<i64>,
    /// Each with what its signal has behind that of the skill, or without a signal.
    pub extra: Vec<(i64, Option<String>)>,
    pub retrigger: Option<(i64, Option<String>)>,
    pub(in crate::stage) tiles: Vec<(usize, search::SelectorPrefab)>,
    pub behaviours: Vec<(Arc<dyn SkillBehaviour>, Range<usize>)>,
    pub requests: Vec<Request>,
    pub effects: Vec<(String, String)>,
    pub(super) by_field: BTreeMap<(i64, &'static str), Range<usize>>,
    pub discard: Range<usize>,
    pub preview_buff: Option<usize>,
    pub scale: Option<&'static str>,
}

impl SkillPrefab {
    pub(super) fn read(file: &Path, h: &Hierarchy<'_>) -> Result<Self> {
        let skill = h
            .components
            .values()
            .find(|c| c.owner == 0 && c.data.declares("_maxTriggerTime"))
            .ok_or_else(|| shape(file, "objects[0]".into(), "root skill with _maxTriggerTime"))?;
        let d = &skill.data;
        Ok(Self {
            sub: modes::sub_talents(h)?,
            attack: ModeIndices::attack(d)?,
            range: ModeIndices::read(d, "_rangeIdModeIndex", "_extraRangeIdModeIndices")?,
            usage: d.flag("_rangeIdUsageType")?,
            default_mode: usize::try_from(d.get("_defaultModeIndex")?.field.int()?).ok(),
            writes_duration: d.flag("_writeDurationToAttackBlackboard")? != 0,
            part: Faults::read(|f| read(f, h, skill)),
        })
    }
    pub(in crate::stage) fn feeds(&self, mode: usize) -> bool {
        self.attack.feeds(mode)
    }
}

pub(super) fn behaviour(
    f: &Faults<'_>,
    h: &Hierarchy<'_>,
    c: &Component<'_>,
    reader: crate::parts::skill::BehaviourReader,
    requests: &mut Vec<Request>,
) -> Checked<Arc<dyn SkillBehaviour>> {
    use crate::parts::skill::BehaviourReader::*;
    let path = f.below(&format!("{}.", short(c.name)));
    let mut raw = Raw(&path, &c.data);
    common::requests(&path, c, requests, |_, _| {})?;
    let validator = if c.data.declares("_validator") {
        ability::reference(&path, h, &c.data, "_validator")?
    } else {
        None
    };
    if validator.is_some() && !matches!(reader, Validated(_)) {
        return Err(path.reject("_validator", Skills("require null")));
    }
    let part = match reader {
        Validated(read) => {
            let check = validator
                .map(|k| {
                    // Fever only ships the buff filter; no other validator lifecycle is established.
                    let v = h
                        .components
                        .get(&k)
                        .filter(|v| short(v.name) == "FilterBuffTargetValidator")
                        .ok_or_else(|| {
                            path.reject(
                                "_validator",
                                Skills("require FilterBuffTargetValidator or null"),
                            )
                        })?;
                    ability::read_validator(&path.below("_validator."), h, v, None, &mut Vec::new())
                })
                .transpose()?;
            read(&mut raw, check)?
        }
        Plain(read) => read(&mut raw)?,
        Singles(read, keys) => {
            for &key in keys {
                let slot = c
                    .data
                    .get(key)
                    .map_err(|_| path.reject(key, Data("require buff")))?;
                requests.push(request(&path.below(key), &slot, talent::anywhere)?);
            }
            read(&mut raw)?
        }
        Stages(read, keys) => {
            let start = requests.len();
            let mut ends = [0; 3];
            for (end, key) in ends.iter_mut().zip(keys) {
                requests.extend(talent::buffs(f, c, key, talent::anywhere)?);
                *end = requests.len() - start;
            }
            if c.data.declares("_tileSelector") {
                c.data.value("_tileSelector");
                requests.extend(talent::buffs(
                    f,
                    c,
                    "_buffOnAfterEndAnim",
                    talent::anywhere,
                )?);
            }
            read(&mut raw, ends)?
        }
    };
    c.data.close(&path);
    Ok(part)
}

fn read(f: &Faults<'_>, h: &Hierarchy<'_>, skill: &Component<'_>) -> Checked<SkillPart> {
    let name = short(skill.name);
    let read = find(SKILLS, name)
        .ok_or_else(|| f.reject(skill.name, Skills("no registered skill component")))?;
    let own = f.below(&format!("{name}."));
    let d = &skill.data;
    let mut raw = Raw(&own, d);
    let class = read(&mut raw)?;
    let flag = |key| {
        if d.declares(key) {
            Raw(&own, d).truth(key)
        } else {
            Ok(false)
        }
    };
    let reference = |key| -> Checked<Option<&Component<'_>>> {
        if !d.declares(key) {
            return Ok(None);
        }
        let bad = || own.reject(key, Data("require a local component reference or null"));
        d.get(key)
            .and_then(|v| v.target(&h.ids))
            .map_err(|_| bad())?
            .map(|i| h.components.get(&i).ok_or_else(bad))
            .transpose()
    };
    let validator = |key| -> Checked<Option<Validator>> {
        let Some(v) = reference(key)? else {
            return Ok(None);
        };
        let site = own.below(&format!("{key}."));
        ability::read_validator(&site, h, v, None, &mut Vec::new()).map(Some)
    };
    let trigger = d
        .declares("_trigger")
        .then(|| {
            d.get("_trigger")
                .and_then(|v| v.trigger(h))
                .map_err(|_| own.reject("_trigger", Data("require a local TargetTrigger or null")))
        })
        .transpose()?
        .flatten();
    let trigger = trigger
        .map(|t| search::any_trigger(&own.below("_trigger."), h, t.path_id))
        .transpose()?;
    // A display reset loads its boxes but never runs the selector's filters (2A62618).
    let display = reference("_rangeToShow")?
        .map(|s| {
            if !modes::is_selector(s.name) {
                return Err(own.reject("_rangeToShow", Data("require a local selector")));
            }
            let builds = h.components.values().any(|c| {
                c.owner == s.owner && matches!(short(c.name), "AutoLoadBoxRange" | "ConstBoxRange")
            });
            builds
                .then(|| search::range(&own.below("_rangeToShow."), h, s.owner))
                .transpose()
        })
        .transpose()?
        .flatten();
    let switch = flag("_switchToState")?;
    let begin = flag("_playSkillBeginAnim")?;
    let counter = reference("_progressSource")?;
    let is_counter = |name: &str| {
        matches!(
            name,
            "Torappu.Battle.Abilities.AbilityEventCounter"
                | "Torappu.Battle.Abilities.BuffTriggerEventCounter"
                | "Torappu.Battle.Abilities.MultiChargeAbilityEventCounter"
        )
    };
    if let Some(c) = counter {
        if !is_counter(c.name) {
            return Err(own.reject(
                &format!("_progressSource.{}", c.name),
                Skills("no registered progress counter"),
            ));
        }
        let count = h.components.values().filter(|v| is_counter(v.name)).count();
        if count != 1 {
            return Err(own.reject("_progressSource", Skills("require an unambiguous counter")));
        }
    }
    let counter_modes = if d.declares("_extraModeIndex") {
        let indices = d.get("_extraModeIndex").and_then(|v| modes::integers(&v));
        indices.map_err(|_| own.reject("_extraModeIndex", Data("require mode indices")))?
    } else {
        Vec::new()
    };
    let hide_range = flag("_hideRangeToShow")?;
    let fields = SkillFields {
        requires_token: flag("_onlyAvailableWhenTokenValid")?,
        counter: counter.is_some(),
        counter_modes,
        recover: raw.truth("_allowSpRecoveryWhenAffecting")?,
        global: raw.truth("_limitGlobalTriggerTime")?,
        maximum: raw.whole("_maxTriggerTime")?,
        free: raw.truth("_canCastWithNoSp")?,
        abnormal: raw.truth("_canUseInAbnormalState")?,
        silenced: raw.truth("_canSilenced")?,
        hidden: raw.truth("_hidden")?,
        early_end: raw.truth("_earlySkillFinishAtAttackFinished")?,
        early_voice: raw.truth("_earlyVoice")?,
        stop_on_interrupt: raw.truth("_stopAffectOnInterrupt")?,
        switch,
        during_born: if d.declares("_canCastDuringBorn") {
            let cast = raw.truth("_canCastDuringBorn")?;
            let enter = raw.truth("_canSwitchDuringBorn")?;
            if switch { enter } else { cast }
        } else {
            true
        },
        precheck: flag("_checkHasTargetBeforeDoCast")?,
        force_search: flag("_useTriggerInManualMode")?,
        no_target: flag("_allowNoTarget")?,
        like_attack: flag("_shouldCastLikeAttack")?,
        cast: d.declares("_isRemoteControlled"),
        force_show_range: flag("_forceToShowRange")?,
        use_base_range: flag("_forceUseBaseShowRange")?,
        remote: flag("_isRemoteControlled")?,
        skip_sp: flag("_skipSpCheckInSkillState")?,
        protect: flag("_uninterruptibleOnAbilityPredelay")?,
        reset: flag("_resetAbilityCooldownWhenCastEnd")?,
        refund: flag("_recoverSpIfNoTarget")? || flag("_recoverSpIfTargetDead")?,
        progress_sp: raw.truth("_showSpRatioAsProgress")?,
        overload: flag("_isOverloadSkill")?,
        escape: raw.truth("_useEscapeTime")?,
        force_front: raw.truth("_forceAnimFaceToDefault")?,
        begin: if begin { raw.word("_beginAnim")? } else { None },
        begin_down: if begin {
            raw.word("_beginAnimDown")?
        } else {
            None
        },
        begin_validator: validator("_beginAnimValidator")?,
        validator: validator("_availableValidator")?,
    };
    let invalid = || own.reject("_extraAbilities", Data("require local abilities"));
    let mut extra = Vec::new();
    let links = d.get("_extraAbilities").map_err(|_| invalid())?;
    let numbered = flag("_attachSignalIds")?;
    for (i, link) in links.elements().map_err(|_| invalid())?.enumerate() {
        let Some(k) = link.target(&h.ids).map_err(|_| invalid())? else {
            continue;
        };
        let c = h.components.get(&k).filter(|c| is_ability(c));
        // 2A51C38, which counts the empty links too.
        let signal = numbered.then(|| format!(".extra.{i}"));
        extra.push((c.ok_or_else(invalid)?.id, signal));
    }
    // These cast one by themselves (2A75148, 2A75850, 2A6B574, 2A698B0), and find it
    // among the extra abilities.
    for name in ["_restoreAbility", "_ctrlAbility", "_redeployAbility"] {
        if d.declares(name) {
            let cast = reference(name)?.map(|c| c.id);
            if !extra.iter().any(|(id, _)| Some(*id) == cast) {
                return Err(own.reject(name, Data("require an extra ability")));
            }
        }
    }
    if counter.is_some_and(|c| {
        c.owner != skill.owner
            && !extra.iter().any(|(id, _)| {
                h.chain(c.owner)
                    .any(|n| n == h.components[&h.ids[id]].owner)
            })
    }) {
        return Err(own.reject(
            "_progressSource",
            Skills("require a counter on the main or an extra ability"),
        ));
    }
    // 2A71D84
    let signal = flag("_emitRetriggerSignal")?.then(|| ".retrigger.1".to_owned());
    let retrigger = reference("_retriggerAbility")?.map(|c| (c.id, signal));
    let mut roots = h
        .components
        .values()
        .filter(|c| c.owner == 0 && is_ability(c));
    let main = roots
        .next()
        .ok_or_else(|| own.reject("ability", Data("require a main ability on the root")))?;
    let beside: Vec<_> = extra.iter().chain(&retrigger).map(|own| own.0).collect();
    let mut other_roots = Vec::new();
    for other in roots {
        // AttachOrDetachSkill.Awake (2A52E3C) takes every root ability in component order.
        if name != "AttachOrDetachSkill" && !beside.contains(&other.id) {
            return Err(own.reject(
                &format!("_abilities.{}", other.name),
                Data("require one unambiguous main ability"),
            ));
        }
        other_roots.push(other.id);
    }
    let mut referenced = std::collections::BTreeSet::new();
    // MoveLikeRespawnByProjectileBehaviour casts this child directly as its restore ability.
    for c in h.components.values() {
        if short(c.name) == "MoveLikeRespawnByProjectileBehaviour" {
            if let Some(k) = restore_ability(&own, h, c)? {
                referenced.insert(k);
            }
        }
    }
    // 3142200: ExtraAbilities is a behaviour beside the ability that owns its children.
    for c in h.components.values().filter(|c| {
        is_ability(c)
            || c.name == "Torappu.Battle.Abilities.ExtraAbilities"
                && h.components
                    .values()
                    .any(|a| a.owner == c.owner && is_ability(a))
    }) {
        for field in [
            "_abilities",
            "_wrappedAbilities",
            "_abilityConfigs",
            "_buildStoneAbility",
        ] {
            if !c.data.declares(field) {
                continue;
            }
            let invalid = || own.reject(field, Data("require local abilities"));
            if field == "_buildStoneAbility" {
                let link = c.data.get(field).map_err(|_| invalid())?;
                if let Some(k) = link.target(&h.ids).map_err(|_| invalid())? {
                    referenced.insert(k);
                }
                continue;
            }
            let entries = c.data.get(field).map_err(|_| invalid())?;
            for entry in entries.elements().map_err(|_| invalid())? {
                let entry = if field == "_abilityConfigs" {
                    entry.get("_ability").map_err(|_| invalid())?
                } else {
                    entry
                };
                if let Some(k) = entry.target(&h.ids).map_err(|_| invalid())? {
                    referenced.insert(k);
                }
            }
        }
    }
    let mut leftover = std::collections::BTreeSet::new();
    for (&k, c) in &h.components {
        if c.owner != 0
            && is_ability(c)
            && !referenced.contains(&k)
            && !beside.contains(&c.id)
            && !h
                .components
                .values()
                .any(|t| t.owner == c.owner && t.data.declares("_overwriteTalentKey"))
        {
            // BasicSkill has its one m_ability (2A4EBF8) and its extra ones: a child object to which nothing
            // refers is never assigned.
            let mut others = h.components.values().filter(|other| other.id != c.id);
            if others.any(|other| mentions(other.data.field.value, c.id)) {
                return Err(own.reject(
                    &format!("_abilities.{}", c.name),
                    Skills("require an ability referenced by the skill or its group"),
                ));
            }
            leftover.insert(c.owner);
        }
    }
    let mut tiles = Vec::new();
    let mut behaviours = Vec::new();
    let mut requests = Vec::new();
    let mut preview_buff = None;
    let mut by_field = BTreeMap::new();
    let mut discard = 0..0;
    // BasicSkill 2A4F5F8, AppearSkill 2A4F42C, ChantBeforeSkill 2E2AC8C.
    let mut effects = Vec::new();
    let mut add = |field: &str, key: &str| effects.push((field.to_owned(), key.to_owned()));
    d.each_effect(
        &["_beginEffect", "_overrideStartEffect", "_endEffect"],
        &mut add,
    );
    for c in h.components.values() {
        if h.chain(c.owner).any(|node| leftover.contains(&node)) {
            continue;
        }
        let start = requests.len();
        let class_name = short(c.name);
        if let Some(reader) = find(SKILL_BEHAVIOURS, class_name).filter(|_| c.owner == 0) {
            let part = behaviour(f, h, c, reader, &mut requests)?;
            c.data.each_effect(
                &[
                    "_effects",
                    "_mainChantEffects",
                    "_extraChantEffects",
                    "_chantSuccessEffects",
                    "_beforeEndEffects",
                ],
                &mut add,
            );
            if part.chant().is_some_and(|chant| chant.shot.is_some()) {
                let tile = c
                    .data
                    .get("_tileSelector")
                    .and_then(|v| v.target(&h.ids))
                    .map_err(|_| {
                        own.reject("_tileSelector", Data("require local selector or null"))
                    })?;
                if let Some(k) = tile {
                    tiles.push((
                        behaviours.len(),
                        search::selector(
                            &own.below("_tileSelector."),
                            h,
                            Some(h.components[&k].id),
                            true,
                        )?,
                    ));
                }
            }
            behaviours.push((part, start..requests.len()));
            continue;
        }
        common::requests(f, c, &mut requests, |field, range| {
            by_field.insert((c.id, field), range);
        })?;
        if c.id == skill.id {
            if c.data.declares("_buffWhenDiscardWithBullet") {
                requests.extend(talent::buffs(
                    f,
                    c,
                    "_buffWhenDiscardWithBullet",
                    talent::anywhere,
                )?);
            }
            discard = start..requests.len();
        }
        if ability::preview(c).0 && requests.len() > start {
            preview_buff.get_or_insert(start);
        }
        if c.name.starts_with("Torappu.Battle.Skills.") {
            f.reject(c.name, Skills("no registered skill behaviour"));
        }
    }
    let scale = ability::preview(main).1;
    d.close(&own);
    // BasicSkill.familyGroup 2A55B28, which only this class overrides (26877B8).
    let family = if name == "ReplacementSkillAsAttack" {
        Family::Attack
    } else {
        Family::Skill
    };
    Ok(SkillPart {
        class,
        family,
        fields: Arc::new(fields),
        hide_range,
        trigger,
        display,
        main: main.id,
        other_roots,
        extra,
        retrigger,
        tiles,
        behaviours,
        requests,
        effects,
        by_field,
        discard,
        preview_buff,
        scale,
    })
}

fn mentions(value: &serde_json::Value, id: i64) -> bool {
    match value {
        serde_json::Value::Array(items) => items.iter().any(|item| mentions(item, id)),
        other => other.as_i64() == Some(id),
    }
}

fn restore_ability(f: &Faults<'_>, h: &Hierarchy<'_>, c: &Component<'_>) -> Checked<Option<usize>> {
    if !c.data.declares("_restoreAbility") {
        return Ok(None);
    }
    let bad = || f.reject("_restoreAbility", Data("require a local ability reference"));
    let Some(k) = c
        .data
        .get("_restoreAbility")
        .map_err(|_| bad())?
        .target(&h.ids)
        .map_err(|_| bad())?
    else {
        return Ok(None);
    };
    h.components
        .get(&k)
        .filter(|c| is_ability(c))
        .map(|_| k)
        .ok_or_else(bad)
        .map(Some)
}

/// The `MoveLikeRespawnByProjectileBehaviour` reference points at an ability child.
#[test]
fn respawn_behaviour_restore_reference_points_at_an_ability() {
    super::shipped::Shipped::sample("skill/skchr_aglna2_3", &[], |_, _, h| {
        let c = h
            .components
            .values()
            .find(|c| short(c.name) == "MoveLikeRespawnByProjectileBehaviour")
            .unwrap();
        Faults::read(|f| {
            let k = restore_ability(f, h, c)?.unwrap();
            assert!(is_ability(&h.components[&k]));
            Ok(())
        })
        .unwrap();
    });
}

/// 3142200: the behaviour owns these children, not the skill's _extraAbilities. Without its reference a child
/// brings nothing.
#[test]
fn skill_children_without_a_reference_are_left_out() {
    for (key, fewer) in [
        ("skill/skchr_svash2_2", true),
        ("skill/skchr_renatu_2", false),
    ] {
        let load = |changes: &[(&str, Value)]| {
            super::shipped::Shipped::sample(key, changes, |file, _, h| {
                SkillPrefab::read(file, h).unwrap().part
            })
        };
        let left = load(&[("_abilities", serde_json::json!([]))]).unwrap();
        let part = load(&[]).unwrap_or_else(|e| panic!("{key}: {e:?}"));
        assert!(part.extra.is_empty());
        assert_eq!(left.requests.len() < part.requests.len(), fewer, "{key}");
    }
}

/// The children of an AbilitySelectableGroup are in its `_abilityConfigs`, those of the others are the list itself.
#[test]
fn skill_abilities_of_a_selectable_group_are_referenced() {
    let load = |key: &str, changes: &[(&str, Value)]| {
        super::shipped::Shipped::sample(&format!("skill/{key}"), changes, |file, _, h| {
            SkillPrefab::read(file, h).unwrap().part
        })
    };
    for key in ["skchr_puzzle_1", "skchr_firwhl_1"] {
        assert!(load(key, &[]).is_ok(), "{key}");
        // Nobody refers to it any more, so it is left out; an unread reference still refuses it.
        let empty = ("_abilityConfigs", serde_json::json!([]));
        assert!(load(key, &[empty.clone()]).is_ok(), "{key}");
        let id = super::shipped::Shipped::sample(&format!("skill/{key}"), &[], |_, _, h| {
            let mut all = h.components.values().filter(|c| c.owner != 0);
            all.find(|c| c.name.ends_with(".MeleeAttack")).unwrap().id
        });
        let why = load(key, &[empty, ("_selector", serde_json::json!([0, id]))]);
        let why = why.err().unwrap();
        let orphan = "ReplacementSkillFixed._abilities.Torappu.Battle.Abilities.MeleeAttack";
        assert!(why.iter().any(|(path, _)| path == orphan), "{key}: {why:?}");
    }
}
#[test]
fn what_a_skill_behaviour_cannot_do_is_refused() {
    let load = |key, changes: &[(&str, Value)]| {
        super::shipped::Shipped::sample(key, changes, |file, _, h| {
            SkillPrefab::read(file, h).unwrap().part
        })
    };
    assert!(load("skill/skchr_tmoris_1", &[]).is_ok());
    assert!(load("skill/skchr_tmoris_2", &[]).is_ok());
    let validator = "FeverCommonBehaviour._validator";
    let torn = [("_validator", serde_json::json!([]))];
    let wrong = [(
        "_validator",
        serde_json::json!([0, 4875219981316198444_i64]),
    )];
    for (key, changes, field) in [
        ("skill/skchr_tmoris_1", &wrong[..], validator),
        ("skill/skchr_tmoris_2", &torn, validator),
    ] {
        let why = load(key, changes).err().unwrap();
        assert!(why.iter().any(|(path, _)| path.ends_with(field)), "{why:?}");
    }
}
/// 2E33340 only shows that the skill is ready.
#[test]
fn ready_skill_effect_is_read_and_changes_nothing() {
    super::shipped::Shipped::sample("skill/skchr_provs_1", &[], |file, _, h| {
        let part = SkillPrefab::read(file, h).unwrap().part.unwrap();
        assert_eq!(part.behaviours.len(), 1);
        assert_eq!(format!("{:?}", part.behaviours[0].0), "Ready");
    });
}
