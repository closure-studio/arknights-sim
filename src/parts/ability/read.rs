//! Reads the abilities, their behaviours and the checkers of a toggle. What only the prefab knows they ask an
//! [`AbilityRow`] for.
use super::hit::BasicAttack;
use super::listener::kingdom::Kingdom;
use super::listener::lease::Lease;
use super::listener::snow::Snow;
use super::listener::{Attach, Part, Setting};
use super::ranged::{self, Destination, Lost, MountGroup, Ranged, Shooting};
use super::{
    action, attack, aura, buff, charge, fallen, funnel, group, heal, passive, projectile_aura,
    stack, steal, stone, tile, toggle, trace, unique, wrapper,
};
use crate::engine::ability::{
    AbilityClass, Animated, BehaviourClass, BuffList, Clock, EasyToStart, Face, ResetAt,
};
use crate::engine::action::ActionList;
use crate::engine::{Fp, Validator};
use crate::entity::{
    ATTRIBUTES, AbilityEvent, AttributeRow, BuffData, COMBOS, DamageType, ELEMENTS, FLAGS,
    MountKind, ProjectileData, ProjectileEvent, SelectorId, TargetSource, TargetTiming, TriggerId,
};
use crate::parts::behaviour::{
    action as run, animation, buff as hook, counter, effect, scale, variable,
};
use crate::parts::buff::OPERATIONS;
use crate::parts::checker::{self, Blocked, Checker};
use crate::parts::target::options::{BUILDABLE, PROFESSIONS, target_options};
use crate::parts::tile::ADVANCED;
use crate::read::Rule::{self, Abilities, Data, Scope};
use crate::read::{Fields, Reader, Result, Topic, Unused, every};
use std::sync::Arc;

pub(in crate::parts) mod around;
pub(in crate::parts) mod conditional;
pub(in crate::parts) mod dsdevr_mark_tile_aura;
pub(in crate::parts) mod duo;
pub(in crate::parts) mod durbus;
pub(in crate::parts) mod emitters;
pub(in crate::parts) mod leizi2_talent;
pub(in crate::parts) mod lrwzrd;
pub(in crate::parts) mod rotating;
pub(in crate::parts) mod summon_enemy_to_tile;

pub(super) type Class = Arc<dyn AbilityClass>;
type Behaviour = Arc<dyn BehaviourClass>;
pub(crate) type ItemReader<'r> =
    &'r mut dyn FnMut(&mut dyn Fields, Option<Validator>) -> Result<()>;

/// A ranged attack that nothing casts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unfired {
    /// Other parts only borrow its selector.
    SelectorOnly,
    /// The main attack of an enemy behind a NeverTrigger.
    NeverTriggered,
}

/// A component of a unit with what lies around it in the prefab.
pub(crate) trait AbilityRow: Fields {
    /// Notes the `rule` that the field `name` breaks and reads on.
    fn check(&self, holds: bool, name: &'static str, rule: Rule);
    /// Fields that a run executes with one number only.
    fn flags(&self, topic: Topic, wants: &[(&'static str, i32)]);
    fn serialized_fp(&self, name: &'static str) -> Result<Fp>;
    fn reals(&self, name: &'static str) -> Result<Vec<f32>>;
    fn seconds(&self, name: &'static str) -> Result<Fp>;
    fn check_fp_override(&self, key: &str) -> Result<()> {
        self.check_fp_override_if(key, |_| true)
    }
    fn check_fp_override_if(&self, key: &str, used: fn(f32) -> bool) -> Result<()>;
    fn trap_owner(&self) -> Option<&crate::stage::Member>;
    fn instance(&mut self, member: &crate::stage::Member);
    fn element_break(&mut self, element: crate::entity::Element, ratio: f32) -> Result<()>;
    /// Why this attack never needs its projectile, if so.
    fn unfired(&self) -> Result<Option<Unfired>>;
    fn pull_forces(&self) -> Result<crate::engine::Forces>;
    fn animation_key(&self) -> Result<Arc<str>>;
    /// The clips it plays, each with its field, and the ones after them that need no timing.
    fn animation_keys(
        &mut self,
        keys: &[(&'static str, &Arc<str>)],
        ends: &[Arc<str>],
        timed: bool,
    );
    fn buffs(&mut self, name: &'static str) -> Result<BuffList>;
    fn extra_buffs(&mut self) -> Result<Vec<BuffList>>;
    /// The one BuffData in the field `name`, for its owner or for others.
    fn buff(&mut self, name: &'static str, own: bool) -> Result<Arc<BuffData>>;
    /// The entry `key` of buff_table.json, which the class itself asks for because of the field `name`.
    fn table_buff(&mut self, name: &'static str, key: String, own: bool) -> Result<Arc<BuffData>>;
    /// The ActionArray in the field `name`.
    fn actions(&mut self, name: &'static str) -> Result<ActionList>;
    fn validator(&self, name: &'static str) -> Result<Option<Validator>>;
    fn each_item(
        &mut self,
        name: &'static str,
        validator_field: &'static str,
        read: ItemReader<'_>,
    ) -> Result<()>;
    /// The projectile `key`, which the field `name` has.
    fn projectile(&mut self, name: &'static str, key: &str) -> Result<Arc<ProjectileData>>;
    fn trigger(&mut self, name: &'static str) -> Result<Option<TriggerId>>;
    /// A separate selector referred to by `name`, of tiles or units.
    fn selector(&mut self, name: &'static str, tiles: bool) -> Result<Option<SelectorId>>;
    fn checker(&mut self, name: &'static str) -> Result<Arc<dyn Checker>>;
    /// The key of an environment that the ability loads by itself.
    fn environment(&mut self, name: &'static str) -> Result<String>;
    fn listeners(&mut self) -> Result<Vec<Arc<dyn Part>>>;
    /// Keep a shared tile effect for playback, or clear a verified visual without a global index.
    fn shared_effect(&self, name: &str, key: &mut String) -> Result<()>;
    /// A named unit effect, including those from the limited actions index.
    fn unit_effect(&self, name: &str, key: &str) -> Result<Arc<crate::parts::effect::Index>>;
    /// Reads all fields of the component that `name` refers to.
    fn refers(&mut self, name: &'static str, read: Reader<'_>) -> Result<()>;
    /// Gives it the buffs that it has while it is attached.
    fn passive(&mut self, buffs: BuffList);
    /// Gives it the range on its object.
    fn range(&mut self) -> Result<()>;
    fn target_range(&mut self, name: &'static str) -> Result<crate::entity::RangeId>;
    fn target_ranges(&mut self, name: &'static str) -> Result<Vec<crate::entity::RangeId>>;
    /// Reads the abilities in the list `name` as its children, of which there must be some.
    fn add_children(&mut self, name: &'static str) -> Result<Vec<group::Selection>>;
    /// Host paths of the referenced counters, in event delivery order.
    fn linked_counters(&self) -> Result<Vec<i64>>;
    /// Host path of the ability that `name` refers to.
    fn ability_path(&self, name: &'static str) -> Result<Option<i64>>;
    /// The charge reactor's slot in the trait group; None for a direct charge trait.
    fn charge_slot(&mut self) -> Result<Option<usize>>;
    fn children(&self) -> usize;
    /// Seal the group's own slots before reading neighbouring behaviours.
    fn seal_group(&mut self);
    /// Which of them `name` refers to.
    fn child(&self, name: &'static str) -> Result<Option<usize>>;
    /// `_abilityLoopSettings`, if they are `used`.
    fn loops(&self, used: bool) -> Result<Vec<(i32, Validator)>>;
    /// `_conditionalActions`: what the owner has to pass, the event of the projectile and the actions of each.
    fn conditional_actions(&mut self) -> Result<Vec<(Option<Validator>, i32, ActionList)>>;
}
pub(crate) type Row<'r> = dyn AbilityRow + 'r;
pub(crate) type AbilityReader = fn(&mut Row<'_>) -> Result<Class>;

/// The skill preview uses the same registration as the ability graph.
#[derive(Clone, Copy)]
pub(crate) enum Entry {
    Plain(AbilityReader),
    Buff(AbilityReader),
    Scaled(AbilityReader, &'static str),
}
pub(crate) type BehaviourReader = fn(&mut Row<'_>) -> Result<Behaviour>;
pub(crate) type CheckerReader = fn(&mut Row<'_>) -> Result<Arc<dyn Checker>>;

pub(crate) fn mount(
    f: &(impl Fields + ?Sized),
    field: &'static str,
    number: i32,
) -> Result<MountKind> {
    let kind = u8::try_from(number).ok().filter(|kind| *kind < 30);
    let rule = Data("require a MountPointType");
    kind.map(MountKind).ok_or_else(|| f.reject(field, rule))
}

impl Row<'_> {
    fn text(&mut self, key: &'static str) -> Result<String> {
        Ok(self.word(key)?.unwrap_or_default())
    }
    fn fp_number(&mut self, key: &'static str) -> Result<f32> {
        let value = self.real(key)?;
        if !crate::parts::buff::in_range(value) {
            return Err(self.reject(key, Data("require binary32 within FP range")));
        }
        Ok(value)
    }
    fn event(&mut self, key: &'static str) -> Result<AbilityEvent> {
        AbilityEvent::ALL
            .get(self.whole(key)? as usize)
            .copied()
            .ok_or_else(|| self.reject(key, Data("require an AbilityStandard event from 0 to 8")))
    }
    fn easy(&mut self) -> Result<EasyToStart> {
        let reset = match self.whole("_resetCdStrategy")? {
            0 => ResetAt::Never,
            1 => ResetAt::Half,
            2 => ResetAt::Frame,
            3 => ResetAt::Epsilon,
            _ => {
                return Err(self.reject(
                    "_resetCdStrategy",
                    Data("require a reset strategy from 0 to 3"),
                ));
            }
        };
        Ok(EasyToStart {
            event: self.truth("_waitForAttackEvent")?,
            break_on_death: self.truth("_interuptIfTargetDead")?,
            reset,
        })
    }
    fn animated(&mut self) -> Result<Animated> {
        let base = self.easy()?;
        let source = match self.whole("_selectTargetSource")? {
            0 => TargetSource::None,
            1 => TargetSource::Owner,
            2 => TargetSource::Input,
            3 => TargetSource::Point,
            4 => TargetSource::Grid,
            _ => {
                return Err(
                    self.reject("_selectTargetSource", Data("require a source from 0 to 4"))
                );
            }
        };
        let timing = match self.whole("_selectTargetTiming")? {
            0 => TargetTiming::Start,
            1 => TargetTiming::Each,
            2 => TargetTiming::Lost,
            3 => TargetTiming::First,
            _ => {
                return Err(
                    self.reject("_selectTargetTiming", Data("require a timing from 0 to 3"))
                );
            }
        };
        let key = self.text("_cooldownKey")?;
        let clock = match self.whole("_timeMode")? {
            0 => Clock::Attack,
            1 => Clock::Animation,
            2 => Clock::Specified,
            3 => Clock::Board(key.into()),
            _ => {
                return Err(self.reject("_timeMode", Data("require a clock from 0 to 3")));
            }
        };
        let face = match (
            self.truth("_faceToTarget")?,
            self.truth("_faceToDefault")?,
            self.truth("_faceToFront")?,
            self.truth("_faceToFirstCastTarget")?,
        ) {
            (true, ..) => Face::Target,
            (_, true, ..) => Face::Default,
            (_, _, true, _) => Face::Front,
            (_, _, _, true) => Face::First,
            _ => Face::Keep,
        };
        let keys: [Arc<str>; 3] = [
            self.animation_key()?,
            self.text("_downAnimKey")?.into(),
            self.text("_upAnimKey")?.into(),
        ];
        let [key, down, up] = &keys;
        let ends = [
            self.text("_endAnimKey")?.into(),
            self.text("_downEndAnimKey")?.into(),
            self.text("_upEndAnimKey")?.into(),
        ];
        self.animation_keys(
            &[
                ("_animKey", key),
                ("_downAnimKey", down),
                ("_upAnimKey", up),
            ],
            &ends,
            base.event || matches!(clock, Clock::Animation),
        );
        Ok(Animated {
            force_face: self.truth("_forceFaceToDirection")?,
            first_down: self.truth("_checkFaceToFirstCastTargetDownAttack")?,
            base,
            source,
            timing,
            clock,
            face,
            keys,
            ends,
            period: self.real("_cooldown")?,
            delay: self.real("_preDelay")?,
            escape: self.seconds("_escapeTime")?,
            cap: self.real("_maxAnimScale")?,
            include: self.truth("_alwaysIncludeTarget")?,
            empty: self.truth("_allowNoTarget")?,
            only_last: self.truth("_onlyPlayEndAnimWhenIsLastAbility")?,
            slow: self.truth("_affectedBySlowDown")?,
            ignore_palsy: self.truth("_ignorePalsyInterrupt")?,
            buffs: self.buffs("_activeBuffs")?,
        })
    }
    fn damage(&mut self, key: &'static str) -> Result<Option<DamageType>> {
        match self.whole(key)? {
            0 => Ok(None),
            1 => Ok(Some(DamageType::Physical)),
            2 => Ok(Some(DamageType::Arts)),
            3 => Ok(Some(DamageType::Pure)),
            // 3019208 / 3035774 / 32222B8 / 273512C: still an ApplyDamage node.
            4 => Ok(Some(DamageType::Heal)),
            // 32227B8 / 2735208: HP damage that only epDamageResistance reduces.
            5 => Ok(Some(DamageType::Element)),
            _ => Err(self.reject(key, Abilities("require a DamageType"))),
        }
    }
    fn attack_type(&mut self) -> Result<u8> {
        match self.whole("_attackType")? {
            n @ (0 | 1 | 2 | 4) => Ok(n as u8),
            8 => Ok(crate::entity::ADDITION),
            _ => Err(self.reject("_attackType", Data("require a SourceAttackType"))),
        }
    }
    fn basic(&mut self) -> Result<BasicAttack> {
        self.attack(false)
    }
    fn attack(&mut self, tiles: bool) -> Result<BasicAttack> {
        let kind = self
            .damage("_damageType")?
            .ok_or_else(|| self.reject("_damageType", Abilities("require a main damage type")))?;
        self.attack_with(tiles, kind)
    }
    fn attack_with<D>(&mut self, tiles: bool, kind: D) -> Result<BasicAttack<D>> {
        let element = match self.whole("_elementDamageType")? {
            0 => None,
            n => Some(
                ELEMENTS
                    .iter()
                    .copied()
                    .find(|&e| e as i32 == n)
                    .ok_or_else(|| {
                        self.reject("_elementDamageType", Data("require an ElementType"))
                    })?,
            ),
        };
        let ratio = self.real("_epDamageRatio")?;
        if let Some(element) = element {
            self.element_break(element, ratio)?;
        }
        Ok(BasicAttack {
            base: self.animated()?,
            kind,
            extra: if tiles {
                None
            } else {
                self.damage("_extraDamageType")?
            },
            scale: Fp::from_float(self.real("_atkScale")?),
            key: self.text("_atkScaleKey")?,
            attack: self.attack_type()?,
            dynamic: self.truth("_useDynamicAttackType")?,
            deliver: !tiles && self.truth("_deliveryParaWhenReplaceActionNode")?,
            element,
            ratio,
        })
    }
    fn heal(&mut self, ranged: bool) -> Result<heal::Heal> {
        let no_node = self.truth("_hasNoActionNode")?;
        let ep = self.truth("_applyEPHeal")?;
        if ep && !no_node {
            self.check_fp_override("ep_heal_ratio")?;
        }
        Ok(heal::Heal {
            base: self.animated()?,
            hp_ratio: self.truth("_isHpRatio")?,
            continuous: self.truth("_isCont")?,
            ignore_free: self.truth("_ignoreHealFree")?,
            no_node,
            ep,
            scale_ep: self.truth("_applyHealScaleToEPHealScale")?,
            force_cached: ranged && self.truth("_useCachedAtkOnly")?,
        })
    }
    /// What only a MultiRangedAttack says of its projectiles.
    fn several(&mut self) -> Result<attack::Several> {
        let (many, one) = (
            self.truth("_useMultiAdditionalProjectiles")?,
            self.text("_additionalProjectile")?,
        );
        let (field, names) = match self.words("_additionalProjectiles")? {
            names if many && !names.is_empty() => ("_additionalProjectiles", names),
            _ if one.is_empty() => ("_additionalProjectile", Vec::new()),
            _ => ("_additionalProjectile", vec![one]),
        };
        let mut later = Vec::new();
        for name in &names {
            later.push(self.projectile(field, name)?);
        }
        let field = "_hookTheLastProjectile";
        let last = self.text(field)?;
        let last = (!last.is_empty()).then(|| self.projectile(field, &last));
        let used = self.truth("_enableMountPointGroup")?;
        let points = self.mounts("_mountPointGroup")?;
        Ok(attack::Several {
            later,
            last: last.transpose()?,
            mounts: if used { points } else { Vec::new() },
            first_places: self.truth("_castToFirstRoundTargetLocationsAtProjectileBirth")?,
        })
    }
    fn mounts(&mut self, field: &'static str) -> Result<Vec<MountKind>> {
        let points = self.numbers(field)?.into_iter();
        every(points.map(|point| mount(self, field, point)))
    }
    fn mount(&mut self) -> Result<MountKind> {
        let field = "_mountPointType";
        let number = self.whole(field)?;
        mount(self, field, number)
    }
    fn mount_group(&mut self) -> Result<Option<MountGroup>> {
        let used = self.truth("_useMountGroup")?;
        let mut group = None;
        self.below("_mountGroup", &mut |f| {
            let random = f.whole("loopType")? == 0;
            let points = f.numbers("mountPoints")?.into_iter();
            let points = every(points.map(|point| mount(f, "mountPoints", point)))?;
            group = Some(MountGroup { random, points });
            Ok(())
        })?;
        Ok(group.filter(|_| used))
    }
    fn shot(&mut self) -> Result<Arc<ProjectileData>> {
        let key = self.text("_projectileKey")?;
        self.projectile("_projectileKey", &key)
    }
    fn index(&self, field: &'static str, n: i32) -> Result<usize> {
        let index = usize::try_from(n).ok().filter(|&i| i < self.children());
        let rule = Data("require an index of a child ability");
        index.ok_or_else(|| self.reject(field, rule))
    }
    fn group_period(&mut self) -> Result<usize> {
        self.flags(Abilities, &[("_category", 4)]);
        let index = self.whole("_coolDownAbilityIndex")?;
        self.index("_coolDownAbilityIndex", index)
    }
}
fn tiles<T: AbilityClass + 'static>(r: &mut Row<'_>, force: bool, base: T) -> Result<Class> {
    r.ignore(
        Unused::Battle,
        &[
            "_startEffect",
            "_extraStartEffects",
            "_tileEffect",
            "_tileHoldEffect",
            "_finishStartEffectsOnCastOnTile",
            "_castTileEffectsOnCastStart",
            "_finishTileEffectsOnCastOnTile",
            "_finishTileEffectsOnCastEnd",
            "_finishTileStartEffectWhenCast",
            "_finishStartEffectsOnDetached",
            "_finishTileEffectsOnDetached",
        ],
    );
    Ok(Arc::new(tile::Tiles {
        base,
        face: r.truth("_faceToTile")?.then_some(force),
        include: r.truth("_alwaysIncludeInputTargetRootTile")?,
        root: r.truth("_useOwnerRootTileAsTargetSource")?,
    }))
}
fn tile_action(r: &mut Row<'_>) -> Result<tile::Action> {
    r.ignore(Unused::Native, &["_useDynamicAttackType"]);
    Ok(tile::Action {
        base: r.animated()?,
        actions: r.actions("_actions")?,
    })
}
fn attach(r: &mut Row<'_>) -> Result<Attach> {
    let base = r.animated()?;
    let mut settings = vec![];
    r.each("_effectSettings", &mut |o| {
        let setting = Setting {
            count: o.whole("castedTimeThreshold")?,
            key: o.word("effectKey")?.unwrap_or_default(),
            start: o.word("startEffectKey")?.unwrap_or_default(),
            end: o.word("endEffectKey")?.unwrap_or_default(),
        };
        o.ignore(Unused::Battle, &["audioSignal", "endAudioSignal"]);
        settings.push(setting);
        Ok(())
    })?;
    for s in &mut settings {
        for key in [&mut s.key, &mut s.start, &mut s.end] {
            if !key.is_empty() {
                r.shared_effect("_effectSettings", key)?;
            }
        }
    }
    r.ignore(
        Unused::Battle,
        &[
            "_playAudioWhenEffectChanged",
            "_audioSignal",
            "_useDynamicAttackType",
        ],
    );
    let fixed_target = r.truth("_fixCastToTarget")?;
    let fixed_direct = r.truth("_fixCastDirectly")?;
    let clear = r.truth("_fixClearOnEnd")? && (fixed_target || fixed_direct);
    Ok(Attach {
        base,
        fixed_target,
        fixed_direct,
        clear,
        settings,
        listeners: r.listeners()?,
        duration: r.real("_duration")?,
        duration_key: r.word("_durationBlackboardKey")?.unwrap_or_default(),
        guard: r.truth("_dontCreateNewEffectWhenCastedTimesSame")?,
    })
}
pub(in crate::parts) fn listen(r: &mut Row<'_>) -> Result<Class> {
    let part = attach(r)?;
    tiles(r, part.base.force_face, part)
}
pub(in crate::parts) fn kingdom(r: &mut Row<'_>) -> Result<Class> {
    let base = attach(r)?;
    let force = base.base.force_face;
    let mut effect = r.text("_zoneAnchorEffectKey")?;
    if !effect.is_empty() {
        r.shared_effect("_zoneAnchorEffectKey", &mut effect)?;
    }
    let (most, range) = (r.whole("_maxZoneCount")?, r.text("_zoneRangeId")?);
    tiles(r, force, Kingdom::new(base, most, range, effect))
}
pub(in crate::parts) fn snow(r: &mut Row<'_>) -> Result<Class> {
    let base = attach(r)?;
    // 305261C and 3053968 give the tiles that they add no timer.
    r.check(
        base.duration == 0. && base.duration_key.is_empty(),
        "_duration",
        Abilities("require tiles without a duration"),
    );
    let mut options = None;
    r.below("_tileOptions", &mut |f| {
        options = Some(crate::parts::target::tile::Options::read(f)?);
        Ok(())
    })?;
    let force = base.base.force_face;
    tiles(
        r,
        force,
        Snow::new(base, options.expect("it has been read")),
    )
}
pub(in crate::parts) fn lease(r: &mut Row<'_>) -> Result<Class> {
    let base = attach(r)?;
    let mut effect = r.text("_effectKey")?;
    if !effect.is_empty() {
        r.shared_effect("_effectKey", &mut effect)?;
        // Natively the leases and the settings each hold an effect for themselves, and two keys can become the same one.
        r.check(
            base.settings.iter().all(|setting| setting.key.is_empty()),
            "_effectKey",
            Abilities("require no effect in _effectSettings"),
        );
    }
    let part = Lease {
        effect,
        duration: r.fp_number("_leaseDuration")?,
        duration_key: r.text("_durationKey")?,
        capacity: r.whole("_capacity")?,
        capacity_key: r.text("_capacityKey")?,
        rejects: r.truth("_rejectNewWhenFull")?,
        base,
    };
    tiles(r, part.base.base.force_face, part)
}
pub(in crate::parts) fn trigger_tile(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Native, &["_useDynamicAttackType"]);
    let base = r.animated()?;
    tiles(r, base.force_face, tile::Trigger(base))
}
pub(in crate::parts) fn tile_actions(r: &mut Row<'_>) -> Result<Class> {
    let action = tile_action(r)?;
    tiles(r, action.base.force_face, action)
}
fn read_tile_projectile(r: &mut Row<'_>) -> Result<tile::Projectile> {
    let attack = r.attack(true);
    let own = Shooting {
        shot: r.shot()?,
        mount: r.mount()?,
        group: None,
        to: Destination::TargetTile,
        lost: Lost::Nowhere,
        cached: r
            .truth("_useCachedAtkOnly")?
            .then_some(r.truth("_transferSource")?),
        waits: r.truth("_waitForProjectileInvalid")?,
        keeps: false,
        tells_end: r.truth("_fireAttackFinishWhenProjectileInvalid")?,
        anim_end: Some(r.real("_minPostDelayWhenProjectileInvalid")?),
        tells_start: false,
    };
    let base = Ranged {
        base: attack?,
        own,
        kind: ranged::Plain,
    };
    Ok(tile::Projectile {
        base,
        keep: r.truth("_notClearProjectileOnCastStart")?,
        clear: r.truth("_finishProjectileWhenCastStart")?,
    })
}
pub(in crate::parts) fn tile_once(r: &mut Row<'_>) -> Result<Class> {
    // 3056AD8, 3056F2C: switching selectors is a separate direct cast.
    if r.selector("_subTileSelector", true)?.is_some() {
        return Err(r.reject(
            "_subTileSelector",
            Abilities("require no secondary direct cast"),
        ));
    }
    let projectile = read_tile_projectile(r)?;
    tiles(
        r,
        projectile.base.base.base.force_face,
        tile::Once(projectile),
    )
}

pub(in crate::parts) fn tile_projectile(r: &mut Row<'_>) -> Result<Class> {
    if r.word("_projectileKey")?.is_none() {
        let base = r.attack(true)?;
        r.ignore(
            Unused::Native,
            &[
                "_useCachedAtkOnly",
                "_mountPointType",
                "_transferSource",
                "_finishProjectileWhenCastStart",
                "_notClearProjectileOnCastStart",
                "_waitForProjectileInvalid",
                "_fireAttackFinishWhenProjectileInvalid",
                "_minPostDelayWhenProjectileInvalid",
                "_notClearProjectileOnCastStart",
            ],
        );
        return tiles(r, base.base.force_face, tile::Trigger(base.base));
    }
    let projectile = read_tile_projectile(r)?;
    tiles(r, projectile.base.base.base.force_face, projectile)
}
pub(in crate::parts) fn tile_projectiles(r: &mut Row<'_>) -> Result<Class> {
    r.flags(Abilities, &[("_splitDamage", 0)]);
    r.ignore(Unused::Battle, &["_onlyTrigAudioSignalForFirstOne"]);
    let field = "_additionalProjectiles";
    let mut shots = Vec::new();
    for key in r.words(field)? {
        shots.push(r.projectile(field, &key)?);
    }
    let base = read_tile_projectile(r)?;
    let force = base.base.base.base.force_face;
    let base = tiles(r, force, tile::Each { base, shots })?;
    let base = attack::MultiAttack {
        refresh_target: None,
        base,
        additional: r.whole("_additionalTimes")?,
        delta: r.real("_triggerDelta")?,
        events: r.truth("_waitAttackEventForAllAttacks")?,
        first_actions: false,
        first_buffs: r.truth("_onlyFeedActiveBuffToFirstOne")?,
        last_buffs: r.truth("_onlyFeedActiveBuffToLastOne")?,
        single_after_first: false,
        refresh_times: r.truth("_refreshTimesOnCastStart")?,
        refresh_check: false,
        wait_attack: r.truth("_waitForAttackEvent")?,
        min_post: Fp::from(0),
    };
    let more = [
        "_fireAttackFinishWhenCastToTileOneByOne",
        "_minPostDelayWhenCastToTileOneByOne",
    ];
    if !r.truth("_castToTileOneByOne")? {
        r.ignore(Unused::Native, &more);
        return Ok(Arc::new(base));
    }
    Ok(Arc::new(tile::OneByOne {
        base,
        tells_end: r.truth(more[0])?,
        least: r.real(more[1])?,
    }))
}
pub(in crate::parts) fn tile_projectile_actions(r: &mut Row<'_>) -> Result<Class> {
    let projectile = with_actions(r)?;
    tiles(r, projectile.base.base.base.base.force_face, projectile)
}
pub(in crate::parts) fn stone_mark(r: &mut Row<'_>) -> Result<Class> {
    let base = with_actions(r)?;
    let failed = r.actions("_actionsOnMarkFailed")?;
    tiles(
        r,
        base.base.base.base.base.force_face,
        stone::Mark { base, failed },
    )
}
pub(in crate::parts) fn stone_control(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Native, &["_useDynamicAttackType"]);
    r.add_children("_buildStoneAbility")?;
    let own = stone::Control {
        base: r.animated()?,
        env: r.environment("_envSystemId")?,
        extra: r.whole("_extraBuildCnt")?,
    };
    tiles(r, own.base.force_face, own)
}
fn with_actions(r: &mut Row<'_>) -> Result<ranged::WithActions<tile::Projectile>> {
    let base = read_tile_projectile(r)?;
    // GatherProjectiles 305725C includes the keys used by extra nodes.
    for key in r.words("_extraProjectileKeys")? {
        if !key.is_empty() {
            r.projectile("_extraProjectileKeys", &key)?;
        }
    }
    let event = projectile_event(r, "_extraActionEvent")?;
    let actions = r.actions("_extraActions")?;
    // 30571DC/218: unlike RangedAttackWithExtraActions, only replace a hit with a nonempty hit list.
    let alone = r.truth("_overwriteHitObjectActions")? && event == 0 && !actions.is_empty();
    Ok(ranged::WithActions {
        base,
        event,
        actions,
        alone,
    })
}
fn spawned_buffs(r: &mut Row<'_>) -> Result<BuffList> {
    if r.truth("_addBuffsToSpawnedToken")? {
        r.buffs("_buffsToToken")
    } else {
        r.ignore(Unused::Native, &["_buffsToToken"]);
        Ok(Arc::default())
    }
}

pub(in crate::parts) fn tile_instance(r: &mut Row<'_>) -> Result<Class> {
    let base = tile_action(r)?;
    let spawn_self = r.truth("_spawnSelf")?;
    let member = if spawn_self {
        // 3054BE8–3054C98: only Trap supplies data, and only these four fields survive.
        r.ignore(Unused::Native, &["_tokenToSpawn"]);
        r.trap_owner().map(|m| crate::stage::Member {
            character: m.character.clone(),
            level: m.level,
            skill: m.skill,
            skill_level: m.skill_level,
            card: 0,
            phase: 0,
            favor: 0,
            potential: 0,
            skin: None,
            module: None,
        })
    } else {
        crate::parts::unit::token(r, "favorBattlePhase")?
    };
    if let Some(token) = &member {
        r.instance(token);
    }
    let side = if r.truth("_specifySide")? {
        let side = crate::entity::BattleSide::from_mask(r.whole("_sideType")?);
        Some(side.ok_or_else(|| r.reject("_sideType", Data("require one SideType")))?)
    } else {
        r.ignore(Unused::Native, &["_sideType"]);
        None
    };
    let way = r.whole("_applyWay")?;
    if !(0..=3).contains(&way) {
        return Err(r.reject("_applyWay", Data("require a SourceApplyWay")));
    }
    let token = tile::Instance {
        base,
        member,
        spawn_self,
        side,
        way: way as u8,
        check: r.truth("_checkBuildableType")?,
        spawned: spawned_buffs(r)?,
        blacklist: r.words("_tileBlackList")?,
        force: r.truth("_forceSpawn")?,
        preprocess: r.truth("_spawnLikePredefine")?,
    };
    tiles(r, token.base.base.force_face, token)
}

pub(in crate::parts) fn tile_token(r: &mut Row<'_>) -> Result<Class> {
    let token = by_id(r)?;
    tiles(r, token.base.base.force_face, token)
}

pub(in crate::parts) fn charged_token(r: &mut Row<'_>) -> Result<Class> {
    let base = by_id(r)?;
    let name = r.text("_abilityName")?;
    tiles(r, base.base.base.force_face, tile::Charged { base, name })
}

fn by_id(r: &mut Row<'_>) -> Result<tile::ById> {
    let base = tile_action(r)?;
    let overlay = if r.truth("_addBuffsIfOverlay")? {
        Some(r.buffs("_buffsToExistToken")?)
    } else {
        r.ignore(Unused::Native, &["_buffsToExistToken"]);
        None
    };
    let spawned = spawned_buffs(r)?;
    let key = r
        .word("_tokenId")?
        .ok_or_else(|| r.reject("_tokenId", Data("require a linked token id")))?;
    let way = u8::try_from(r.whole("_applyWay")?)
        .map_err(|_| r.reject("_applyWay", Data("require an ApplyWay")))?;
    Ok(tile::ById {
        base,
        key,
        overlay,
        spawned,
        way,
        via_host: r.truth("_useOwnerHost")?,
        direction: r.truth("_useOwnerDirection")?,
        max: r.truth("_checkTokenMaxDeployCnt")?,
        force: r.truth("_forceSpawn")?,
        refresh: r.truth("_refreshTokenCardCooldown")?,
    })
}
pub(in crate::parts) fn divide_by_targets(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(scale::DivideByTargets {
        event: r.event("_event")?,
        key: r.text("_blackboardKey")?,
    }))
}

pub(in crate::parts) fn host_scale(_: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(scale::HostAttack::<false>))
}
pub(in crate::parts) fn host_on_cast(r: &mut Row<'_>) -> Result<Behaviour> {
    r.check_fp_override("atk_scale")?;
    Ok(Arc::new(scale::HostAttack::<true>))
}
pub(in crate::parts) fn centered(r: &mut Row<'_>) -> Result<Class> {
    let mut base = melee_attack(r)?;
    // 301ED24–301EEBC override the serialized settings.
    let animated = &mut base.base.base;
    animated.source = TargetSource::Point;
    animated.timing = TargetTiming::Each;
    animated.empty = true;
    animated.include = false;
    Ok(Arc::new(super::centered::Centered {
        base,
        validator: r.selector("_inputTargetValidator", false)?,
        fallback: r.selector("_fallbackSelector", false)?,
    }))
}
pub(in crate::parts) fn melee(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(melee_attack(r)?))
}
fn melee_attack(r: &mut Row<'_>) -> Result<attack::MeleeAttack> {
    Ok(attack::MeleeAttack {
        base: r.basic()?,
        input_first: r.truth("_alwaysPutIncludeTargetFirst")?,
    })
}
/// AphrisMeleeAttack
pub(in crate::parts) fn aphris(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_onlyTrigAudioSignalForFirstSpell"]);
    Ok(Arc::new(super::aphris::Aphris {
        base: melee_attack(r)?,
        interval: r.real("_hitInterval")?,
    }))
}
pub(in crate::parts) fn splash_melee(r: &mut Row<'_>) -> Result<Class> {
    let needs_input = r.truth("_interruptSpellIfInputTargetDead")?;
    splash(r, needs_input)
}
fn splash(r: &mut Row<'_>, needs_input: bool) -> Result<Class> {
    let key = r.text("_splashAtkScaleKey")?;
    r.check_fp_override(&key)?;
    Ok(Arc::new(attack::SplashMelee {
        base: melee_attack(r)?,
        scale: r.fp_number("_splashAtkScale")?,
        key,
        needs_input,
        main_buffs: r.buffs("_activeBuffsToMainTarget")?,
        splash_buffs: r.buffs("_activeBuffsToSplashTarget")?,
    }))
}
pub(in crate::parts) fn channeling_melee(r: &mut Row<'_>) -> Result<Class> {
    for key in ["duration", "interval", "first_trigger_interval"] {
        r.check_fp_override(key)?;
    }
    // 3019A44
    r.ignore(Unused::Battle, &["_onlyTrigAudioSignalForFirstSpell"]);
    Ok(Arc::new(attack::Channeling {
        base: melee_attack(r)?,
        delta: r.fp_number("_triggerDelta")?,
        least: r.seconds("_postDelayChecker")?,
        retimed: r.truth("_enableUpdateCooldown")?,
        own_pre: r.truth("_specifiedPredelay")?,
    }))
}
pub(in crate::parts) fn charge_group(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    Ok(Arc::new(charge::Group {
        max: r.whole("_maxChargeTimes")?,
        feed: r.truth("_feedData")?,
        attach: r.truth("_attachAndDetach")?,
    }))
}
pub(in crate::parts) fn ex_charge_group(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    Ok(Arc::new(charge::ExGroup))
}
pub(in crate::parts) fn ex_charge_reactor(r: &mut Row<'_>) -> Result<Class> {
    let key = r.text("_exProjectileKey")?;
    let extra = charge::ExtraShot {
        shot: r.projectile("_exProjectileKey", &key)?,
        points: r.mounts("_exMounts")?,
        max: r.whole("_maxExChargeTimes")?,
        check: r.validator("_targetValidator")?,
        force: r.truth("_forceExCharge")?,
        refresh: r.truth("_refreshBlackboardOnAttached")?,
    };
    Ok(Arc::new(reactor(r, Some(extra), None)?))
}
pub(in crate::parts) fn charge_reactor(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(reactor(r, None, None)?))
}
pub(in crate::parts) fn mergeable_charge(r: &mut Row<'_>) -> Result<Class> {
    let only = r.truth("_onlyAssignChargeCntToBaseAbility")?;
    let assigns = r.ability_path("_baseAbility")?.filter(|_| only);
    // 302A4AC: without a shot of its own, neither the merged shot nor its buffs are asked for.
    let (merged, buffs) = if assigns.is_some() {
        r.ignore(
            Unused::Native,
            &["_mergeProjectileKey", "_mergedActiveBuffs"],
        );
        (None, BuffList::default())
    } else {
        let key = r.text("_mergeProjectileKey")?;
        let merged = r.projectile("_mergeProjectileKey", &key)?;
        (Some(merged), r.buffs("_mergedActiveBuffs")?)
    };
    Ok(Arc::new(charge::Mergeable {
        base: reactor(r, None, merged)?,
        size: r.whole("_mergeSize")?,
        hits: r.whole("_mergedSpellHitTime")?,
        hits_key: r.text("_mergedSpellHitTimeBBKey")?,
        buffs,
        assigns,
    }))
}
fn reactor(
    r: &mut Row<'_>,
    extra: Option<charge::ExtraShot>,
    merged: Option<Arc<ProjectileData>>,
) -> Result<charge::Reactor> {
    let kind = charge::Stored {
        points: r.mounts("_mountPointForProjectiles")?,
        extra,
        merged,
    };
    Ok(charge::Reactor {
        base: shooter(r, Ok(kind))?,
        max: r.whole("_maxChargeTimes")?,
    })
}
pub(in crate::parts) fn multi_charge(r: &mut Row<'_>) -> Result<Class> {
    let base = shooter(r, Ok(charge::MainShot))?;
    let keys = [
        r.text("_chargeAnimKey")?.into(),
        r.text("_chargeDownAnimKey")?.into(),
        r.text("_chargeUpAnimKey")?.into(),
    ];
    let anim = &base.base.base;
    r.animation_keys(
        &[
            ("_chargeAnimKey", &keys[0]),
            ("_chargeDownAnimKey", &keys[1]),
            ("_chargeUpAnimKey", &keys[2]),
        ],
        &[],
        anim.base.event || matches!(anim.clock, Clock::Animation),
    );
    r.ignore(Unused::Battle, &["_dontEmitCastStartOnCharge"]);
    Ok(Arc::new(charge::Multi {
        base,
        slot: r.charge_slot()?,
        attach: r.truth("_attachAndDetach")?,
        keys,
    }))
}
pub(in crate::parts) fn cross_ranged(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(ranged::Cross {
        base: shooter(r, Ok(ranged::Plain))?,
        eight: r.truth("_useEightDirections")?,
    }))
}

pub(in crate::parts) fn ranged(r: &mut Row<'_>) -> Result<Class> {
    // 302D198: only CreateProjectile needs the key, not assignment or selector searches.
    if let Some(why) = r.unfired()? {
        let base = r.basic()?;
        let mut keys = base.base.keys.iter().chain(&base.base.ends);
        r.check(
            why == Unfired::NeverTriggered || keys.all(|key| key.is_empty()),
            "_animKey",
            Abilities("require no cast animation on a selector-only attack"),
        );
        r.flags(
            Abilities,
            &[
                ("_useCachedAtkOnly", 0),
                ("_emitToInputPosWhenTargetIsInvalid", 0),
                ("_emitToInputRootTileWhenTargetIsInvalid", 0),
            ],
        );
        r.ignore(
            Unused::Native,
            &[
                "_mountPointType",
                "_useMountGroup",
                "_mountGroup",
                "_transferSource",
                "_waitForProjectileInvalid",
                "_notClearProjectileWhenCastEnd",
                "_fireAttackFinishWhenProjectileInvalid",
                "_minPostDelayWhenProjectileInvalid",
                "_waitForAnimEndWhenProjectileInvalid",
                "_projectileDestination",
                "_extraProjectileKeys",
                "_fireCreateProjectileEvent",
            ],
        );
        return Ok(Arc::new(ranged::Unfired(base)));
    }
    if r.word("_projectileKey")?.is_none() {
        let base = r.basic()?;
        r.flags(
            Abilities,
            &[
                ("_useCachedAtkOnly", 0),
                ("_waitForProjectileInvalid", 0),
                ("_fireCreateProjectileEvent", 0),
            ],
        );
        let group = r.mount_group()?;
        r.check(
            group.is_none(),
            "_useMountGroup",
            Abilities("require no mount group without a projectile"),
        );
        r.ignore(
            Unused::Native,
            &[
                "_mountPointType",
                "_transferSource",
                "_notClearProjectileWhenCastEnd",
                "_fireAttackFinishWhenProjectileInvalid",
                "_minPostDelayWhenProjectileInvalid",
                "_waitForAnimEndWhenProjectileInvalid",
                "_projectileDestination",
                "_emitToInputPosWhenTargetIsInvalid",
                "_emitToInputRootTileWhenTargetIsInvalid",
                "_extraProjectileKeys",
            ],
        );
        return Ok(Arc::new(ranged::Keyless(base)));
    }
    shooting(r, Ok(ranged::Plain))
}
pub(in crate::parts) fn multi_salvo(r: &mut Row<'_>) -> Result<Class> {
    let attack = repeated(
        r,
        |r| {
            let base = r.several();
            let counts = r.numbers("_salvoCount")?;
            let offsets = r.reals("_targetPosOffsets")?;
            let (salvo, beside) = (r.truth("_useSalvo")?, r.truth("_useTargetPosOffset")?);
            let kind = base.map(|base| ranged::Salvo {
                base,
                counts: if salvo { counts } else { Vec::new() },
                offsets: beside.then_some(offsets),
            });
            shooting(r, kind)
        },
        true,
    )?;
    split_attack(r, attack)
}
fn several(r: &mut Row<'_>) -> Result<Class> {
    let kind = r.several();
    shooting(r, kind)
}
fn shooting<K: ranged::RangedKind>(r: &mut Row<'_>, kind: Result<K>) -> Result<Class> {
    Ok(Arc::new(shooter(r, kind)?))
}
fn shooter<K: ranged::RangedKind>(r: &mut Row<'_>, kind: Result<K>) -> Result<Ranged<K>> {
    let base = r.basic();
    shooter_with(r, kind, base)
}
fn shooter_with<K, D>(
    r: &mut Row<'_>,
    kind: Result<K>,
    base: Result<BasicAttack<D>>,
) -> Result<Ranged<K, D>> {
    // A missing projectile does not hide what else is refused.
    let shot = r.shot();
    shooter_of(r, kind, base, shot)
}
fn shooter_of<K, D>(
    r: &mut Row<'_>,
    kind: Result<K>,
    base: Result<BasicAttack<D>>,
    shot: Result<Arc<ProjectileData>>,
) -> Result<Ranged<K, D>> {
    // Only the preloading asks for them (303185C).
    r.ignore(Unused::Battle, &["_extraProjectileKeys"]);
    let to = match r.whole("_projectileDestination")? {
        0 => Destination::Target,
        1 => Destination::Input,
        2 => Destination::TargetPlace,
        3 => Destination::TargetTile,
        4 => Destination::OverTile,
        _ => {
            let rule = Data("require a ProjectileDestinationType");
            return Err(r.reject("_projectileDestination", rule));
        }
    };
    let (point, tile) = (
        r.truth("_emitToInputPosWhenTargetIsInvalid")?,
        r.truth("_emitToInputRootTileWhenTargetIsInvalid")?,
    );
    // 302DF04 asks for the tile first.
    let lost = match (tile, point) {
        (true, _) => Lost::Tile,
        (_, true) => Lost::Point,
        _ => Lost::Nowhere,
    };
    let (cached, transfers) = (r.truth("_useCachedAtkOnly")?, r.truth("_transferSource")?);
    let (at_end, least) = (
        r.truth("_waitForAnimEndWhenProjectileInvalid")?,
        r.real("_minPostDelayWhenProjectileInvalid")?,
    );
    let own = Shooting {
        shot: shot?,
        mount: r.mount()?,
        group: r.mount_group()?,
        to,
        lost,
        cached: cached.then_some(transfers),
        waits: r.truth("_waitForProjectileInvalid")?,
        keeps: r.truth("_notClearProjectileWhenCastEnd")?,
        tells_end: r.truth("_fireAttackFinishWhenProjectileInvalid")?,
        anim_end: at_end.then_some(least),
        tells_start: r.truth("_fireCreateProjectileEvent")?,
    };
    Ok(Ranged {
        base: base?,
        own,
        kind: kind?,
    })
}
fn refresh_target(r: &mut Row<'_>, splash: bool) -> Result<Option<attack::Refresh>> {
    let field = "_refreshInputTargetTrigger";
    let enabled = r.truth("_refreshInputTargetOnCheckSpell")?;
    // 301DBA0: the splash attack resets its explicit trigger even when it won't search.
    if !enabled && !splash {
        r.ignore(Unused::Native, &[field]);
        return Ok(None);
    }
    Ok(Some(attack::Refresh {
        enabled,
        trigger: r.trigger(field)?,
    }))
}
fn repeated(
    r: &mut Row<'_>,
    read: impl FnOnce(&mut Row<'_>) -> Result<Class>,
    ranged: bool,
) -> Result<attack::MultiAttack> {
    Ok(attack::MultiAttack {
        base: read(r)?,
        additional: r.whole("_additionalTimes")?,
        delta: r.real("_triggerDelta")?,
        events: r.truth("_waitAttackEventForAllAttacks")?,
        first_actions: ranged && r.truth("_onlyFeedActionsToFirstOne")?,
        first_buffs: r.truth("_onlyFeedActiveBuffToFirstOne")?,
        last_buffs: r.truth("_onlyFeedActiveBuffToLastOne")?,
        single_after_first: ranged && r.truth("_limitToOneTargetAfterFirstRound")?,
        refresh_times: r.truth("_refreshTimesOnCastStart")?,
        refresh_check: !ranged && r.truth("_refreshTimesOnCheckAnotherSpell")?,
        wait_attack: r.truth("_waitForAttackEvent")?,
        refresh_target: None,
        min_post: if ranged {
            Fp::from(0)
        } else {
            Fp::from_float(r.real("_minPostDelay")?)
        },
    })
}

pub(in crate::parts) fn active_one_of(r: &mut Row<'_>) -> Result<Class> {
    let base = read_active(r)?;
    let extra = r.extra_buffs()?;
    if extra.is_empty() {
        return Err(r.reject("_extraBuffs", Data("require a list for subsequent spells")));
    }
    Ok(Arc::new(buff::OneOf { base, extra }))
}
pub(in crate::parts) fn active(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(read_active(r)?))
}
fn read_active(r: &mut Row<'_>) -> Result<buff::ActiveBuff> {
    let buffs = r.buffs("_passiveBuffs")?;
    r.passive(buffs);
    Ok(buff::ActiveBuff {
        base: r.easy()?,
        buffs: r.buffs("_buffs")?,
        casting: r.truth("_waitForCasting")?,
        update_on_spell: r.truth("_updateLifetimeWhenSpellStart")?,
        early: r.truth("_checkBuffEarlyFinish")?,
        ignore_infinite: r.truth("_ignoreInfiniteBuffCooldown")?,
        duration: r.truth("_enableUpdateCooldown")?,
        pre: Fp::from_float(r.real("_preDelay")?),
        escape: Fp::from_float(r.real("_escapeTime")?),
    })
}
pub(in crate::parts) fn wrapper(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_wrappedAbilities")?;
    // It would replace the lifetime (306D1D0).
    r.flags(Abilities, &[("_enableUpdateCooldown", 0)]);
    let key = r.text("_durationKey")?;
    let key = if key.is_empty() { "duration" } else { &key };
    let base = r.easy()?;
    let pre = Fp::from_float(r.real("_preDelay")?);
    // Whoever waits for an attack event does not wait for this (306EE90).
    if !base.event {
        r.seconds("_preDelay")?;
    }
    Ok(Arc::new(wrapper::Wrapper {
        base,
        duration: (!r.truth("_isInfinity")?).then_some(key.into()),
        pre,
    }))
}
fn trace_offset(r: &mut Row<'_>) -> Result<(f32, f32)> {
    let mut random = (0., 0.);
    r.below("_traceRandomOffset", &mut |v| {
        random = (v.real("x")?, v.real("y")?);
        Ok(())
    })?;
    Ok(random)
}
pub(in crate::parts) fn simple_trace(r: &mut Row<'_>) -> Result<Class> {
    r.flags(Abilities, &[("_enableForceTraceTile", 0)]);
    let near = r.real("_reachedThreshold")?;
    let buffs = r.buffs("_buffsWhenReachedTarget")?;
    Ok(Arc::new(trace::SimpleTrace {
        period: Fp::from_float(r.fp_number("_searchCoolDown")?),
        targets: r.truth("_enableTraceTarget")?,
        random: trace_offset(r)?,
        forced: r.truth("_forceTraceTarget")?,
        eps: Fp::from_float(r.fp_number("_updateDistSqrEps")?),
        stops_near: r.truth("_stopAffectIfInSqrEps")?,
        nearby: r.truth("_findNearbyReachableTile")?,
        reached: r.truth("_disableWhenReached")?.then_some((near, buffs)),
        still: r.truth("_dontUpdateTargetOnTick")?,
    }))
}
pub(in crate::parts) fn priority_trace(r: &mut Row<'_>) -> Result<Class> {
    let priority = r
        .selector("_traceTargetSelectors", false)?
        .ok_or_else(|| r.reject("_traceTargetSelectors", Data("require a priority selector")))?;
    let key = r.word("_defaultCooldownKey")?.unwrap_or_default();
    r.check_fp_override("cooldown")?;
    r.check_fp_override(&key)?;
    r.ignore(Unused::Native, &["_enableForceTraceTile"]);
    Ok(Arc::new(trace::Priority {
        priority,
        fallback: r.selector("_defaultTileSelector", true)?,
        key,
        period: Fp::from_float(r.fp_number("_searchCoolDown")?),
        default_period: Fp::from_float(r.fp_number("_defaultSearchCoolDown")?),
        targets: r.truth("_enableTraceTarget")?,
        random: trace_offset(r)?,
        forced: r.truth("_forceTraceTarget")?,
        clear_target: r.truth("_removeTraceTargetWhenReached")?,
        clear_tile: r.truth("_removeTraceTileWhenReached")?,
        skip_mark: r.truth("_dontMarkReachedByInAttackRange")?,
        drop_unmatched: r.truth("_removeTraceTargetWhenUnmatched")?,
    }))
}
pub(in crate::parts) fn trace_target(r: &mut Row<'_>) -> Result<Class> {
    let prior = r.number(
        "_priorTraceHeightType",
        &[("LOWLAND", 0), ("HIGHLAND", 1), ("E_NUM", 2)],
    )?;
    Ok(Arc::new(trace::TraceTarget {
        period: Fp::from_float(r.real("_searchCoolDown")?),
        targets: r.truth("_enableTraceTarget")?,
        tiles: r.truth("_enableForceTraceTile")?,
        random: trace_offset(r)?,
        forced: r.truth("_forceTraceTarget")?,
        prior: [Some(false), Some(true), None][prior as usize],
        places: r.selector("_traceTileSelector", true)?,
        by_host: r.truth("_useHostTarget")?,
        least_target: r.real("_minTargetSeletorRange")?,
        least_tile: r.real("_minTileSeletorRange")?,
        enemies: r.truth("_traceEnemy")?,
        twice: r.truth("_updateTwiceIfTraceTargetIsNull")?,
        reached: r.buffs("_reachedBuffs")?,
    }))
}
pub(in crate::parts) fn prohibit(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    Ok(Arc::new(prohibit_tiles(r)?))
}
pub(crate) fn prohibit_tiles(r: &mut (impl Fields + ?Sized)) -> Result<passive::Prohibit> {
    let mut offsets = vec![];
    r.each("_rangeGridPositions", &mut |g| {
        offsets.push(crate::stage::GridPosition {
            row: g.whole("row")?,
            col: g.whole("col")?,
        });
        Ok(())
    })?;
    Ok(passive::Prohibit(offsets))
}
pub(in crate::parts) fn passive(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    Ok(Arc::new(passive::Passive))
}
/// Angel2CharacterMenuRelativeAbility: beside its buffs only the menu of its owner reads it.
pub(in crate::parts) fn angel2_menu(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(
        Unused::Battle,
        &[
            "_cardEffectPluginName",
            "_interval",
            "_onlyWorkWhenSelectedCharacterIsOwner",
            "_limitationBlackboardKey",
            "_cntSharedBlackboardKey",
            "_selectorAbilityNameEnemyWithin",
            "_selectorAbilityNameWithoutEnemy",
            "_selectorFallback",
            "_secondarySelectorAbilityName",
            "_excludeCardBuffKey",
        ],
    );
    passive(r)
}
pub(in crate::parts) fn auto_trigger_skill(r: &mut Row<'_>) -> Result<Class> {
    passive(r)?;
    Ok(Arc::new(passive::AutoTriggerSkill))
}
pub(in crate::parts) fn boomberang_trait(r: &mut Row<'_>) -> Result<Class> {
    passive(r)?;
    Ok(Arc::new(super::boomberang::Boomberang {
        skin: r.word("_skinKey")?.unwrap_or_default().into(),
        buffs: r.buffs("_activeBuffsWhenProjectileComeback")?, // 30BE13C
    }))
}
pub(in crate::parts) fn ulpia(r: &mut Row<'_>) -> Result<Class> {
    passive(r)?;
    Ok(Arc::new(super::ulpia::UlpiaS3(Arc::new(
        super::ulpia::Landing {
            progress: r.text("_skillProgressBBKey")?,
            col: r.text("_colBBKey")?,
            row: r.text("_rowBBKey")?,
        },
    ))))
}
pub(in crate::parts) fn boomberang_behaviour(_: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(super::boomberang::OnCast))
}
pub(in crate::parts) fn cammou(r: &mut Row<'_>) -> Result<Class> {
    let stacks = r.whole("_maxStack")?;
    trait_scales(r, stacks, funnel::Drones::Single)
}
pub(in crate::parts) fn funnel_trait(r: &mut Row<'_>) -> Result<Class> {
    let stacks = r.whole("_maxStackCnt")?;
    let multi = funnel::Drones::Multi {
        by_name: r.truth("_useFunnelSearchNameAsDataKey")?,
        volley: r.truth("_normalAttackMultiFunnelsButSingleAbility")?,
    };
    trait_scales(r, stacks, multi)
}
fn trait_scales(r: &mut Row<'_>, stacks: i32, drones: funnel::Drones) -> Result<Class> {
    passive(r)?;
    for key in ["init_atk_scale", "delta_atk_scale", "max_atk_scale"] {
        r.check_fp_override(key)?;
    }
    Ok(Arc::new(funnel::FunnelTrait {
        first: r.fp_number("_initAtkScale")?,
        delta: r.fp_number("_deltaAtkScale")?,
        most: r.fp_number("_maxAtkScale")?,
        stacks,
        drones,
    }))
}
pub(in crate::parts) fn fallen(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    let mut options = None;
    r.below("_targetOptions", &mut |f| {
        options = Some(target_options(f)?);
        Ok(())
    })?;
    Ok(Arc::new(fallen::Fallen {
        options: Arc::new(options.expect("it has been read")),
        actions: r.actions("_actions")?,
        own: r.buff("_selfBuff", true)?,
        ally: r.buff("_randomBuff", false)?,
    }))
}
pub(in crate::parts) fn carrier(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    let events = ProjectileEvent::ALL.map(|event| (event.name(), event as i32));
    let rule = Data("require projectile events from 0 to 6");
    Ok(Arc::new(passive::Carrier {
        actions: r.actions("_projectileActions")?,
        buffs: r.buffs("_projectileBuffs")?,
        ignored: r.members("_ignoredProjectileEvents", &events, rule)?,
    }))
}
fn families(r: &mut Row<'_>, name: &'static str) -> Result<u32> {
    let families = r.whole(name)? as u32;
    if families & !31 != 0 {
        return Err(r.reject(name, Data("require only ability family bits")));
    }
    Ok(families)
}
/// BrownbTalent_1
pub(in crate::parts) fn same_target_stack(r: &mut Row<'_>) -> Result<Class> {
    // 30BEB28 returns null.
    r.ignore(Unused::Native, &["_buffs"]);
    let buff = r.buff("_stackBuff", true)?;
    if buff.group().is_none() {
        let rule = Data("require a buff that others can override");
        return Err(r.reject("_stackBuff", rule));
    }
    Ok(Arc::new(stack::SameTargetStack {
        buff,
        families: families(r, "_targetFamilyMask")?,
        first_only: r.truth("_onlyApplyOnFirstSpell")?,
        not_itself: r.truth("_ignoreOwnerAsTarget")?,
    }))
}
pub(in crate::parts) fn attachment(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    let families = families(r, "_targetFamilyMask")?;
    Ok(Arc::new(passive::PassiveAttachment {
        families,
        buffs: r.buffs("_additiveActiveBuffs")?,
        key: r.text("_probKey")?,
        check: r.validator("_targetValidator")?,
    }))
}
pub(in crate::parts) fn toggle(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(switch(r)?))
}
pub(in crate::parts) fn toggle_once(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(toggle::Once(switch(r)?)))
}
pub(in crate::parts) fn toggle_group(r: &mut Row<'_>) -> Result<Class> {
    // 30A5E28 does without the only one that would give them.
    let buffs = [
        "_buffs",
        "_unmanagedBuffsWhenToggleOn",
        "_buffsWhenToggleOff",
    ];
    r.ignore(Unused::Native, &buffs);
    r.add_children("_abilities")?;
    Ok(Arc::new(toggle::Group(bare_switch(r)?)))
}
fn switch(r: &mut Row<'_>) -> Result<toggle::Toggle> {
    let buffs = r.buffs("_buffs")?;
    r.passive(buffs);
    let bare = bare_switch(r)?;
    Ok(toggle::Toggle {
        unmanaged: r.buffs("_unmanagedBuffsWhenToggleOn")?,
        off: r.buffs("_buffsWhenToggleOff")?,
        ..bare
    })
}
/// ToggleablePassiveWrapperAbility
pub(in crate::parts) fn toggle_wrapper(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_passiveAbilities")?;
    Ok(Arc::new(toggle::Wrapper(switch(r)?)))
}
/// Without any buffs.
fn bare_switch(r: &mut Row<'_>) -> Result<toggle::Toggle> {
    let checker = r.checker("_checker");
    Ok(toggle::Toggle {
        checker: checker?,
        inverse: r.truth("_isInverseToggle")?,
        off_on_detach: r.truth("_setToggleFalseOnDetached")?,
        unmanaged: Arc::default(),
        off: Arc::default(),
    })
}
fn grants(r: &mut Row<'_>) -> Result<aura::Grants> {
    let buffs = r.buffs("_passiveBuffs")?;
    r.passive(buffs);
    let own = match r.whole("_selfOption")? {
        0 => aura::SelfOption::Default,
        1 => aura::SelfOption::Include,
        2 => aura::SelfOption::Exclude,
        _ => {
            return Err(r.reject("_selfOption", Data("require default, include or exclude")));
        }
    };
    let check = r
        .validator("_targetValidator")?
        .ok_or_else(|| r.reject("_targetValidator", Data("require the aura validator")))?;
    Ok(aura::Grants {
        own,
        check,
        buffs: r.buffs("_buffs")?,
        remove: r.truth("_removeBuffWhenAbilityDetached")?,
    })
}
fn contact(r: &mut Row<'_>, real_check: bool) -> Result<aura::Aura> {
    r.range()?;
    Ok(aura::Aura {
        grants: grants(r)?,
        real_check,
        leave: r.truth("_removeBuffWhenTargetLeave")?,
        once: r.truth("_onlyAddBuffOnceForEachTarget")?,
        fake_death: r.truth("_ignoreOwnerFakeDeath")?,
    })
}
pub(in crate::parts) fn projectiles(r: &mut Row<'_>) -> Result<Class> {
    r.range()?;
    r.ignore(Unused::Battle, &["_effects"]);
    let mut check = None;
    r.refers("_projectileValidator", &mut |own| {
        let (checks, kind) = (
            own.truth("_verifyProjectileType")?,
            own.whole("_projectileType")?,
        );
        check = Some(projectile_aura::Check {
            graphic_exclude: own.truth("_graphicExclude")?,
            side: own.whole("_targetSide")? as u8,
            kind: checks.then_some(kind as u8),
            keys: own.words("_projectileKeys")?,
            own_only: own.truth("_onlySourceIsMe")?,
        });
        Ok(())
    })?;
    let check = check.expect("it has been read");
    Ok(Arc::new(projectile_aura::ProjectileAura(check)))
}
/// The period of `_forceTick`, if it has one.
fn forced(r: &mut Row<'_>) -> Result<Option<Fp>> {
    let period = Fp::from_float(r.real("_interval")?);
    let ticks = r.truth("_forceTick")? && period.above(Fp::from(0));
    Ok(ticks.then_some(period))
}
/// CharacterNonPhysicsAuraAbility
pub(in crate::parts) fn non_physics(r: &mut Row<'_>) -> Result<Class> {
    let owned = r.truth("_useOwnerAttackRange")?;
    r.check(
        owned,
        "_useOwnerAttackRange",
        Abilities("require the attack range of the owner"),
    );
    Ok(Arc::new(aura::non_physics::NonPhysics {
        grants: grants(r)?,
        interval: forced(r)?,
        listen_reborn: r.truth("_listenUnitRebornEvent")?,
        remove_first: r.truth("_tryRemoveBuffFirstWhenReborn")?,
        durable: r.truth("_useDurableRallyPointLikeSwitch")?,
        by_key: r.truth("_forceRemoveAllBuffsByKey")?,
        include_reborn: r.truth("_removeBuffIncludeReborning")?,
        exclude_reborn: r.truth("_excludeReborningEntity")?,
    }))
}
pub(in crate::parts) fn global(r: &mut Row<'_>) -> Result<Class> {
    let interval = forced(r)?;
    r.ignore(Unused::Battle, &["_onlyDetectCurrentMapLayer"]);
    Ok(Arc::new(aura::GlobalAura {
        grants: grants(r)?,
        interval,
        only_initial: r.truth("_onlyDetactTargetWhenStarted")?,
        listen_reborn: r.truth("_listenUnitRebornEvent")?,
        remove_first: r.truth("_tryRemoveBuffFirstWhenReborn")?,
        durable: r.truth("_useDurableRallyPointLikeSwitch")?,
        disappear: r.truth("_clearBuffsWhenDisappear")?,
        by_key: r.truth("_forceRemoveAllBuffsByKey")?,
        include_reborn: r.truth("_removeBuffIncludeReborning")?,
        exclude_reborn: r.truth("_excludeReborningEntity")?,
    }))
}

fn group<G: group::Plan>(
    plan: G,
    clear: bool,
    interrupt: bool,
    escape: bool,
    r: &mut Row<'_>,
) -> Result<Class> {
    let speed = match r.whole("_timeMode")? {
        0 => true,
        1..=3 => false,
        _ => return Err(r.reject("_timeMode", Data("require a clock from 0 to 3"))),
    };
    r.seal_group();
    Ok(Arc::new(group::Group {
        plan: Arc::new(plan),
        speed,
        after_attach: r.truth("_updateCooldownAfterSubAbilitiesAttached")?,
        clear,
        interrupt,
        escape,
    }))
}
pub(in crate::parts) fn parallel(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    let main = r.child("_mainAbility")?;
    group(
        group::Parallel {
            check_children: r.truth("_alsoCheckChildrenAffecting")?,
            finish_all: r.truth("_finishAllAbilitiesIfOneFinish")?,
            main,
        },
        true,
        r.truth("_alsoInterruptSubAbilities")?,
        r.truth("_useEscaptime")?,
        r,
    )
}
pub(in crate::parts) fn sequence(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    // 3069578 tests membership of the current child, not a subscript from the list.
    let interruptible = r
        .numbers("_interruptableSubAbilityIndice")?
        .into_iter()
        .filter_map(|n| usize::try_from(n).ok())
        .filter(|&i| i < r.children())
        .collect();
    let enabled = r.truth("_enableLoop")?;
    let loops = r.loops(enabled)?.into_iter();
    let loops = every(loops.map(|(n, check)| Ok((r.index("loopIndex", n)?, check))))?;
    group(
        group::Sequence {
            skip_repeated_data: r.truth("_setDataExceptRedundance")?,
            stop_if_idle: r.truth("_stopMoveNextWhenNotCasting")?,
            longest: r.truth("_useLongestAbilityCooldown")?,
            always_next: r.truth("_alwaysNext")?,
            skip_failed: r.truth("_forceNextIfCastFail")?,
            check: r.truth("_checkCanUseSubAbility")?,
            fire: r.truth("_fireCastStartEventWhenCast")?,
            stop: r.truth("_alsoStopSubAbilityAffect")?,
            reset: r.truth("_alsoResetSubAbilityCooldown")?,
            interruptible,
            stop_on_death: r.truth("_interruptIfTargetDead")?,
            at_point: r.truth("_castToInputPosIfTargetInvalid")?,
            loops,
        },
        true,
        r.truth("_alsoInterruptCurrentSubAbility")?,
        false,
        r,
    )
}
pub(in crate::parts) fn first_succeed(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    group(
        group::FirstSucceed {
            index: r.group_period()?,
            follow: r.truth("_fixAffectingAbilityParam")?,
        },
        r.truth("_clearInternalCooldownWhenFinish")?,
        r.truth("_alsoInterruptCurrentSubAbility")?,
        r.truth("_useEscaptime")?,
        r,
    )
}
pub(in crate::parts) fn burst(r: &mut Row<'_>) -> Result<Class> {
    selection(r, true)
}
pub(in crate::parts) fn selectable(r: &mut Row<'_>) -> Result<Class> {
    selection(r, false)
}
fn selection(r: &mut Row<'_>, burst: bool) -> Result<Class> {
    let slots = r.add_children("_abilityConfigs")?;
    let escape = r.truth("_useSubAbilityEscapeTime")?;
    let index = r.whole("_escapeTimeAbilityIndex")?;
    let escape_index = if !escape || index == -1 {
        None
    } else {
        Some(r.index("_escapeTimeAbilityIndex", index)?)
    };
    group(
        group::Selectable {
            slots,
            index: r.group_period()?,
            burst: if burst {
                Some((
                    r.add_children("_burstAttack")?.pop().unwrap(),
                    r.buffs("_buffBeforeBurstAttackToOwner")?,
                ))
            } else {
                None
            },
            sequential: r.truth("_selectAbilitySequentially")?,
            first_changed: r.truth("_firstAttackIfAbilityChanged")?,
            follow: r.truth("_updateCooldownBySubAbilityCooldownDuringCasting")?,
            reset: r.truth("_resetSubAbilities")?,
            reset_cd: r.truth("_resetSubAbilityCooldown")?,
            extend: r.truth("_updateSubAbilitiesWhenExtendUpdated")?,
            check_always: r.truth("_checkIAlwaysTriggerBySubAbility")?,
            sub_precast: r.truth("_useCurAbCheckAtPreCastPhase")?,
            current_only: r.truth("_finishByCbOnlyFromSubAbility")?,
            escape_index,
        },
        r.truth("_clearInternalCooldownWhenFinish")?,
        true,
        escape,
        r,
    )
}
pub(in crate::parts) fn random(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_abilities")?;
    let weighted = r.truth("_isConfigurableProb")?;
    let all = r.truth("_selectAllAtLeastOnce")?;
    let different = r.truth("_diffFromLastOneIfNotFirst")?;
    let keys = r.words("_probKeyList")?;
    let draw = match r.whole("_selectMethod")? {
        1 => group::Draw::Loop,
        0 if weighted => {
            if keys.len() != r.children() {
                return Err(r.reject("_probKeyList", Data("require one weight key per child")));
            }
            group::Draw::Weighted(keys)
        }
        0 if all => group::Draw::All,
        0 if different => group::Draw::Different,
        0 => group::Draw::Uniform,
        _ => return Err(r.reject("_selectMethod", Data("require random or loop"))),
    };
    group(
        group::Random {
            index: r.group_period()?,
            draw,
        },
        r.truth("_clearInternalCooldownWhenFinish")?,
        r.truth("_alsoInterruptCurrentSubAbility")?,
        false,
        r,
    )
}

pub(in crate::parts) fn owner_buffs(r: &mut Row<'_>) -> Result<Behaviour> {
    let maximum = r.whole("_maxTarget")?;
    let load = r.truth("_loadMaxTargetFromBlackboard")?;
    let condition = match r.whole("_extraCondition")? {
        0 => hook::Condition::Always,
        1 => hook::Condition::Fewer { maximum, load },
        2 => hook::Condition::Absent,
        _ => {
            return Err(r.reject(
                "_extraCondition",
                Data("require none, fewer targets or no override"),
            ));
        }
    };
    Ok(Arc::new(hook::BuffToOwner {
        condition,
        when: r.event("_extraConditionTiming")?,
        event: r.event("_runActionOnEvent")?,
        once: r.truth("_onlyRunOnce")?,
        buffs: r.buffs("_buffs")?,
    }))
}
pub(in crate::parts) fn discard_remaining(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(counter::DiscardRemaining {
        event: r.event("_discardEvent")?,
        counters: r.linked_counters()?,
    }))
}
pub(in crate::parts) fn behaviour_link(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(counter::Link {
        counters: r.linked_counters()?,
        only: None,
    }))
}
pub(in crate::parts) fn event_link(r: &mut Row<'_>) -> Result<Behaviour> {
    let key = "_eventToLink";
    let events = r.numbers(key)?.into_iter().map(|n| {
        let event = AbilityEvent::ALL.get(n as usize).copied();
        event.ok_or_else(|| r.reject(key, Data("require AbilityStandard events from 0 to 8")))
    });
    let only = Some(events.collect::<Result<_>>()?);
    Ok(Arc::new(counter::Link {
        counters: r.linked_counters()?,
        only,
    }))
}
pub(in crate::parts) fn pulls_cast(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(crate::parts::projectile::pull::PullsCast {
        offset: r.real("_pullSourceOffset")?,
        duration: r.fp_number("_pullDuration")?,
        key: r.word("_forceKey")?.unwrap_or_default().into(),
        forces: r.pull_forces()?,
    }))
}
pub(in crate::parts) fn counter(r: &mut Row<'_>) -> Result<Behaviour> {
    // 311FCDC, 311FCE8.
    let key = if r.truth("_persistRemainingCountToSharedBlackboard")? {
        r.word("_remainingCountSharedBBKey")?
    } else {
        r.ignore(Unused::Native, &["_remainingCountSharedBBKey"]);
        None
    };
    let base = event_counter(r)?;
    Ok(match key.filter(|key| !key.is_empty()) {
        Some(key) => Arc::new(counter::SharedCounter {
            base,
            key: key.into(),
        }),
        None => Arc::new(base),
    })
}
/// The classes that this one is the base of do not persist their count in any record.
fn keeps_no_count(r: &mut Row<'_>) {
    r.flags(
        Abilities,
        &[("_persistRemainingCountToSharedBlackboard", 0)],
    );
    r.ignore(Unused::Native, &["_remainingCountSharedBBKey"]);
}
pub(in crate::parts) fn buff_counter(r: &mut Row<'_>) -> Result<Behaviour> {
    keeps_no_count(r);
    Ok(Arc::new(counter::BuffCounter {
        base: event_counter(r)?,
        buffs: r.buffs("_buffs")?,
        only_counted: r.truth("_notTriggerWhenNotCount")?,
    }))
}
pub(in crate::parts) fn charge_counter(r: &mut Row<'_>) -> Result<Behaviour> {
    keeps_no_count(r);
    Ok(Arc::new(counter::ChargeCounter(event_counter(r)?)))
}
pub(in crate::parts) fn charge_listener(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(hook::ChargeTimes {
        compare: crate::parts::target::Comparison::read(r, "_condType")?,
        key: r.text("_chargeTimeBlackboardKey")?,
        least: r.whole("_chargeTimeThreshold")?,
        buffs: r.buffs("_chargedBuffs")?,
    }))
}
fn event_counter(r: &mut Row<'_>) -> Result<counter::EventCounter> {
    Ok(counter::EventCounter {
        event: r.event("_countEvent")?,
        alternate: r.truth("_useAnotherBBKey")?,
        maximum: r.whole("_triggerTimeCount")?,
        cost: r.whole("_expendPerTrigger")?,
        repeat: r.truth("_ignoreTriggerOnce")?,
        after_end: r.truth("_resetAfterEnd")?,
        immediate: r.truth("_resetImmediatelyWhenProgressEnd")?,
        attack_finish: r.truth("_resetWhenAttackFinished")?,
        wait_period: r.truth("_forceAbilityWaitForPeriodWhenFinalCastEnd")?,
        recover_limit: r
            .truth("_overrideRecoverCountLimit")?
            .then_some(r.whole("_recoverCountLimit")?),
    })
}
pub(in crate::parts) fn uber_animation(r: &mut Row<'_>) -> Result<Behaviour> {
    // 3136D20, 31377A8: the inherited options drive effects, not animation selection.
    r.ignore(
        Unused::Battle,
        &[
            "_hitEffects",
            "_castEffects",
            "_attachEffects",
            "_inputTargetEffects",
            "_castTargetEffects",
            "_preDelayFactor",
        ],
    );
    r.flags(
        Abilities,
        &[
            ("_convertCastEndToAttachFinish", 0),
            ("_recalculatePlaybackSpeed", 0),
        ],
    );
    let source = r.text("_sourceAnimKey")?;
    let mut clips: Vec<Arc<str>> = Vec::new();
    r.each("_replaceGroup", &mut |pair| {
        pair.ignore(Unused::Battle, &["effectOptions", "hitEffectOptions"]);
        clips.push(pair.word("anim")?.unwrap_or_default().into());
        Ok(())
    })?;
    let random = if source.is_empty() || clips.is_empty() {
        r.ignore(Unused::Native, &["_loopType"]);
        false
    } else {
        let keys: Vec<_> = clips
            .iter()
            .map(|key| ("_replaceGroup.anim", key))
            .collect();
        r.animation_keys(&keys, &[], true);
        match r.whole("_loopType")? {
            0 => false,
            1 => true,
            _ => return Err(r.reject("_loopType", Data("require LOOP or RANDOM"))),
        }
    };
    Ok(Arc::new(animation::UberAnimation {
        source,
        random,
        clips,
    }))
}

fn bundle(r: &mut Row<'_>, key: &'static str, middle: &'static str) -> Result<[Arc<str>; 3]> {
    let mut names = Vec::new();
    r.below(key, &mut |f| {
        for field in ["beginAnim", middle, "endAnim"] {
            names.push(f.word(field)?.unwrap_or_default().into());
        }
        Ok(())
    })?;
    Ok(names.try_into().expect("one for each of the three"))
}
pub(in crate::parts) fn oneshot(r: &mut Row<'_>) -> Result<Behaviour> {
    let slow_playing = r.truth("_fixAnimWhenCooldownSlow")?;
    let default: [Arc<str>; 3] = [
        r.text("_beginAnim")?.into(),
        r.text("_oneshotAnim")?.into(),
        r.text("_endAnim")?.into(),
    ];
    let down = bundle(r, "_down", "oneshotAnim")?;
    let down = r.truth("_overrideDownAnimation")?.then_some(down);
    let [begin, middle, end] = &default;
    let mut keys = vec![
        ("_beginAnim", begin),
        ("_oneshotAnim", middle),
        ("_endAnim", end),
    ];
    if let Some([begin, middle, end]) = &down {
        keys.extend([
            ("_down.beginAnim", begin),
            ("_down.oneshotAnim", middle),
            ("_down.endAnim", end),
        ]);
    }
    r.animation_keys(&keys, &[], true);
    let (least, most) = (r.real("_minAnimScale")?, r.real("_maxAnimScale")?);
    let rule = Data("require a scale other than zero");
    r.check(most != 0., "_maxAnimScale", rule);
    Ok(Arc::new(animation::Oneshot {
        slow_playing,
        default,
        down,
        face: r.truth("_faceToTarget")?,
        least,
        most,
        first_only: r.truth("_onlyPlayBeginAnimWhenFirstAttack")?,
    }))
}
/// CycleThreePartAnimation: one ThreePartOneshotAnimation after the other, which always has all of its parts.
pub(in crate::parts) fn cycle(r: &mut Row<'_>) -> Result<Behaviour> {
    let slow_playing = r.truth("_fixAnimWhenCooldownSlow")?;
    let face = r.truth("_faceToTarget")?;
    let (least, most) = (r.real("_minAnimScale")?, r.real("_maxAnimScale")?);
    let rule = Data("require a scale other than zero");
    r.check(most != 0., "_maxAnimScale", rule);
    let mut groups = Vec::new();
    r.each("_animGroups", &mut |f| {
        let mut bundle = |name| {
            let mut keys = Vec::<Arc<str>>::new();
            f.below(name, &mut |f| {
                for part in ["beginAnim", "attackAnim", "endAnim"] {
                    keys.push(f.word(part)?.unwrap_or_default().into());
                }
                Ok(())
            })?;
            Ok(keys.try_into().expect("one for each of the three"))
        };
        let (default, down): ([Arc<str>; 3], _) = (bundle("normal")?, bundle("down")?);
        groups.push(animation::Oneshot {
            default,
            down: f.truth("_overrideDownAnimation")?.then_some(down),
            face,
            least,
            most,
            first_only: false,
            slow_playing,
        });
        Ok(())
    })?;
    if groups.is_empty() {
        return Err(r.reject("_animGroups", Data("require an animation group")));
    }
    let keys: Vec<_> = groups.iter().flat_map(|group| group.keys_of()).collect();
    let keys: Vec<_> = keys.iter().map(|key| ("_animGroups", key)).collect();
    r.animation_keys(&keys, &[], true);
    Ok(Arc::new(animation::Cycle(groups)))
}
pub(in crate::parts) fn channeling(r: &mut Row<'_>) -> Result<Behaviour> {
    let [default, down, up] = ["_default", "_down", "_up"].map(|key| bundle(r, key, "loopAnim"));
    let (default, down, up) = (default?, down?, up?);
    let early = r.truth("_earlyFinishEndIdleAnimation")?;
    let class = animation::Channeling {
        default,
        down: r.truth("_overrideDownAnimation")?.then_some(down),
        up: r.truth("_overrideUpAnimation")?.then_some(up),
        front: r.truth("_faceToFront")?,
        face_default: r.truth("_faceToDefault")?,
        wait_finish: r.truth("_waitForAttachFinishEvent")?,
        attack_finish: r.truth("_fireAttackFinishEvent")?,
        finish_delay: r
            .truth("_delayToFireAttackSkillEvent")?
            .then_some(r.real("_delaySecond")?),
        anim_end: r.truth("_fireAnimEndEvent")?,
        skip_on_recovery: r.truth("_dontPlayBeginAnimFromInterrupted")?,
        first_only: r.truth("_onlyPlayBeginAnimWhenFirstAttack")?,
        end_delay: r
            .truth("_delayToAnimateEndAnimation")?
            .then_some(r.real("_delayToAnimateEndAnimationTime")?),
        idle: r.truth("_playIdleAnimInTheEnd")?,
    };
    Ok(if early {
        Arc::new(animation::EarlyIdle(class))
    } else {
        Arc::new(class)
    })
}

pub(in crate::parts) fn collider_controller(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_playCustomTriggerAudioEvent"]);
    r.add_children("_abilitiesToRefresh")?;
    Ok(Arc::new(action::ColliderController))
}
/// 30E8B08/70, 30E9090–30E9510: only writes end-of-battle statistics.
pub(in crate::parts) fn creep_log(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_tileMode"]);
    Ok(Arc::new(passive::Passive))
}
pub(in crate::parts) fn empty(_: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::EmptyAbility(false)))
}
pub(in crate::parts) fn stand(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(super::stand::Stand(r.truth("_isHost")?)))
}
pub(in crate::parts) fn dummy_range(_: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::DummyRange))
}
pub(in crate::parts) fn energy(r: &mut Row<'_>) -> Result<Class> {
    let over = r.truth("_overEnergied")?;
    let name = r.text("_castAbility")?;
    Ok(Arc::new(super::energy::Energy {
        buff: r.buff("_buff", true)?,
        cast: over.then_some(name),
    }))
}
pub(in crate::parts) fn empty_active(_: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::EmptyAbility(true)))
}
/// The names of its boards and buffs are constants that 3101290 chooses by the attribute.
pub(in crate::parts) fn steal(r: &mut Row<'_>) -> Result<Class> {
    let row = attribute(r)?;
    use crate::entity::Attribute::{Atk, AttackSpeed, Def, MaxHp};
    if !matches!(row.attribute, MaxHp | Atk | Def | AttackSpeed) {
        let rule = Data("require MAX_HP, ATK, DEF or ATTACK_SPEED");
        return Err(r.reject("_attributeType", rule));
    }
    let operations = OPERATIONS.iter().zip(0..);
    let operations: Vec<_> = operations.map(|(row, number)| (row.0, number)).collect();
    let rule = Data("require a FormulaItemType");
    let operation = r.member("_formulaType", &operations, rule)?;
    let key = row.name;
    let buffs = r.buffs("_passiveBuffs")?;
    r.passive(buffs);
    let (once, most, scale) = (
        r.text("_stealOnceBBKey")?,
        r.text("_stealMaxBBKey")?,
        r.text("_stealMaxScaleBBKey")?,
    );
    for key in [&once, &most, &scale] {
        if !key.is_empty() {
            r.check_fp_override(key)?;
        }
    }
    let [taken, held] = steal::buffs(key);
    let taken = r.table_buff("_attributeType", taken, false)?;
    let held = r.table_buff("_attributeType", held, true)?;
    Ok(Arc::new(steal::Steal(Arc::new(steal::Rule {
        attribute: row.attribute,
        operation: OPERATIONS[operation as usize].1,
        key,
        once,
        most: if scale.is_empty() {
            steal::Most::Fixed(most)
        } else {
            steal::Most::Scaled(scale)
        },
        ends_with_owner: r.truth("_finishTargetBuffWhenInvalid")?,
        gives_back: r.truth("_finishOwnerBuffWhenTargetInvalid")?,
        leaves_one: r.truth("_keepTargetAttributeAtLeastOneAfterSteal")?,
        refreshes: r.truth("_refreshStealValuesBeforeCast")?,
        taken,
        held,
    }))))
}
pub(in crate::parts) fn empty_animated(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(r.animated()?))
}
pub(in crate::parts) fn reload_animated(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(super::reload::ReloadAnimated {
        base: r.animated()?,
    }))
}
pub(in crate::parts) fn multi_melee(r: &mut Row<'_>) -> Result<Class> {
    let attack = attack::MultiAttack {
        refresh_target: refresh_target(r, false)?,
        ..repeated(r, melee, false)?
    };
    split_attack(r, attack)
}
fn split_attack(r: &mut Row<'_>, attack: attack::MultiAttack) -> Result<Class> {
    if !r.truth("_splitDamage")? {
        return Ok(Arc::new(attack));
    }
    r.check(
        (0..i32::MAX).contains(&attack.additional),
        "_additionalTimes",
        Data("require a positive representable split count"),
    );
    r.flags(Abilities, &[("_allowNoTarget", 0)]);
    let source = r.whole("_selectTargetSource")?;
    r.check(
        source != 0,
        "_selectTargetSource",
        Abilities("require a target for split damage"),
    );
    Ok(Arc::new(attack::SplitAttack(attack)))
}
pub(in crate::parts) fn multi_splash(r: &mut Row<'_>) -> Result<Class> {
    r.flags(Abilities, &[("_splitDamage", 0)]);
    Ok(Arc::new(attack::MultiSplash {
        base: repeated(r, |r| splash(r, false), false)?,
        refresh_target: refresh_target(r, true)?,
    }))
}
pub(in crate::parts) fn no_target(r: &mut Row<'_>) -> Result<Class> {
    fn volley(r: &mut Row<'_>) -> Result<Class> {
        // DirectionAngle 3033DDC–3033E44, in SharedConsts.Direction order.
        let direction = r.whole("_mainDirction")?;
        let Some(&angle) = [90., -180., -90., 0.].get(direction as usize) else {
            return Err(r.reject("_mainDirction", Abilities("require a cardinal direction")));
        };
        let kind = r.several();
        let base = shooter(r, kind)?;
        for shot in std::iter::once(&base.own.shot)
            .chain(&base.kind.later)
            .chain(&base.kind.last)
        {
            r.check(
                shot.parts
                    .iter()
                    .any(|(name, _)| *name == "SectorFarthestPointMovement"),
                "_projectileKey",
                Abilities("require a movement that consumes the projectile root rotation"),
            );
        }
        Ok(Arc::new(ranged::NoTarget {
            base,
            angle,
            from_board: r.truth("_loadFromBlackboard")?,
            sector: r.truth("_isSectorProjectileMovement")?,
            count: r.whole("_projectileNum")?,
            start: r.real("_startRotateAngleZ")?,
            end: r.real("_endRotateAngleZ")?,
            spacing: r.real("_perOffset")?,
        }))
    }
    r.flags(Abilities, &[("_splitDamage", 0)]);
    Ok(Arc::new(repeated(r, volley, true)?))
}
pub(in crate::parts) fn multi_ranged(r: &mut Row<'_>) -> Result<Class> {
    let attack = repeated(r, several, true)?;
    split_attack(r, attack)
}
pub(in crate::parts) fn multi_ranged_reset(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(attack::ResetSpells(multi_ranged(r)?)))
}
pub(in crate::parts) fn fuze_s2_ranged(r: &mut Row<'_>) -> Result<Class> {
    let offset = r.real("_offset")?;
    let begin_offset = r.real("_beginOffset")?;
    // 3028260: CreateEffect at the fixed launch point.
    visual_marker(r, "_effectKey")?;
    let mut saved = None;
    let attack = repeated(
        r,
        |r| {
            let kind = r.several();
            let ranged = shooter(r, kind)?;
            saved = Some((ranged.own.clone(), ranged.kind.clone()));
            Ok(Arc::new(ranged))
        },
        true,
    )?;
    // 3028988, 3028038: the native array has five entries, not a repeating final point.
    r.check(
        (0..5).contains(&attack.additional),
        "_additionalTimes",
        Data("require at most five projectile targets"),
    );
    let (own, kind) = saved.expect("repeated builds base");
    let base = split_attack(r, attack)?;
    Ok(Arc::new(ranged::FuzeSkill2 {
        base,
        own,
        kind,
        offset,
        begin_offset,
    }))
}
pub(in crate::parts) fn heals(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(r.heal(false)?))
}
pub(in crate::parts) fn multi_melee_heal(r: &mut Row<'_>) -> Result<Class> {
    let additional = r.whole("_additionalTimes")?;
    r.check(
        additional < i32::MAX,
        "_additionalTimes",
        Data("require a representable spell count"),
    );
    Ok(Arc::new(heal::MultiMeleeHeal {
        base: r.heal(false)?,
        additional,
        delta: r.fp_number("_triggerDelta")?,
    }))
}
fn read_ranged_heal(r: &mut Row<'_>) -> Result<heal::RangedHeal> {
    Ok(heal::RangedHeal {
        base: r.heal(true)?,
        shot: r.shot()?,
        mount: r.mount()?,
    })
}
pub(in crate::parts) fn ranged_heal(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(read_ranged_heal(r)?))
}
pub(in crate::parts) fn continuous_heal(r: &mut Row<'_>) -> Result<Class> {
    let base = read_ranged_heal(r)?;
    if base.base.no_node {
        return Err(r.reject(
            "_hasNoActionNode",
            Abilities("require a heal node to scale"),
        ));
    }
    r.check_fp_override("heal_continuously_scale")?;
    let key = r.text("_secondProjectileKey")?;
    Ok(Arc::new(heal::Continuous {
        base,
        scale: r.fp_number("_continuousHealScale")?,
        scale_ep: r.truth("_applyScaleForEPHeal")?,
        second: r.projectile("_secondProjectileKey", &key)?,
    }))
}
pub(in crate::parts) fn to_owner(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::ToOwner {
        base: r.animated()?,
        actions: r.actions("_actions")?,
    }))
}
pub(in crate::parts) fn to_target(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::ToTarget {
        base: r.animated()?,
        actions: r.actions("_actions")?,
        attack: r.attack_type()?,
        dynamic: r.truth("_useDynamicAttackType")?,
    }))
}
pub(in crate::parts) fn taken_damage(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(passive::TakenDamage {
        actions: r.actions("_actions")?,
        buffs: r.buffs("_buffs")?,
        include_self: r.truth("_alwaysIncludeSelf")?,
    }))
}
pub(in crate::parts) fn contacts(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(contact(r, false)?))
}
pub(in crate::parts) fn real_check(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(contact(r, true)?))
}
pub(in crate::parts) fn hosted_aura(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(aura::Hosted(contact(r, false)?)))
}
fn shown_effects(r: &mut Row<'_>, fields: &[&'static str]) -> Result<()> {
    for &field in fields {
        if let Some(key) = r.word(field)? {
            if !r.unit_effect(field, &key)?.visual_on_any_unit(&key) {
                return Err(r.reject(field, Abilities("require a visual-only effect")));
            }
        }
    }
    Ok(())
}
/// CharacterSharedTileAuraAbility, whose effects on its tiles (307AB28) draw nothing themselves.
pub(in crate::parts) fn shared_tiles(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_effectInterval"]);
    shown_effects(r, &["_tileEffectKey"])?;
    let shows = r.truth("_showEffectWhenAttach")? && r.word("_tileEffectKey")?.is_some();
    Ok(Arc::new(aura::tiles::Shared {
        aura: contact(r, false)?,
        shows,
    }))
}
/// FoamSpreadAuraAbility, whose effects on its tiles (307BAE4) draw nothing.
pub(in crate::parts) fn foam(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(
        Unused::Battle,
        &["_tileAttachAudioSignal", "_tileEffectsPerTick"],
    );
    let field = "_excludeUnbuildableTilesExceptOwner";
    if r.truth(field)? {
        // VerifyTarget 307C544 would ask for the tile of each target too.
        return Err(r.reject(field, Abilities("require a foam on every tile")));
    }
    shown_effects(
        r,
        &[
            "_tileLoopEffectKey",
            "_tileStartEffectKey",
            "_tileEndEffectKey",
        ],
    )?;
    Ok(Arc::new(aura::tiles::Foam(contact(r, true)?)))
}
pub(in crate::parts) fn random_aura(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(aura::Random {
        aura: contact(r, false)?,
        most: r.whole("_maxNum")?,
    }))
}
pub(in crate::parts) fn eliminate(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(projectile_aura::Eliminate(r.animated()?)))
}
pub(in crate::parts) fn projectile_aura_buff(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(projectile_aura::AuraBuff(r.buffs("_buffs")?)))
}
pub(in crate::parts) fn move_scale(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(projectile_aura::MoveScale(r.real("_moveScale")?)))
}
pub(in crate::parts) fn prob_eliminate(r: &mut Row<'_>) -> Result<Behaviour> {
    let shown = ["_effectOnEliminatePos", "_audioSignalWhenEliminate"];
    r.ignore(Unused::Battle, &shown);
    let on_enter = r.truth("_eliminateOnEnter")?;
    Ok(Arc::new(projectile_aura::ProbEliminate { on_enter }))
}
pub(in crate::parts) fn exit_eliminate(r: &mut Row<'_>) -> Result<Behaviour> {
    let keeps_tracing = r.truth("_keepAliveIfContainsTraceTarget")?;
    Ok(Arc::new(projectile_aura::ExitEliminate { keeps_tracing }))
}
pub(in crate::parts) fn no_pre(r: &mut Row<'_>) -> Result<Behaviour> {
    let cap = r.real("_maxAnimScale")?;
    r.check(
        cap.is_finite() && cap > 0.,
        "_maxAnimScale",
        Data("require finite positive scale"),
    );
    let [first, next]: [Arc<str>; 2] =
        [r.text("_animWithPre")?.into(), r.text("_animNoPre")?.into()];
    let end = r.text("_endAnim")?.into();
    r.check(
        !first.is_empty(),
        "_animWithPre",
        Abilities("require an animation key"),
    );
    r.check(
        !next.is_empty(),
        "_animNoPre",
        Abilities("require an animation key"),
    );
    r.animation_keys(
        &[("_animWithPre", &first), ("_animNoPre", &next)],
        std::slice::from_ref(&end),
        true,
    );
    Ok(Arc::new(animation::NoPre {
        first,
        next,
        end,
        cap,
    }))
}
pub(in crate::parts) fn after_affecting(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(hook::AfterAffecting {
        buffs: r.buffs("_buffs")?,
        stop_only: r.truth("_onlyCheckOnStopAffect")?,
    }))
}
pub(in crate::parts) fn shared_range(r: &mut Row<'_>) -> Result<Behaviour> {
    let validator = r
        .validator("_validator")?
        .ok_or_else(|| r.reject("_validator", Data("require a target validator")))?;
    Ok(Arc::new(crate::parts::behaviour::shared::Shared {
        validator,
        contains: r.validator("_containsCharacterValidator")?,
        range: r.target_range("_targetRange")?,
        include: r.truth("_includeSelf")?,
        only: r.truth("_onlyIncludeSelf")?,
        origin: r.truth("_updateOriginTile")?,
        attach: r.truth("_bindOnAttach")?,
        clear: r.truth("_clearCollidersOnDetach")?,
    }))
}
/// SharedBlackboardGridRangeBehaviour.
pub(in crate::parts) fn grid_range(r: &mut Row<'_>) -> Result<Behaviour> {
    let ranges = r.target_ranges("_targetRanges")?;
    if ranges.is_empty() {
        // 314B1CC takes those below its object.
        return Err(r.reject("_targetRanges", Data("require a local range")));
    }
    // 314C2FC tells of a change whatever this says; one outside of the attack range changes nothing.
    r.ignore(Unused::Native, &["_notifyAttackRangeChanged"]);
    Ok(Arc::new(crate::parts::behaviour::grid_range::GridRange {
        ranges,
        enable: r.text("_enableBBKey")?,
        row: r.text("_rowBBKey")?,
        col: r.text("_colBBKey")?,
        direction: r.text("_sharedBlackboardLocatedDirBBKey")?,
        replaced: (
            r.text("_replacedRangeIdKey")?,
            r.text("_defaultRangeId")?.into(),
        ),
        refresh: r.truth("_refreshOnAttach")?,
        attack: r.truth("_useAttackRangeInsteadOfRangeId")?,
    }))
}
pub(in crate::parts) fn extra_passive(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(hook::ExtraPassive(r.buffs("_passiveBuffs")?)))
}
/// DefaultBlackboardBehaviour 3118028.
pub(in crate::parts) fn default_board(r: &mut Row<'_>) -> Result<Behaviour> {
    use crate::engine::BlackboardValue;
    let mut pairs = Vec::new();
    r.each("_defaultPairs", &mut |entry| {
        let key = entry.word("key")?.unwrap_or_default();
        let text = entry.word("valueStr")?;
        let number = entry.real("value")?;
        let value = text
            .filter(|s| !s.is_empty())
            .map_or(BlackboardValue::Number(number), BlackboardValue::String);
        pairs.push((key, value));
        Ok(())
    })?;
    Ok(Arc::new(crate::parts::behaviour::extra::DefaultBlackboard(
        pairs,
    )))
}
pub(in crate::parts) fn decay(r: &mut Row<'_>) -> Result<Behaviour> {
    let mut parameter = |key, value| {
        let key = r.text(key)?;
        r.check_fp_override(&key)?;
        Ok::<_, crate::read::Reported>((key, r.serialized_fp(value)?))
    };
    Ok(Arc::new(crate::parts::behaviour::decay::Decay {
        max: parameter("_maxValueKey", "_maxValue")?,
        total: parameter("_totalDurationKey", "_totalDuration")?,
        hold: parameter("_holdDurationKey", "_holdDuration")?,
        key: r.text("_valueBlackboardKey")?,
        start: r.event("_startEvent")?,
        buffs: r.buffs("_buffs")?,
    }))
}
pub(in crate::parts) fn during(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(hook::During {
        start: r.event("_startEvent")?,
        end: r.event("_endEvent")?,
        buffs: r.buffs("_buffs")?,
        force: r.truth("_forceFinishBuffOnCastEnd")?,
    }))
}
fn while_casting(r: &mut Row<'_>, detach: bool) -> Result<Behaviour> {
    let buffs = r.buffs("_buffs")?;
    Ok(Arc::new(hook::WhileCasting { buffs, detach }))
}
pub(in crate::parts) fn casting(r: &mut Row<'_>) -> Result<Behaviour> {
    while_casting(r, false)
}
pub(in crate::parts) fn casting_fixed(r: &mut Row<'_>) -> Result<Behaviour> {
    while_casting(r, true)
}
pub(in crate::parts) fn owner_actions(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(run::ActionToOwner {
        event: r.event("_runActionOnEvent")?,
        actions: r.actions("_actions")?,
        once: r.truth("_onlyRunOnce")?,
    }))
}
/// CastFinishReasonActionBehaviour
pub(in crate::parts) fn finish_actions(r: &mut Row<'_>) -> Result<Behaviour> {
    use crate::entity::FinishReason::*;
    let reason = usize::try_from(r.whole("_reason")?).ok();
    let reason = reason.and_then(|i| {
        [Normal, Interrupted, OwnerDead, TargetDead, Palsy]
            .get(i)
            .copied()
    });
    Ok(Arc::new(run::FinishActions {
        reason: reason
            .ok_or_else(|| r.reject("_reason", Data("require an Ability.FinishReason")))?,
        matching: r.truth("_isReasonMatch")?,
        actions: r.actions("_actions")?,
    }))
}
/// CachedBuffToCastTargetsBehaviour
pub(in crate::parts) fn cached_targets(r: &mut Row<'_>) -> Result<Behaviour> {
    let time = r.real("_maxCacheTime")?;
    Ok(Arc::new(hook::Cached {
        event: r.event("_updateEvent")?,
        buffs: r.buffs("_buffs")?,
        time: (!r.truth("_notCacheTime")?).then_some(time),
    }))
}
pub(in crate::parts) fn trait_scale(r: &mut Row<'_>) -> Result<Behaviour> {
    scale_from(r, None)
}
pub(in crate::parts) fn talent_scale(r: &mut Row<'_>) -> Result<Behaviour> {
    if r.validator("_ownerValidator")?.is_some() {
        return Err(r.reject("_ownerValidator", Abilities("require none")));
    }
    let key = r.text("_talentKey")?;
    scale_from(r, Some(key))
}
fn scale_from(r: &mut Row<'_>, talent: Option<String>) -> Result<Behaviour> {
    Ok(Arc::new(scale::TraitAttack {
        talent,
        default: r.real("_defaultValue")?,
        overwrite: r.truth("_overwrite")?,
    }))
}
pub(in crate::parts) fn source_scale(r: &mut Row<'_>) -> Result<Behaviour> {
    let mut configs = Vec::new();
    r.each_item("_atkScaleConfig", "ownerValidator", &mut |o, validator| {
        let source = match o.member(
            "source",
            &[("TALENT", 0), ("TRAIT", 1), ("SPELL_CNT", 2)],
            Data("require an AtkScaleSource"),
        )? {
            0 => scale::ScaleSource::Talent,
            1 => scale::ScaleSource::Trait,
            _ => scale::ScaleSource::SpellCnt,
        };
        configs.push(scale::SourceConfig {
            source,
            talent_key: o.word("talentKey")?.unwrap_or_default(),
            default: o.real("defaultValue")?,
            key: o.word("atkScaleKey")?.unwrap_or_default(),
            spell_cnt: o.whole("spellCnt")?,
            validator,
        });
        Ok(())
    })?;
    Ok(Arc::new(scale::SourceScale {
        configs,
        overwrite: r.truth("_overwrite")?,
        each: r.truth("_createNewNodeEachTime")?,
    }))
}
/// GlazeTalentAbilityTrigger
pub(in crate::parts) fn far_hit(r: &mut Row<'_>) -> Result<Behaviour> {
    // 3117EF4: only what it does at an ATTACK is there.
    r.flags(Abilities, &[("_timing", 1)]);
    Ok(Arc::new(hook::FarHit {
        families: families(r, "_mask")?,
        buff: r.buff("_buff", false)?,
    }))
}
/// AnimationEmitBehaviour
pub(in crate::parts) fn emit_animation(r: &mut Row<'_>) -> Result<Behaviour> {
    let (mut shows, mut hooks) = (vec![], vec![]);
    let clip = |o: &mut dyn Fields, name| -> Result<Arc<str>> {
        let own = o.word(name)?.unwrap_or_default();
        if own.is_empty() {
            return Err(o.reject(name, Data("require a clip")));
        }
        Ok(own.into())
    };
    r.each("_settings", &mut |o| {
        let event = AbilityEvent::ALL.get(o.whole("ev")? as usize).copied();
        shows.push(animation::Shown {
            event: event.ok_or_else(|| {
                let rule = Data("require an AbilityStandard event from 0 to 8");
                o.reject("ev", rule)
            })?,
            clip: clip(o, "anim")?,
            restart: o.truth("forceFromStart")?,
            turn: o.truth("faceToIdleDirection")?,
            able: o.truth("checkCanUseAbilityFlag")?,
            idle: o.truth("checkCannotUseWhenNotIdle")?,
        });
        Ok(())
    })?;
    r.each("_hookSettings", &mut |o| {
        hooks.push(animation::Hook {
            buff: o.word("buffKey")?.unwrap_or_default(),
            from: clip(o, "fromAnimKey")?,
            to: clip(o, "toAnimKey")?,
        });
        Ok(())
    })?;
    let shown = shows.iter().map(|show| ("anim", &show.clip));
    let hooked = hooks.iter().map(|hook| ("toAnimKey", &hook.to));
    r.animation_keys(&shown.chain(hooked).collect::<Vec<_>>(), &[], true);
    Ok(Arc::new(animation::Emit {
        shows,
        hooks,
        ability: r.truth("_hookAbilityAnim")?,
    }))
}
pub(in crate::parts) fn trait_heal(r: &mut Row<'_>) -> Result<Behaviour> {
    let node = r.truth("_applyEPScaleForEPHealNode")?;
    let kind = match (r.truth("_usedToEPHeal")?, node) {
        (false, _) => scale::HealKind::Hp,
        (true, false) => scale::HealKind::Element,
        (true, true) => scale::HealKind::ElementNode,
    };
    Ok(Arc::new(scale::TraitHeal {
        default: r.fp_number("_defaultValue")?,
        default_element: r.fp_number("_defaultEPHealRatioValue")?,
        kind,
        overwrite: r.truth("_overwrite")?,
    }))
}
pub(crate) fn map_tags(r: &mut (impl Fields + ?Sized)) -> Result<Arc<dyn Checker>> {
    Ok(Arc::new(crate::parts::checker::Tags::Map(
        r.words("_oneOfTags")?,
    )))
}
pub(crate) fn game_tag(r: &mut (impl Fields + ?Sized)) -> Result<Arc<dyn Checker>> {
    Ok(Arc::new(crate::parts::checker::Tags::Game(
        r.truth("_checkRoguelikeMode")?,
    )))
}
pub(in crate::parts) fn blocked(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    Ok(Arc::new(Blocked {
        min: r.whole("_blockMinCnt")?,
        max: r.whole("_blockMaxCnt")?,
        use_min: r.truth("_useBlockAsMin")?,
        buffs: r.buffs("_buffsToBlockee")?,
    }))
}
// 312CA7C / 312CBD4: iterates cached mounts, without choosing a new one.
pub(in crate::parts) fn muzzle_group(r: &mut Row<'_>) -> Result<Behaviour> {
    r.event("_event")?;
    if let Some(key) = r.word("_muzzleEffect")? {
        if !r
            .unit_effect("_muzzleEffect", &key)?
            .visual_on_any_unit(&key)
        {
            return Err(r.reject(
                "_muzzleEffect",
                Abilities("require a visual-only muzzle effect"),
            ));
        }
    }
    Ok(Arc::new(effect::Shown { random: 0 }))
}

fn visual_marker(r: &mut Row<'_>, field: &'static str) -> Result<()> {
    let Some(key) = r.word(field)? else {
        return Ok(());
    };
    if !r.unit_effect(field, &key)?.visual_only(&key) {
        return Err(r.reject(field, Abilities("require a purely visual tile marker")));
    }
    Ok(())
}
fn range_display(r: &mut Row<'_>, field: &'static str) -> Result<Behaviour> {
    shown_effects(r, &[field])?;
    Ok(Arc::new(effect::Shown { random: 0 }))
}
/// RangeLineEffectEmitter 312D980, 312DEEC: its handler (27A557C, 27A4A24) lays one effect along each edge of the
/// attack range of its owner and draws nothing itself.
pub(in crate::parts) fn range_line(r: &mut Row<'_>) -> Result<Behaviour> {
    r.ignore(
        Unused::Battle,
        &[
            "_disableBlackboardKey",
            "_heightOffset",
            "_onlyUpdateOnceOnAttach",
            "_lineOffsetToMapCenter",
        ],
    );
    range_display(r, "_edgeLineRendererEffectKey")
}
/// TileEffectFollowRangeBehaviour 31350C8, 3135264, 3135B7C: one effect on each tile of that range.
pub(in crate::parts) fn followed_tiles(r: &mut Row<'_>) -> Result<Behaviour> {
    r.ignore(
        Unused::Battle,
        &[
            "_holdByOwner",
            "_skipDummy",
            "_recycleImmediatelyExceptDying",
        ],
    );
    range_display(r, "_tileEffectKey")
}
/// 312FD30/312FF48/313026C/3130354: only create and finish the exit marker.
pub(in crate::parts) fn air_lock(r: &mut Row<'_>) -> Result<Behaviour> {
    visual_marker(r, "_tileEffect")?;
    Ok(Arc::new(effect::Shown { random: 0 }))
}
pub(in crate::parts) fn air_exit(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("delay")?;
    Ok(Arc::new(checker::AirSupport {
        initial: r.truth("_isInitToggled")?,
        reached: r.truth("_toggleWhenReached")?,
        delay: r.seconds("_restoreDelay")?,
    }))
}
pub(in crate::parts) fn compound(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("delay")?;
    Ok(Arc::new(checker::Compound {
        initial: r.truth("_isInitToggled")?,
        delay: r.seconds("_restoreDelay")?,
        attack: r.truth("_disableWhenAttack")?,
        heal: r.truth("_disableWhenOutputHeal")?,
        damaged: r.truth("_disableWhenTakeDamage")?,
        applied: r.truth("_disableWhenAppliedModifier")?,
        only_damage: r.truth("_disableWhenAppliedDamageModifier")?,
        blocked: r.truth("_disableWhenBlocked")?,
        attack_state: r.truth("_disableWhenInAttackState")?,
        combat_state: r.truth("_disableWhenInCombatState")?,
        moving: r.truth("_disableWhenMoving")?,
        reborn: r.truth("_disableDuringReborn")?,
    }))
}
pub(in crate::parts) fn attribute_checker(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("value")?;
    Ok(Arc::new(checker::AttributeCheck {
        attr: attribute(r)?.attribute,
        op: crate::parts::target::Comparison::read(r, "_condType")?,
        fallback: r.fp_number("_condition")?,
    }))
}
pub(in crate::parts) fn hp_ratio(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("delay")?;
    r.check_fp_override("hp_ratio")?;
    let initial = r.truth("_initialToggle")?;
    Ok(Arc::new(checker::HpRatio {
        min: r.fp_number("_minHpRatio")?,
        max: r.fp_number("_maxHpRatio")?,
        board_min: r.truth("_loadMinHpRatioFromBlackboard")?,
        below_max: r.truth("_useLTForMax")?,
        delay: r.seconds("_restoreDelay")?,
        once: r.truth("_toggleOnce")?,
        initial: r.truth("_setInitialToggle")?.then_some(initial),
    }))
}
pub(in crate::parts) fn available_count(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("delay")?;
    r.check_fp_override("cnt")?;
    Ok(Arc::new(checker::AvailableCount {
        count: Fp::from_float(r.fp_number("_compCnt")?),
        delay: r.seconds("_restoreDelay")?,
        waits: r.truth("_waitForSkillFinished")?,
        op: crate::parts::target::Comparison::read(r, "_condType")?,
    }))
}
pub(in crate::parts) fn sp_ratio(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    r.check_fp_override("delay")?;
    r.check_fp_override("sp_ratio")?;
    Ok(Arc::new(checker::SpRatio {
        min: r.fp_number("_minSpRatio")?,
        max: r.fp_number("_maxSpRatio")?,
        delay: r.seconds("_restoreDelay")?,
        waits: r.truth("_waitForAttackFinished")?,
    }))
}
pub(in crate::parts) fn adjacent(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let steps = [
        [r.whole("_minManhattan")?, r.whole("_maxManhattan")?],
        [
            r.whole("_minSquareDistance")?,
            r.whole("_maxSquareDistance")?,
        ],
    ];
    let range = r.text("_rangeId")?.into();
    let reach = match r.whole("_distanceType")? {
        kind @ (0 | 1) => {
            let [min, max] = steps[kind as usize];
            let square = kind == 1;
            checker::Reach::Steps { square, min, max }
        }
        2 => checker::Reach::Range(range),
        _ => return Err(r.reject("_distanceType", Data("require a distance from 0 to 2"))),
    };
    let all = match r.whole("_checkType")? {
        kind @ (0 | 1) => kind == 1,
        _ => return Err(r.reject("_checkType", Data("require at least one or all"))),
    };
    let by_place = r.truth("_needBuildableType")?;
    let kind = match (r.truth("_needProfessionMask")?, by_place) {
        (true, _) => checker::Kind::Professions(r.mask("_professionMask", PROFESSIONS)?),
        (_, true) => checker::Kind::Buildable(r.mask("_buildableType", BUILDABLE)?),
        _ => checker::Kind::Any,
    };
    // 3099184 reads no more than that one.
    r.ignore(Unused::Native, &["_professionMask", "_buildableType"]);
    let side = r.whole("_checkSide")?;
    let side = if r.truth("_forceCheckSide")? {
        let side = crate::entity::BattleSide::from_mask(side);
        Some(side.ok_or_else(|| r.reject("_checkSide", Data("require one side")))?)
    } else {
        None
    };
    Ok(Arc::new(checker::Adjacent {
        kind,
        reach,
        all,
        tags: r.words("_tags")?,
        side,
        reverse: r.truth("_reverseToggle")?,
    }))
}
pub(in crate::parts) fn certain_character(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let key = if r.truth("_chooseMyToken")? {
        r.ignore(Unused::Native, &["_charKey"]);
        None
    } else {
        Some(r.text("_charKey")?)
    };
    Ok(Arc::new(checker::CertainCharacter {
        key,
        inverse: r.truth("_inverse")?,
        least: r.whole("_minCnt")?,
    }))
}
pub(in crate::parts) fn professions(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    // Every shipped one leaves it out. With it an unchanged toggle would start again.
    r.flags(Abilities, &[("_forceToggleFlag", 0)]);
    let different = r.truth("_checkMaxDifferentProfessionCount")?;
    let count = match r.truth("_checkMaxSameProfessionCount")? {
        true => checker::Count::Same,
        _ if different => checker::Count::Different,
        _ => checker::Count::Units,
    };
    Ok(Arc::new(checker::Professions {
        mask: r.mask("_professionMask", PROFESSIONS)?,
        least: r.whole("_minCount")?,
        count,
    }))
}
pub(in crate::parts) fn one_of(r: &mut Row<'_>) -> Result<Class> {
    let buffs = r.buffs("_buffs")?;
    if buffs.is_empty() {
        return Err(r.reject("_buffs", Abilities("require a buff to choose")));
    }
    let pick = match r.whole("_selectMethod")? {
        0 => passive::Pick::Random,
        1 => passive::Pick::Skill,
        2 => passive::Pick::InTurn,
        3 => passive::Pick::NotLast,
        _ => return Err(r.reject("_selectMethod", Data("require a method from 0 to 3"))),
    };
    // 30963D4 reads the key of what is left.
    if matches!(pick, passive::Pick::NotLast) && buffs.iter().all(|data| data.key == buffs[0].key) {
        return Err(r.reject("_buffs", Abilities("require buffs with different keys")));
    }
    Ok(Arc::new(passive::OneOf { buffs, pick }))
}
pub(in crate::parts) fn instant(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(action::Instant(r.actions("_actions")?)))
}
pub(in crate::parts) fn rested(r: &mut Row<'_>) -> Result<Behaviour> {
    let each = r.truth("_createNewNodeEachTime")?;
    // 314E500–314E57C: set-data converts both ends even if they coincide.
    for key in ["min_delta", "max_delta", "min_atk_scale", "max_atk_scale"] {
        r.check_fp_override(key)?;
    }
    Ok(Arc::new(scale::Rested { each }))
}
fn attribute(r: &mut Row<'_>) -> Result<&'static AttributeRow> {
    let number = r.whole("_attributeType")?;
    let row = ATTRIBUTES.iter().find(|row| row.attribute as i32 == number);
    row.ok_or_else(|| r.reject("_attributeType", Data("require an attribute")))
}
pub(in crate::parts) fn dynamic_var(r: &mut Row<'_>) -> Result<Behaviour> {
    let row = attribute(r)?;
    let scale = r.text("_scaleVar")?;
    let duration = r.text("_durationKey")?;
    if !scale.is_empty() {
        r.check_fp_override(&scale)?;
    }
    // 31186F8 converts the duration only after the float comparison succeeds.
    if !duration.is_empty() {
        r.check_fp_override_if(&duration, |time| time > crate::math::EPS)?;
    }
    Ok(Arc::new(variable::DynamicVar {
        attribute: row.attribute,
        scale,
        duration,
    }))
}
pub(in crate::parts) fn same_target(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(hook::SameTarget {
        same: r.buffs("_buffsWhenCastOnSameTarget")?,
        switched: r.buffs("_buffsWhenSwitchTarget")?,
    }))
}
pub(in crate::parts) fn exclude_succeeded(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(crate::parts::target::selector::ExcludeSucceeded(
        r.truth("_clearSelectorCacheWhenCastOnTarget")?,
    )))
}
pub(in crate::parts) fn cast_targets(r: &mut Row<'_>) -> Result<Behaviour> {
    let number = r.whole("_postFilter")?;
    let sort = crate::parts::sorts(number.into())
        .ok_or_else(|| r.reject("_postFilter", Scope("require a registered FilterType")))?;
    let lone = match r.whole("_extraCondition")? {
        kind @ (0 | 1) => kind == 1,
        _ => {
            let rule = Data("require none or exactly one target");
            return Err(r.reject("_extraCondition", rule));
        }
    };
    let (most, clear) = (
        r.whole("_maxNum")?,
        r.truth("_alsoClearBuffWhenCastInterrupted")?,
    );
    Ok(Arc::new(hook::ToCastTargets {
        buffs: r.buffs("_buffs")?,
        limit: r.truth("_limitTargetNum")?.then_some(most),
        sort,
        lone,
        moves: r.truth("_clearBuffWhenChangeTarget")?.then_some(clear),
    }))
}
pub(in crate::parts) fn root_tile(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let mut mask = 0;
    r.below("_condition", &mut |f| {
        mask = f.mask("_toggleOnMask", ADVANCED)?;
        Ok(())
    })?;
    Ok(Arc::new(checker::RootTile(mask)))
}
pub(in crate::parts) fn adjacent_tiles(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let places = if r.truth("_useRangeId")? {
        // Every shipped one names its range.
        r.flags(Abilities, &[("_useAttackRange", 0)]);
        r.ignore(Unused::Native, &["posList", "_isLocalPosition"]);
        checker::Places::Range(r.text("_rangeId")?.into())
    } else {
        r.ignore(Unused::Native, &["_useAttackRange", "_rangeId"]);
        let mut list = vec![];
        r.each("posList", &mut |tile| {
            let (row, col) = (tile.whole("row")?, tile.whole("col")?);
            list.push(crate::stage::GridPosition { row, col });
            Ok(())
        })?;
        let turned = r.truth("_isLocalPosition")?;
        checker::Places::Offsets { list, turned }
    };
    let mut wants = None;
    r.below("_condition", &mut |f| {
        let highland = match f.whole("heightType")? {
            kind @ (0 | 1) => kind == 1,
            _ => return Err(f.reject("heightType", Data("require lowland or highland"))),
        };
        wants = Some(checker::TileCondition {
            highland,
            buildable: f.mask("_buildableType", BUILDABLE)?,
            conditions: f.mask("_advancedBuildable", ADVANCED)?,
            key: f.word("_tileKey")?,
        });
        Ok(())
    })?;
    Ok(Arc::new(checker::Tiles {
        places,
        wants: wants.expect("it has been read"),
        ticks: r.truth("_useTick")?,
    }))
}
pub(in crate::parts) fn filter_buff(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    Ok(Arc::new(checker::HasBuff::One {
        key: r.text("_buffKey")?,
        exclude: r.truth("_excludeBuff")?,
    }))
}
pub(in crate::parts) fn buff_count(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    Ok(Arc::new(checker::HasBuff::Count {
        keys: r.words("_buffKeys")?,
        min: r.whole("_minCount")?,
        max: r.whole("_maxCount")?,
    }))
}
pub(in crate::parts) fn unique_set(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_markOnTargetSignal"]);
    Ok(Arc::new(unique::UniqueSet {
        buff: r.buff("_uniqueBuff", false)?,
        base: r.animated()?,
        clear_on_end: r.truth("_removeBuffWhenCastEnd")?,
    }))
}
pub(in crate::parts) fn lock_target(r: &mut Row<'_>) -> Result<Class> {
    r.ignore(Unused::Battle, &["_lineAudio"]);
    let interval = r.real("_interval")?;
    // 30811B4: another one never updates.
    let rule = Data("require an interval above 0");
    r.check(interval > 0., "_interval", rule);
    let mut line = r.text("_lineEffect")?;
    if !line.is_empty() {
        r.shared_effect("_lineEffect", &mut line)?;
    }
    Ok(Arc::new(super::lock::LockTarget {
        buff: r.buff("_buff", false)?,
        interval: Fp::from_float(interval),
        line,
    }))
}
pub(in crate::parts) fn unique(r: &mut Row<'_>) -> Result<Class> {
    // No shipped one has another selector than of tiles for it (3091308).
    r.flags(Abilities, &[("_useTileSelectorForSearchCharacter", 0)]);
    Ok(Arc::new(unique::Unique {
        buff: r.buff("_uniqueBuff", false)?,
        base: r.animated()?,
        interruptible: r.truth("_interruptible")?,
        clears: r.truth("_removeBuffsIfNoValidTarget")?,
    }))
}
fn projectile_event(r: &mut Row<'_>, field: &'static str) -> Result<u8> {
    let rule = Data("require a projectile event from 0 to 6");
    u8::try_from(r.whole(field)?)
        .ok()
        .filter(|&event| usize::from(event) < ProjectileEvent::ALL.len())
        .ok_or_else(|| r.reject(field, rule))
}
pub(in crate::parts) fn burst_ranged(r: &mut Row<'_>) -> Result<Class> {
    let keys = r.words("_burstProjectiles")?;
    let projectiles = keys
        .iter()
        .map(|key| r.projectile("_burstProjectiles", key))
        .collect::<Result<Vec<_>>>()?;
    if projectiles.is_empty() {
        return Err(r.reject("_burstProjectiles", Data("require burst projectiles")));
    }
    Ok(Arc::new(ranged::Burst {
        base: shooter(r, Ok(ranged::Plain))?,
        projectiles,
    }))
}
pub(in crate::parts) fn ranged_with_actions(r: &mut Row<'_>) -> Result<Class> {
    let kind = r.damage("_damageType")?;
    let base = r.attack_with(false, kind);
    Ok(Arc::new(ranged::WithActions {
        event: projectile_event(r, "_actionEvent")?,
        actions: r.actions("_actions")?,
        alone: r.truth("_overwriteAbilityActions")?,
        base: shooter_with(r, Ok(ranged::Plain), base)?,
    }))
}
pub(in crate::parts) fn ranged_controlled(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(ranged::Controlled(shooter(
        r,
        Ok(ranged::Waiting),
    )?)))
}
pub(in crate::parts) fn double_confirm(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(ranged::DoubleConfirm {
        checks: r.truth("_checkCanUseAbilityFlag")?,
        forced: r.truth("_useCachedPositionForced")?,
        base: shooter(r, Ok(ranged::Plain))?,
    }))
}
pub(in crate::parts) fn single_funnel(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(funnel::Single(shooter(r, Ok(ranged::Plain))?)))
}
pub(in crate::parts) fn single_remote(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_funnelAction")?;
    Ok(Arc::new(funnel::remote::Single(shooter(
        r,
        Ok(ranged::Plain),
    )?)))
}
pub(in crate::parts) fn funnel(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(funnel::Funnel(shooter(r, Ok(ranged::Plain))?)))
}
pub(in crate::parts) fn funnels(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(read_funnels(r)?))
}
fn read_funnels(r: &mut Row<'_>) -> Result<funnel::Funnels> {
    r.add_children("_funnelActions")?;
    let extra = r.truth("_useExtraActiveCntAbility")?;
    let base = ranged(r)?;
    Ok(funnel::Funnels { base, extra })
}
pub(in crate::parts) fn remote(r: &mut Row<'_>) -> Result<Class> {
    Ok(Arc::new(funnel::remote::Remote {
        alone: r.truth("_alwaysUseFunnelSelector")?,
        base: read_funnels(r)?,
    }))
}
pub(in crate::parts) fn extra_funnels(r: &mut Row<'_>) -> Result<Class> {
    passive(r)?;
    Ok(Arc::new(funnel::extra::Extra))
}
pub(in crate::parts) fn wolves(r: &mut Row<'_>) -> Result<Class> {
    r.add_children("_funnelActions")?;
    let count = r.children();
    let mut shots = |field| {
        let keys = r.words(field)?;
        let shots = every(keys.iter().map(|key| r.projectile(field, key)))?;
        let rule = Data("require a projectile for each funnel");
        r.check(shots.len() == count, field, rule);
        Ok(shots)
    };
    let shots = funnel::whitw2::Shots {
        cruise: shots("_cruiseProjectileKeys")?,
        attached: shots("_funnelProjectileKeys")?,
    };
    // 3038B88 replaces the only method that launches it.
    r.ignore(Unused::Native, &["_projectileKey"]);
    let none = Data("require a projectile for each funnel");
    let first = shots.cruise.first().cloned();
    let first = first.ok_or_else(|| r.reject("_cruiseProjectileKeys", none))?;
    let base = r.basic();
    let base = shooter_of(r, Ok(ranged::Plain), base, Ok(first))?;
    let rule = Abilities("require no projectile without a target");
    r.check(
        base.own.lost == Lost::Nowhere,
        "_emitToInputPosWhenTargetIsInvalid",
        rule,
    );
    Ok(Arc::new(funnel::whitw2::Wolves {
        base,
        shots: Arc::new(shots),
        extra: r.truth("_useExtraActiveCntAbility")?,
        radius: r.real("_projectileInitRadius")?,
        clears: r.truth("_clearProjectilesWhenDetached")?,
    }))
}
/// 3126650 / 3127048: only create, pause and release effects; no random selection.
pub(in crate::parts) fn funnel_effect(r: &mut Row<'_>) -> Result<Behaviour> {
    r.ignore(
        Unused::Battle,
        &[
            "_useIdleBackEffect",
            "_idleEffect",
            "_idleBackEffect",
            "_disappearEffect",
            "_appearEffect",
            "_useOverloadEffect",
            "_setActiveFalseWhenPause",
            "_overloadIdleEffect",
        ],
    );
    Ok(Arc::new(effect::Shown { random: 0 }))
}
/// 313F4F4 only plays the configured sound at the owner's position.
pub(in crate::parts) fn audio_event(r: &mut Row<'_>) -> Result<Behaviour> {
    r.event("_triggerEvent")?;
    r.ignore(Unused::Battle, &["_audioSubSignal", "_onlyRunOnce"]);
    Ok(Arc::new(effect::Shown { random: 0 }))
}
/// AphrisEffectEmitter 3130D38: lines and points along the path (3131398, 31316B0, 3131EB8), which its base creates
/// (312346C, 31238DC, 3123B40) and takes away (3122DC8). Neither draws.
pub(in crate::parts) fn aphris_line(r: &mut Row<'_>) -> Result<Behaviour> {
    let fields = [
        "_emitOnEvent",
        "_progressiveDraw",
        "_effectReuse",
        "_startMountType",
        "_waypointUseFixedHeight",
        "_waypointFixedHeight",
        "_waypointMountType",
        "_alwaysUseNewRange",
    ];
    r.ignore(Unused::Battle, &fields);
    let effects = [
        "_lineEffectKey",
        "_startPointEffectKey",
        "_waypointEffectKey",
        "_endPointEffectKey",
    ];
    shown_effects(r, &effects)?;
    Ok(Arc::new(effect::Shown { random: 0 }))
}
/// AphrisAudioBehaviour 313D37C, 313DE6C, 313E130: sounds on the tiles where the path turns, and nothing else.
pub(in crate::parts) fn aphris_audio(r: &mut Row<'_>) -> Result<Behaviour> {
    let fields = [
        "_progressiveDraw",
        "_waypointMountType",
        "_waypointAudioSignals",
        "_skipDuplicateWaypointsInSingleCast",
    ];
    r.ignore(Unused::Battle, &fields);
    Ok(Arc::new(effect::Shown { random: 0 }))
}
pub(in crate::parts) fn input_emitter(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(crate::parts::behaviour::input_emitter::FourWays {
        shot: r.shot()?,
        event: r.event("_emitEvent")?,
        delta: r.real("_triggerDelta")?,
    }))
}
pub(in crate::parts) fn emitter(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(run::Emitter {
        shot: r.shot()?,
        mount: r.mount()?,
        event: r.event("_emitEvent")?,
        dead: r.truth("_includeDeadTargets")?,
        managed: r.truth("_manageProjectileByOwner")?,
        only_input: r.truth("_onlyToInputTarget")?,
    }))
}
/// PolygonProjectileToTile
pub(in crate::parts) fn polygon_emitter(r: &mut Row<'_>) -> Result<Behaviour> {
    Ok(Arc::new(run::PolygonEmitter {
        shot: r.shot()?,
        mount: r.mount()?,
    }))
}
/// MultiHitUberEffectEmitter
pub(in crate::parts) fn multi_hit_effects(r: &mut Row<'_>) -> Result<Behaviour> {
    r.ignore(
        Unused::Battle,
        &[
            "_hitEffects",
            "_castEffects",
            "_attachEffects",
            "_inputTargetEffects",
            "_castTargetEffects",
            "_preDelayFactor",
            "_useLoopHitEffect",
            "_keepBaseHitEffect",
            "_castGroups",
        ],
    );
    r.flags(
        Abilities,
        &[
            ("_convertCastEndToAttachFinish", 0),
            ("_recalculatePlaybackSpeed", 0),
            ("_oncePerTarget", 0),
        ],
    );
    let mut groups = Vec::new();
    r.each("_hitGroups", &mut |group| {
        let mut hits = Vec::new();
        group.each("effects", &mut |hit| {
            let direction = hit.whole("_directionType")?;
            let keys = hit.words("_effects")?;
            if keys.is_empty() {
                return Err(hit.reject("_effects", Abilities("require a named effect option")));
            }
            hit.ignore(
                Unused::Battle,
                &[
                    "_oneshot",
                    "_endEvent",
                    "_onlyOnce",
                    "_useFourDirectionalFace",
                    "_useOwnerToTargetDirection",
                    "_playIfNotInputTarget",
                    "_playOnlyIfInputTarget",
                ],
            );
            hits.push(emitters::HitEffect {
                direction: direction as u32,
                keys,
            });
            Ok(())
        })?;
        groups.push(hits);
        Ok(())
    })?;
    let mut times = Vec::new();
    r.each("_timesBasedHitEffects", &mut |entry| {
        entry.ignore(Unused::Battle, &["effects"]);
        times.push(entry.whole("times")?);
        Ok(())
    })?;
    let (random, timed) = (
        r.truth("_useRandomHitEffect")?,
        r.truth("_useTimesBasedHitEffect")?,
    );
    r.check(
        !(random && timed && !times.is_empty()),
        "_useTimesBasedHitEffect",
        Abilities("require no random hit effects beside those by times"),
    );
    Ok(Arc::new(emitters::MultiHit {
        random: if random { groups.len() as i32 } else { 0 },
        groups,
    }))
}
pub(in crate::parts) fn channeling_effect(r: &mut Row<'_>) -> Result<Behaviour> {
    // 31240A0, 312462C and 3124478: it only creates and ends effects.
    let effects = ["_effect", "_hitEffect", "_stopOnAttackFinished"];
    r.ignore(Unused::Battle, &effects);
    r.event("_playOnEvent")?;
    r.event("_stopOnEvent")?;
    Ok(Arc::new(effect::Shown { random: 0 }))
}
pub(in crate::parts) fn paused_effect(r: &mut Row<'_>) -> Result<Behaviour> {
    // 31435B0 and 31436FC only stop and resume the effect of a buff.
    r.ignore(Unused::Battle, &["_effect"]);
    r.event("_startEv")?;
    r.event("_endEv")?;
    Ok(Arc::new(effect::Shown { random: 0 }))
}
pub(in crate::parts) fn extra(r: &mut Row<'_>) -> Result<Behaviour> {
    let named = r.truth("_useExtraAbilitySignal")?;
    r.add_children("_abilities")?;
    Ok(Arc::new(crate::parts::behaviour::extra::Extra {
        named,
        count: r.children(),
    }))
}
pub(in crate::parts) fn has_flag(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let field = "_abnormalCombos";
    let combos = r.numbers(field)?.into_iter().map(|number| {
        if (0..COMBOS.len() as i32).contains(&number) {
            Ok(1u64 << number)
        } else {
            Err(r.reject(field, Data("require members of AbnormalCombo")))
        }
    });
    let combos = every(combos)?;
    let field = "_abnormalFlags";
    let flags = r.numbers(field)?.into_iter().map(|number| {
        let row = usize::try_from(number).ok().and_then(|i| FLAGS.get(i));
        row.map(|row| row.flag)
            .ok_or_else(|| r.reject(field, Data("require members of AbnormalFlag")))
    });
    Ok(Arc::new(checker::HasFlag {
        flags: every(flags)?,
        combos,
        disable: r.truth("_disableWhenAbnormalFlag")?,
    }))
}
pub(in crate::parts) fn range_tiles(r: &mut Row<'_>) -> Result<Arc<dyn Checker>> {
    let field = "_selector";
    let selector = r.selector(field, true)?;
    Ok(Arc::new(checker::RangeTiles {
        selector: selector.ok_or_else(|| r.reject(field, Abilities("require a selector")))?,
        range: r.target_range("_rangeToLoad")?,
    }))
}
