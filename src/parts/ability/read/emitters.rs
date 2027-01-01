//! Effect lifetime is visual. Only creation can advance the battle's trivial stream.
use super::{Behaviour, Row};
use crate::engine::ability::BehaviourClass;
use crate::engine::{BattleController as B, InstanceId, Listener, UnitEvent};
use crate::entity::{AbilityEvent as Event, AbilityRef, PartState, parse_direction};
use crate::read::{
    Fields, Result,
    Rule::{Abilities, Data},
    Unused,
};
use std::sync::Arc;

fn play(b: &mut B, key: &str, owner: InstanceId, target: Option<InstanceId>, hold: bool) {
    if key.is_empty() {
        return;
    }
    // The shipped emitters have no random steps (actions/effect_index.json); a full index can supply them.
    if let Some(index) = b.game().unwrap().run.effects.clone() {
        if index.knows(key) {
            index.create(b, key, Some(owner), target, hold);
        } else {
            b.refuse_effect(key.into());
        }
    }
}

fn event(r: &mut dyn Fields, key: &'static str) -> Result<Event> {
    Event::ALL
        .get(r.whole(key)? as usize)
        .copied()
        .ok_or_else(|| r.reject(key, Data("require an AbilityStandard event from 0 to 8")))
}

/// ScreenEffectEmitter 312E6D4, 312EBC4: one effect on the camera or in the middle of the map, which goes with its event.
pub(in crate::parts) fn screen(r: &mut Row<'_>) -> Result<Behaviour> {
    r.event("_startEv")?;
    r.event("_endEv")?;
    if r.truth("_isCameraEffect")? {
        // CreateCameraEffect makes no Effect of the battle.
        r.ignore(Unused::Battle, &["_effect"]);
    } else {
        super::visual_marker(r, "_effect")?;
    }
    Ok(Arc::new(crate::parts::behaviour::effect::Shown {
        random: 0,
    }))
}

#[derive(Debug)]
struct Channel {
    start: Event,
    effect: String,
    hit: String,
    extra: Arc<[(Event, String)]>,
}
#[derive(Default, Clone)]
struct Playing {
    started: bool,
    checkpoint: Option<Listener>,
}

pub(in crate::parts) fn channel_group(r: &mut Row<'_>) -> Result<Behaviour> {
    r.event("_stopOnEvent")?;
    r.truth("_stopOnAttackFinished")?;
    let mut extra = vec![];
    r.each("_extraEventGroup", &mut |g| {
        let start = event(g, "playOnEvent")?;
        event(g, "stopOnEvent")?;
        g.truth("stopOnAttackFinished")?;
        if let Some(key) = g.word("effect")? {
            extra.push((start, key));
        }
        Ok(())
    })?;
    Ok(Arc::new(Channel {
        start: r.event("_playOnEvent")?,
        effect: r.text("_effect")?,
        hit: r.text("_hitEffect")?,
        extra: extra.into(),
    }))
}
impl BehaviourClass for Channel {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Playing::default())
    }
    fn cast_start(&self, b: &mut B, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Playing>(a, i).started = false;
    }
    // 31240A0, 3124C90, 3125B7C. The checkpoint subscription belongs to the attachment, not the cast.
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, ev: Event) {
        let Some(id) = b.ability(a).owner.lock(b) else {
            return;
        };
        if ev == Event::Attached && self.extra.iter().any(|(e, _)| *e == Event::CheckPoint) {
            let extra = self.extra.clone();
            let cb: Listener = Arc::new(move |b, _| {
                for (e, key) in extra.iter() {
                    if *e == Event::CheckPoint {
                        play(b, key, id, Some(id), false);
                    }
                }
            });
            b.unit_mut(id)
                .events
                .listen(UnitEvent::AttackCheckpoint, false, &cb);
            b.behaviour_mut::<Playing>(a, i).checkpoint = Some(cb);
        } else if ev == Event::Detached {
            if let Some(cb) = b.behaviour_mut::<Playing>(a, i).checkpoint.take() {
                b.unit_mut(id)
                    .events
                    .forget(UnitEvent::AttackCheckpoint, &cb);
            }
        }
        if !b.ability(a).cast.first {
            return;
        }
        if self.start == ev && !b.behaviour::<Playing>(a, i).started && !self.effect.is_empty() {
            play(b, &self.effect, id, Some(id), false);
            b.behaviour_mut::<Playing>(a, i).started = true;
        }
        // 3124FA0 marks the local EventGroup copy, not the list entry.
        for (start, key) in self.extra.iter() {
            if ev == *start {
                play(b, key, id, Some(id), false);
            }
        }
    }
    fn cast_on_target(&self, b: &mut B, a: &AbilityRef, _: usize, target: Option<InstanceId>) {
        if let (Some(owner), Some(_)) = (b.ability(a).owner.lock(b), target) {
            play(b, &self.hit, owner, target, false);
        }
    }
}

#[derive(Debug)]
struct Area {
    start: Event,
    once: bool,
    hold: bool,
    effects: Vec<String>,
}
#[derive(Default, Clone)]
struct Casted(bool);

pub(in crate::parts) fn area(r: &mut Row<'_>) -> Result<Behaviour> {
    r.event("_stopCastEffectOnEvent")?;
    r.truth("_oneShot")?;
    Ok(Arc::new(Area {
        start: r.event("_playCastEffectOnEvent")?,
        once: r.truth("_onlyCastOnce")?,
        hold: r.truth("_holdByOwner")?,
        effects: r.words("_castEffects")?,
    }))
}
impl BehaviourClass for Area {
    fn state(&self) -> Box<dyn PartState> {
        Box::new(Casted::default())
    }
    fn cast_start(&self, b: &mut B, a: &AbilityRef, i: usize) {
        b.behaviour_mut::<Casted>(a, i).0 = false;
    }
    // 312D004, 312D650, 296B36C: filter the map, not the selected targets.
    fn event(&self, b: &mut B, a: &AbilityRef, i: usize, ev: Event) {
        if ev != self.start || self.once && b.behaviour::<Casted>(a, i).0 {
            return;
        }
        let Some(s) = b.ability_selector(a) else {
            return;
        };
        let Some(owner) = b.ability(a).owner.lock(b) else {
            return;
        };
        b.behaviour_mut::<Casted>(a, i).0 = true;
        for tile in b.all_tiles() {
            if b.selector_contains(&s, tile.center(), false) {
                for key in &self.effects {
                    play(b, key, owner, None, self.hold);
                }
            }
        }
    }
}

#[derive(Debug)]
pub(in crate::parts) struct HitEffect {
    pub direction: u32,
    pub keys: Vec<String>,
}
#[derive(Debug)]
pub(in crate::parts) struct MultiHit {
    pub random: bool,
    pub loop_hit: bool,
    pub groups: Vec<Vec<HitEffect>>,
}

#[derive(Debug)]
struct Mode {
    active: usize,
    hits: Vec<Vec<String>>,
    casts: Vec<(Event, Vec<String>)>,
}

// 3138590: single effect or indexed by faceDirection (27AF8E0), neither draws a direction.
fn keys(r: &mut dyn Fields) -> Result<Vec<String>> {
    let effects = r.words("_effects")?;
    match (r.whole("_directionType")?, effects.len()) {
        (0, 1) | (3, 4) => Ok(effects),
        _ => Err(r.reject(
            "_directionType",
            Abilities("require a single effect or four face directions"),
        )),
    }
}
fn common(r: &mut dyn Fields) -> Result<()> {
    event(r, "_endEvent")?;
    r.truth("_oneshot")?;
    r.ignore(Unused::Battle, &["_useFourDirectionalFace"]);
    if r.truth("_onlyOnce")? {
        return Err(r.reject("_onlyOnce", Abilities("require repeatable mode effects")));
    }
    Ok(())
}
pub(in crate::parts) fn in_mode(r: &mut Row<'_>) -> Result<Behaviour> {
    r.flags(
        Abilities,
        &[
            ("_convertCastEndToAttachFinish", 0),
            ("_recalculatePlaybackSpeed", 0),
        ],
    );
    r.ignore(Unused::Battle, &["_preDelayFactor"]);
    for key in [
        "_attachEffects",
        "_inputTargetEffects",
        "_castTargetEffects",
    ] {
        r.each(key, &mut |entry| {
            Err(entry.reject(key, Abilities("require only mode hit or cast effects")))
        })?;
    }
    let mut hits = vec![];
    r.each("_hitEffects", &mut |hit| {
        common(hit)?;
        hit.ignore(Unused::Battle, &["_useOwnerToTargetDirection"]);
        for key in ["_playIfNotInputTarget", "_playOnlyIfInputTarget"] {
            if hit.truth(key)? {
                return Err(hit.reject(key, Abilities("require effects on every hit")));
            }
        }
        hits.push(keys(hit)?);
        Ok(())
    })?;
    let mut casts = vec![];
    r.each("_castEffects", &mut |cast| {
        common(cast)?;
        if cast.real("_delayIfFirstAttack")? != 0. {
            return Err(cast.reject(
                "_delayIfFirstAttack",
                Abilities("require immediate cast effects"),
            ));
        }
        if cast.word("_hookEffectAfterFirstAttack")?.is_some() {
            return Err(cast.reject(
                "_hookEffectAfterFirstAttack",
                Abilities("require the same effect after the first attack"),
            ));
        }
        casts.push((event(cast, "_startEvent")?, keys(cast)?));
        Ok(())
    })?;
    let active = usize::try_from(r.whole("_activeMode")?)
        .map_err(|_| r.reject("_activeMode", Data("require a nonnegative mode")))?;
    Ok(Arc::new(Mode {
        active,
        hits,
        casts,
    }))
}
impl BehaviourClass for MultiHit {
    fn cast_on_target(&self, b: &mut B, a: &AbilityRef, _: usize, target: Option<InstanceId>) {
        let Some(target) = target else { return };
        if self.groups.is_empty() {
            return;
        }
        let group = if self.random {
            b.random_imp().range_int(0, self.groups.len() as i32) as usize
        } else {
            let spell = b.ability(a).cast.spells.max(0) as usize;
            if self.loop_hit {
                spell % self.groups.len()
            } else {
                spell.min(self.groups.len() - 1)
            }
        };
        let owner = b.ability_owner(a);
        let face = usize::from(parse_direction(b.unit(owner).face_to, 0.));
        for hit in self.groups.get(group).into_iter().flatten() {
            let key = match hit.direction {
                0 => hit.keys.first(),
                3 => hit.keys.get(face),
                _ => None,
            };
            if let Some(key) = key {
                play(b, key, owner, Some(target), false);
            }
        }
    }
}

impl Mode {
    // 313B0E4: currentModeIndex identifies the mode, even when two slots share it.
    fn owner(&self, b: &B, a: &AbilityRef) -> Option<(InstanceId, usize)> {
        let id = b.ability(a).owner.lock(b)?;
        let unit = b.any_unit(id)?;
        unit.combat.modes.get(unit.mode)?;
        (unit.mode_index() == self.active)
            .then(|| (id, usize::from(parse_direction(unit.face_to, 0.))))
    }
}
impl BehaviourClass for Mode {
    fn event(&self, b: &mut B, a: &AbilityRef, _: usize, ev: Event) {
        let Some((id, face)) = self.owner(b, a) else {
            return;
        };
        for (start, keys) in &self.casts {
            if ev == *start {
                play(b, keys.get(face).unwrap_or(&keys[0]), id, Some(id), false);
            }
        }
    }
    fn cast_on_target(&self, b: &mut B, a: &AbilityRef, _: usize, target: Option<InstanceId>) {
        let Some((id, face)) = self.owner(b, a) else {
            return;
        };
        if target.is_some() {
            for keys in &self.hits {
                play(b, keys.get(face).unwrap_or(&keys[0]), id, target, false);
            }
        }
    }
}
