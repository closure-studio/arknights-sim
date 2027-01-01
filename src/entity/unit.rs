use super::MountKind;
use super::Recovery;
use super::ability::*;
use super::attributes::{
    Attribute, Attributes, Panel, attack_time, ep_period, hp_period, sp_period,
};
use super::block::BlockManager;
use super::buff::Buffs;
use super::element::{ELEMENTS, Elements};
use super::flags::{Flag, Masks, Spared, flags_in};
use super::machine::StateMachine;
use super::muzzle::{Graphic, Pose, Turn};
use super::skill::Skill;
use super::sp::Sp;
use super::{Clips, MountSample, Playback, Searches, TriggerId};
use crate::engine::action::ActionList;
use crate::engine::context::AttackInfo;
use crate::engine::{Blackboard, ObjectPtr, ability::AttackHooks};
use crate::engine::{
    BuffId, EventPool, Fp, HitRangeProvider, PlayerSide, PrecisePeriodicTimer, RangeRef, Reason,
    SelectorRef, TriggerRef, TweenId, UnitClass, UnitEvent, UnitTweens,
};
use crate::math::{DIRECTIONS, EPS, Vec2, norm};
use crate::read::LoadError;
use crate::stage::map::MotionMode;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct Mesh {
    pub points: BTreeMap<MountKind, [f32; 3]>,
    pub clips: BTreeMap<String, MeshClip>,
    pub automatic: Option<MeshClip>,
    /// Mount positions for each MeshAnimator cardinal direction (UP, RIGHT, DOWN, LEFT).
    pub rotation: Option<BTreeMap<MountKind, [[f32; 3]; 4]>>,
}

impl Mesh {
    pub fn timing(&self, key: &str) -> Option<(f32, f32)> {
        self.clips.get(key)?.timing
    }
}

pub(crate) struct MeshClip {
    pub name: Arc<str>,
    pub timing: Option<(f32, f32)>,
    pub moves: Vec<MountKind>,
}

impl MeshClip {
    pub fn start(&self, moved: &mut BTreeMap<MountKind, Arc<str>>) {
        for &kind in &self.moves {
            moved.entry(kind).or_insert_with(|| self.name.clone());
        }
    }
}

/// The face transforms are distinct from the baked sockets. Two faces can name the same transform.
#[derive(Clone)]
pub(crate) struct HitTransforms {
    pub points: [Option<[f32; 3]>; 3],
    pub faces: [usize; 3],
    pub offset: [f32; 3],
    pub applied: bool,
}

/// What a unit needs to be found and hit.
#[derive(Clone)]
pub(crate) struct Body {
    pub radius: f32,
    /// `None` for a unit without a skeleton.
    pub graphic: Option<Graphic>,
    /// The mount points that hang on another node than the skeleton, each with the nodes above it.
    pub elsewhere: Vec<(MountKind, Graphic)>,
    /// SingleSpineAnimator and MultiSpineAnimator ignore vertical facing.
    pub single: bool,
    /// Half of `_switchTime`, the time a turn takes.
    pub half_turn: Fp,
    /// By MountPointType: the baked mount points that no animation moves, that of the front and then that of
    /// the back. Everyone has the one where shots arrive.
    pub mounts: [Option<[[f32; 3]; 2]>; Body::MOUNTS],
    pub hit: Option<HitTransforms>,
}
impl Body {
    /// Every MountPointType, FOOT to SPECIAL_23.
    pub const MOUNTS: usize = 30;

    /// What places a mount point of this kind.
    pub fn frame(&self, kind: MountKind) -> Option<&Graphic> {
        let other = self.elsewhere.iter().find(|(own, _)| *own == kind);
        other.map(|(_, frame)| frame).or(self.graphic.as_ref())
    }
}
/// What each skeleton of a unit plays and shows.
pub(crate) type Spines = Arc<[(Arc<Clips>, Body)]>;

/// What the prefab configures for combat.
#[derive(Clone)]
pub(crate) struct Combat {
    pub root_layer: i32,
    pub tree: Arc<crate::stage::prefab::colliders::Tree>,
    pub modules: Vec<Arc<crate::stage::prefab::colliders::Tree>>,
    pub body: Body,
    pub abilities: Vec<AbilitySpec>,
    pub searches: Arc<Searches>,
    pub modes: Vec<ModeSpec>,
    pub default_mode: usize,
    pub strike: Option<ComponentKey>,
    pub common_radius: f32,
    pub commons: Vec<ComponentKey>,
    pub assigned: Vec<(ComponentKey, Assignment)>,
    /// Those that the data of an enemy have a row for, the most important first (2B8B54C).
    pub enemy_skills: Vec<Arc<super::EnemySkillSpec>>,
    /// Those that its class asks itself, one for each of [`UnitClass::refers`] if its prefab names one.
    pub refers: Vec<Option<ComponentKey>>,
    /// The nodes that its class runs itself.
    pub actions: ActionList,
    pub trait_board: Option<Arc<Blackboard>>,
    pub clips: Clips,
    /// What each skeleton of a MultiSpineAnimator plays and shows, the first that of `clips` and `body`. Empty
    /// for a token, whose preset selects one for good.
    pub spines: Option<Spines>,
    /// FaceSwitcher._defaultLOrR, absent without a switcher.
    pub left: Option<bool>,
    /// `_clearProjectileWhenDead`: what it has launched ends when it leaves.
    pub clears_shots: bool,
}
#[derive(Clone)]
pub(crate) struct ModeSpec {
    pub tile: Option<super::card::TileEdit>,
    pub path_id: i64,
    pub refusal: Option<Refusal>,
    pub combat: Option<ComponentKey>,
    pub attack: Option<ComponentKey>,
    pub trigger: Option<TriggerId>,
    pub display: Option<crate::entity::SelectorId>,
    pub extra_display: Vec<crate::entity::SelectorId>,
    pub generals: Vec<ComponentKey>,
    pub animations: Arc<[super::AnimationHook]>,
    /// The signals of its combat and its attack.
    pub signals: [Option<Arc<str>>; 2],
    pub data: Assignment,
}
/// Why a run cannot execute a mode.
#[derive(Clone, Debug)]
pub(crate) struct Refusal(pub Arc<LoadError>);
/// It is plain text about the export, without the foreign cause that a `Failure::Syntax` carries,
/// and nothing changes it, so a panic cannot leave it half-changed.
impl std::panic::UnwindSafe for Refusal {}
impl std::panic::RefUnwindSafe for Refusal {}

/// BObject.sideType: one side, never a selector or block mask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BattleSide {
    Ally,
    Enemy,
    Neutral,
}

impl BattleSide {
    /// SideType (cs 1022279).
    pub fn from_mask(mask: i32) -> Option<Self> {
        match mask {
            1 => Some(Self::Ally),
            2 => Some(Self::Enemy),
            4 => Some(Self::Neutral),
            _ => None,
        }
    }

    /// SideTypes.ALL_SIDE_MASK.
    pub const ALL: u8 = 7;

    /// Its member of SideType.
    pub const fn bit(self) -> u8 {
        1 << self as u8
    }

    pub fn in_mask(mask: u8) -> impl Iterator<Item = Self> {
        [Self::Ally, Self::Enemy, Self::Neutral]
            .into_iter()
            .filter(move |side| mask & side.bit() != 0)
    }

    /// Layers 268679C–26867DC, indices from Physics2DSettings.
    pub fn layer(self) -> i32 {
        match self {
            Self::Ally => 10,
            Self::Enemy => 9,
            Self::Neutral => 28,
        }
    }

    /// ConvertSideType 2BF7634, table 9ED6DB0: the sides that `side`, a SideType, means for one of this side.
    pub fn convert(self, side: u8) -> u8 {
        let (ally, enemy) = (Self::Ally.bit(), Self::Enemy.bit());
        let opposite = match self {
            Self::Enemy => ally | Self::Neutral.bit(),
            Self::Ally | Self::Neutral => enemy,
        };
        match side {
            1 => self.bit(),
            2 => opposite,
            3 => self.bit() | opposite,
            _ => Self::ALL,
        }
    }
}

/// What the object of a unit keeps for the next time that it comes from its pool: neither Entity.OnReset
/// 27BF880 nor Entity.Init writes these before a talent or the birth can read them. The unit itself has another
/// ID then; whoever refers to the object goes by `object`.
#[derive(Clone, Default)]
pub(crate) struct Kept {
    /// extraSpineControl survives HeightController.Reset (2BA1718).
    pub extra_spine: [f32; 3],
    pub hp: Fp,
    pub es: Fp,
    pub ep: [Fp; ELEMENTS.len() + 1],
    pub max_es_ratio: Fp,
    pub face_to: Vec2,
    pub direction: u8,
    /// UnitAnimator.m_faceSign starts at +1 (right, 26F4704) and survives Reset.
    pub shown_left: bool,
    /// CharacterAnimator.m_forceFaceFront: OnReset 26A5918 does not touch it.
    pub front_only: bool,
    pub holder_position: Option<[f32; 3]>,
    pub hit: Option<HitTransforms>,
    pub mount_sample: Option<MountSample>,
    // 2B68630, 2B69E6C: reusing the object keeps the animator's child transforms.
    pub moved: BTreeMap<MountKind, Arc<str>>,
    pub mesh_direction: Option<u8>,
    pub animation_pairs: BTreeMap<i64, Vec<[String; 2]>>,
    pub animation_excluded: BTreeMap<i64, Vec<String>>,
    pub skins: Vec<Arc<str>>,
    pub parts: Vec<AbilityRef>,
    /// Its raw data, which only the next Init replaces (27BCBF4): the constructor leaves zeros (26FBD38), and no
    /// OnRecycle resets them (27C090C, 2B8D364, 2BCFB74).
    pub attributes: Panel,
    /// Which object it is, for whoever still refers to that itself: the UID of the first unit that it was.
    pub object: u32,
    /// Its side and where it stood.
    pub last: Option<(BattleSide, Vec2)>,
    root_layer: Option<i32>,
}

#[derive(Clone)]
pub(crate) struct Unit {
    pub class: Arc<dyn UnitClass>,
    /// As in [`Kept`].
    pub object: u32,
    pub last_attributes: Panel,
    pub attributes: Attributes,
    /// Entity.inited: Entity.Init has written its HP.
    pub inited: bool,
    pub hp: Fp,
    /// Entity.m_hpRecoverTimer: a point of HP each time.
    pub recovery: PrecisePeriodicTimer,
    /// Entity.m_es: the shield, which takes a loss of HP first.
    pub es: Fp,
    /// Character.m_maxEsRatio: how much of the maximum HP that can be.
    pub max_es_ratio: Fp,
    /// Entity.minusHp: how much it owes beyond its last point of HP, up to this share of the maximum.
    pub minus_hp: Fp,
    pub max_minus_hp_ratio: Fp,
    pub ep: Elements,
    pub sp: Sp,
    pub player_side: PlayerSide,
    /// BObject.mapLayer of an enemy, that of the tile that it has come onto.
    pub map_layer: PlayerSide,
    pub side: BattleSide,
    /// BObject.Init 273BC60 writes side but not GameObject.layer.
    pub root_layer: i32,
    pub body: Option<Body>,
    /// CharacterAnimator.m_forceFaceFront.
    pub front_only: bool,
    pub holder_position: Option<[f32; 3]>,
    pub holder_tween: Option<TweenId>,
    pub combat: Arc<Combat>,
    pub parts: Vec<AbilityRef>,
    pub attached: Vec<AbilityRef>,
    pub prd_counter: i32,
    pub aura_attachments: u32,
    /// m_managedProjectiles of an enemy. That of an operator is with its card.
    pub managed: Vec<ObjectPtr>,
    pub(super) attachments: Vec<Attachment>,
    pub trait_board: Option<Arc<Blackboard>>,
    pub dummy: bool,
    /// What it finds its targets with, and each part of it in the battle.
    pub searches: Arc<Searches>,
    pub ranges: Vec<RangeRef>,
    pub selectors: Vec<SelectorRef>,
    pub attack_tiles: [Option<Arc<[crate::stage::GridPosition]>>; 2],
    pub created: Fp,
    pub triggers: Vec<TriggerRef>,
    /// Who limits from where it can be hit (HitRangeManager, 27C4DA8), by name.
    pub hit_ranges: Vec<(Arc<str>, Arc<dyn HitRangeProvider>)>,
    pub modes: Vec<Mode>,
    /// Index of the current mode. Its abilities are attached, and `replacement`.
    pub mode: usize,
    /// The mode that it returns to when a buff no longer holds another one (2BC7A80).
    pub default_mode: usize,
    /// Character +3E0: the attack of the skill that stands in for the one of the mode.
    pub replacement: Option<Replaced>,
    pub commons: Vec<AbilityRef>,
    pub dynamics: Vec<Dynamic>,
    pub talents: Vec<super::TalentInstance>,
    pub rebirth: super::Rebirth,
    pub attack_hooks: AttackHooks,
    pub attack_override: Option<AbilityRef>,
    pub combat_override: Option<AbilityRef>,
    /// m_nextEscapeTime by Channel (2B73C00, 2B7189C). Enemies use only Combat.
    pub escape: [Fp; 2],
    pub clips: Arc<Clips>,
    pub playback: Option<Playback>,
    /// CurrentAniState stores the resolved request, not the name of a face or a mix intro.
    pub animator_state: Option<(Arc<str>, f32)>,
    pub frozen_animation: Option<(Arc<str>, f32)>,
    pub stopped_bake: Option<Arc<super::Timeline>>,
    pub stopped_spine: Option<Box<super::animation::SpineState>>,
    /// MultiSpineAnimator.m_activeSpineIndex, 0 after each Init (26AEC10), and what the others last played.
    pub spine: usize,
    pub resting: BTreeMap<usize, super::animation::SpineState>,
    /// The last local pose sampled by BakeMuzzleController, even after OnAnimatorStop (2705910).
    pub mount_sample: Option<MountSample>,
    /// First Unity animation to touch each mount's transform chain.
    pub moved: BTreeMap<MountKind, Arc<str>>,
    /// Last cardinal direction written by MeshAnimator._enableRotate (26AC608).
    pub mesh_direction: Option<u8>,
    /// 26B3108 builds the hooker's list at Awake, not on reuse.
    pub animation_pairs: BTreeMap<i64, Vec<[String; 2]>>,
    pub animation_excluded: BTreeMap<i64, Vec<String>>,
    pub skins: Vec<Arc<str>>,
    pub buffs: Buffs,
    pub sp_showed_buff: Option<BuffId>,
    pub sp_countdown: bool,
    /// Entity.m_eventPool.
    pub events: EventPool<UnitEvent>,
    pub dialog_left: Fp,
    /// Both DialogState exits remove the listener but retain the last bundle (2B77B78, 2B9DAAC).
    pub dialog_bundle: Option<Arc<crate::engine::event_pool::AnimBundle>>,
    pub dialog_ear: Option<crate::engine::Listener>,
    /// m_stateMachine.
    pub machine: StateMachine,
    /// Why it leaves, once it does: Entity.finishReason.
    pub finish_reason: Option<Reason>,
    /// m_delayToRecycle: how long it stays an object after that, in seconds.
    pub recycle_delay: f32,
    /// Where it was last told to face (m_currentLOrR, m_currentUOrD); [`Self::pose`] is what shows.
    pub left: bool,
    pub back: bool,
    /// The graphic's inherited side until the first StartSwitch (26A617C).
    initial_left: Option<bool>,
    /// Entity.faceTo +8C, where it was last told to look.
    pub face_to: Vec2,
    /// Entity.m_direction, that of its body: 0 up, 1 right, 2 down or 3 left.
    pub direction: u8,
    /// `_isFixedRotation`: only a forced turn turns it.
    pub fixed: bool,
    pub block: BlockManager,
    /// What its class keeps for itself.
    pub own: States,
    /// PalsyController.m_maxStackCntHolder: the buffs that let it have fewer stacks of palsy.
    pub palsy_limits: Vec<BuffId>,
    /// BObject.isDisappeared.
    pub disappeared: bool,
    /// m_isLocated.
    pub located: bool,
    turn: Option<(Turn, TweenId)>,
}

impl Unit {
    /// UpdateSideAndLayer 273BCE0–273BDD0 explicitly writes both.
    pub fn update_side_and_layer(&mut self, side: BattleSide) {
        self.side = side;
        self.root_layer = side.layer();
    }

    /// GetLayerMask 2BF7AF0 and BelongToLayerMask 268664C.
    pub fn in_layer_mask(&self, sides: u8) -> bool {
        BattleSide::in_mask(sides).any(|s| s.layer() == self.root_layer)
    }

    /// 27BBBF4: re-register at the end of only the selected family lists.
    pub(crate) fn register_attachment(&mut self, entry: Attachment) {
        self.attachments.retain_mut(|other| {
            if other.by == entry.by && other.behaviour == entry.behaviour {
                other.families &= !entry.families;
            }
            other.families != 0
        });
        if entry.families != 0 {
            self.attachments.push(entry);
        }
    }
    /// 27BBEC8 removes this component from all families.
    pub(crate) fn unregister_attachment(&mut self, by: &AbilityRef, behaviour: Option<usize>) {
        self.attachments
            .retain(|e| &e.by != by || e.behaviour != behaviour);
    }
    pub(crate) fn attachment(&self, family: Family, index: usize) -> Option<&Attachment> {
        self.attachments
            .iter()
            .filter(|x| x.families & (1 << family as u32) != 0)
            .nth(index)
    }
    /// What it leaves in its pool from the place `at`.
    pub fn kept(&self, at: Vec2) -> Kept {
        let mut skins = self.skins.clone();
        // 26AF780–84C: OnReset addresses only the current skeleton.
        if let Some(data) = self.clips.6.as_ref().filter(|d| d.reset) {
            let index = self.skin_face();
            skins[index] = data.initial[index].clone();
        }
        Kept {
            extra_spine: [0.; 3],
            hp: self.hp,
            es: self.es,
            ep: self.ep.left,
            max_es_ratio: self.max_es_ratio,
            face_to: self.face_to,
            direction: self.direction,
            // Reset completes a pending turn before resetting the logical side (26A83DC).
            shown_left: self.settled_left(),
            front_only: self.front_only,
            holder_position: self.holder_position,
            hit: self.body.as_ref().and_then(|b| b.hit.clone()),
            mount_sample: self.mount_sample.clone(),
            moved: self.moved.clone(),
            mesh_direction: self.mesh_direction,
            animation_pairs: self.animation_pairs.clone(),
            animation_excluded: self.animation_excluded.clone(),
            skins,
            parts: self.parts.clone(),
            attributes: self.attributes.raw,
            object: self.object,
            last: Some((self.side, at)),
            root_layer: Some(self.root_layer),
        }
    }
    /// What it has of `attribute` now.
    pub fn get(&self, attribute: Attribute) -> Fp {
        self.attributes.get(attribute, &self.buffs)
    }
    /// Attributes.GetValueRoundToInt 2700408.
    pub fn int(&self, attribute: Attribute) -> i32 {
        self.get(attribute).round().as_int()
    }
    pub fn attack_time(&self) -> Fp {
        attack_time(|own| self.get(own))
    }
    pub fn max_hp(&self) -> Fp {
        self.get(Attribute::MaxHp)
    }
    pub fn atk(&self) -> Fp {
        self.get(Attribute::Atk)
    }
    /// Entity.maxMinusHp 27B35BC.
    pub fn max_minus_hp(&self) -> Fp {
        self.max_hp() * self.max_minus_hp_ratio
    }
    /// CalculateElementDamage 2735870: what is left of a damage to an element.
    pub fn resisted_element(&self, damage: Fp) -> Fp {
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let resistance = self.get(Attribute::EpResistance).max(zero);
        let rest = one - resistance * Fp::from_float(0.01);
        (damage * rest.max(zero)).max(damage * Fp::from_float(0.05))
    }
    /// CalculateDamageInternal 2735018 with what `source` penetrates (2734E08, 2734F10).
    pub fn calculate(&self, info: &AttackInfo, source: Option<&Self>) -> Fp {
        let (zero, one) = (Fp::from(0), Fp::from(1));
        let atk = info.final_atk();
        let floor = atk * Fp::from_float(0.05);
        let of_source = |own| source.map_or(zero, |source| source.get(own));
        let left = |own, fixed, share| {
            (self.get(own) - of_source(fixed)).max(zero) * (one - of_source(share))
        };
        let percent = |resistance| {
            let rest = (Fp::from(100) - resistance).max(zero);
            (atk * rest * Fp::from_float(0.01)).max(floor)
        };
        use Attribute::*;
        match info.damage.expect("the attack has a DamageType (2735474)") {
            DamageType::Physical => (atk - left(Def, DefPenetrateFixed, DefPenetrate)).max(floor),
            DamageType::Arts => percent(left(Res, ResPenetrateFixed, ResPenetrate)),
            DamageType::Element => percent(self.get(EpDamageResistance).max(zero)),
            // Nothing of the target reduces it (27350CC).
            DamageType::Pure | DamageType::Heal => atk,
        }
    }
    /// The part of Entity.alive that asks for HP (27AEF5C). It is more than what kills: exactly the
    /// tolerance is neither dead nor alive.
    pub fn has_hp(&self) -> bool {
        self.hp.above(Fp::from(0))
    }
    /// Buff.set_isEnabled 273E4EC of the buff `uid`. Returns whether it acts now, if that has changed.
    pub fn enable(&mut self, uid: u32, on: bool) -> Option<bool> {
        let stopped = self.stops(uid);
        self.buffs.enable(uid, on, stopped)
    }
    /// 2744700-28: whether its state stops the buff `uid` or no longer does so.
    pub fn reconsider(&mut self, uid: u32) -> Option<bool> {
        let stopped = self.stops(uid);
        self.buffs.reconsider(uid, stopped)
    }
    /// The five questions of Buff._UpdateIsEnabledIfNotFinished 273E59C.
    fn stops(&self, uid: u32) -> bool {
        let stoppers = self.buffs.data(uid).map_or(0, |data| data.stoppers);
        flags_in(stoppers).any(|flag| match flag {
            Flag::Stunned => self.stunned(),
            Flag::Levitate => self.attributes.flags.levitates(),
            Flag::GroundBound => self.attributes.flags.is_ground_bound(),
            flag => self.has(flag),
        })
    }
    /// The questions of BuffContainer.NewBuff 274D45C before there is a buff with these `masks`: whether an
    /// anti keeps it away (274DC2C), whether the unit can leave the ground (274DE1C) or be bound to it
    /// (274E00C), and what it has against the `source`. An enemy `walks` by itself or flies, and no one else
    /// does either.
    pub fn takes(&self, masks: &Masks, walks: Option<bool>, source: Option<&Unit>) -> bool {
        let (levitates, bound) = (self.has(Flag::Levitate), self.has(Flag::GroundBound));
        let leaves = |walks| (walks || bound) && (!levitates || masks.has(Flag::ForceLevitate));
        let lands = |walks: bool| (!walks || levitates) && !bound;
        let cancels = |source: &Unit| source.has(Flag::BuffAddCanBeCanceledIfDefense);
        let refused = self.attributes.flags.wards_off(masks.flags)
            || masks.has(Flag::Levitate) && !walks.is_some_and(leaves)
            || masks.has(Flag::GroundBound) && !walks.is_some_and(lands)
            || source.is_some_and(cancels) && self.has(Flag::DefenseBuffAddIfCancelableBuff);
        !refused
    }
    /// Buff._PreprocessDeltaTime 27448A0: how much of its time the buff `uid` loses in an update of `dt`. The
    /// highest resistance to any of its own flags counts (274AA64), and below zero none.
    pub fn buff_time(&self, uid: u32, mut dt: Fp) -> Fp {
        if self.buffs.resistable(uid) {
            let flags = flags_in(self.buffs.masks(uid).flags);
            let resistances = flags.map(|flag| self.buffs.resistance(flag));
            let rest = Fp::from(1) - resistances.fold(Fp::from(0), Fp::max);
            let rest = self.get(Attribute::OneMinusStatusResistance) * rest;
            dt = dt / rest.max(Fp::from_float(0.001));
        }
        if self.buffs.breaks(uid) {
            dt = dt * self.get(Attribute::EpBreakRecoverSpeed);
        }
        if self.buffs.slows(uid) {
            dt = dt * self.get(Attribute::SlowDown);
        }
        dt
    }
    /// Attributes.GetAbnormalFlag 2700480.
    pub fn has(&self, flag: Flag) -> bool {
        self.attributes.flags.has(flag)
    }
    /// Entity.isStunned 27B1394.
    pub fn stunned(&self) -> bool {
        self.has(Flag::Stunned) || self.has(Flag::StunnedNoAmplifyDamage)
    }
    /// Entity.canMove 27B17F4.
    pub fn can_move(&self) -> bool {
        let held = [
            Flag::Unmovable,
            Flag::UnmovablePrivate,
            Flag::Frozen,
            Flag::Levitate,
        ];
        !self.stunned() && !held.into_iter().any(|flag| self.has(flag))
    }
    /// Entity.isDisarmed 27B1714.
    fn disarmed(&self) -> bool {
        self.has(Flag::ForceDisarmed) || self.has(Flag::Disarmed) && !self.has(Flag::Invincible)
    }
    /// Entity.canUseAbility 27B12D8.
    pub fn can_use_ability(&self) -> bool {
        let held = [Flag::Frozen, Flag::Levitate, Flag::Palsying, Flag::Doze];
        !self.stunned() && !held.into_iter().any(|flag| self.has(flag))
    }
    /// Entity.canUseAtkOrCbt 27B167C.
    pub fn can_attack(&self) -> bool {
        self.can_use_ability() && !self.disarmed()
    }
    /// Entity.isInvincible 27B5934.
    pub fn invincible(&self) -> bool {
        self.has(Flag::Invincible) || self.disappeared
    }
    /// Entity.isBlockFree 27B56C0: it cannot be blocked, and blocks no one.
    pub fn block_free(&self) -> bool {
        self.has(Flag::BlockFree)
            || self.has(Flag::Feared)
            || self.has(Flag::Attracted)
            || self.disappeared
    }
    /// Entity.isTargetFree 27B5118, and IsStillTargetFreeWithImmuneFlag 27B5530 if anything is spared.
    pub fn is_target_free(&self, spared: Spared) -> bool {
        use Flag::{Invincible, Invisible, TargetFree, TowerTargetFree};
        let hides = |flag| self.attributes.flags.has_beside(flag, spared);
        let mut hiding = [TargetFree, Invincible, Invisible, TowerTargetFree].into_iter();
        !self.located || self.disappeared || hiding.any(hides)
    }
    /// Whether it holds no enemy: Character.OnTick 2B68DA4-B8, SearchBlockee 2BB1640-64.
    pub fn blocks_none(&self) -> bool {
        self.block_free() || self.stunned()
    }
    /// The part of Entity.OnAttributeDirty 27C383C that concerns nobody else, after a change of
    /// `attribute`, even to the same value.
    pub fn react(&mut self, attribute: Attribute) {
        match attribute {
            Attribute::MaxHp | Attribute::HpRecovery | Attribute::HpRecoveryByMaxHp => {
                self.retime_recovery();
            }
            // One goes on into the other (27C39CC).
            Attribute::MaxEp | Attribute::EpRecovery => {
                let period = ep_period(|own| self.get(own));
                self.ep.timer.retime(period);
            }
            // Read where they are used.
            _ => {}
        }
    }
    /// Gives it the SP of its skill as it is made, before it has any buff.
    pub fn start_sp(&mut self, data: &Recovery) {
        self.sp = Sp::new(Some(data), self.sp_period());
    }
    /// SpController.MarkInvalid.
    pub fn drop_sp(&mut self) {
        self.sp = Sp::new(None, self.sp_period());
    }
    pub fn sp_period(&self) -> Fp {
        sp_period(|own| self.get(own))
    }
    /// 27C3BB8-C38.
    fn retime_recovery(&mut self) {
        let period = hp_period(|own| self.get(own));
        self.recovery.retime(period);
    }
    pub fn new(
        class: Arc<dyn UnitClass>,
        panel: Panel,
        player_side: PlayerSide,
        side: BattleSide,
        combat: Combat,
        kept: Kept,
    ) -> Self {
        let get = |own| panel.get(own);
        Self {
            class,
            object: kept.object,
            last_attributes: kept.attributes,
            inited: false,
            hp: kept.hp,
            recovery: PrecisePeriodicTimer::new(hp_period(get)),
            es: kept.es,
            max_es_ratio: kept.max_es_ratio,
            minus_hp: Fp::from(0),
            max_minus_hp_ratio: Fp::from(0),
            ep: Elements::new(kept.ep, ep_period(get)),
            sp: Sp::new(None, sp_period(get)),
            player_side,
            map_layer: PlayerSide::Default,
            side,
            root_layer: kept.root_layer.unwrap_or(combat.root_layer),
            body: Some(Body {
                hit: kept.hit.or_else(|| combat.body.hit.clone()),
                ..combat.body.clone()
            }),
            front_only: kept.front_only,
            holder_position: kept.holder_position,
            holder_tween: None,
            parts: kept.parts,
            attached: Vec::new(),
            prd_counter: 0,
            aura_attachments: 0,
            managed: Vec::new(),
            attachments: Vec::new(),
            dummy: false,
            trait_board: combat.trait_board.clone(),
            attributes: Attributes::new(panel),
            searches: combat.searches.clone(),
            ranges: Vec::new(),
            selectors: Vec::new(),
            attack_tiles: [None, None],
            created: Fp::from(0),
            triggers: Vec::new(),
            hit_ranges: Vec::new(),
            modes: Vec::new(),
            mode: combat.default_mode,
            default_mode: combat.default_mode,
            replacement: None,
            commons: Vec::new(),
            dynamics: Vec::new(),
            attack_override: None,
            combat_override: None,
            talents: Vec::new(),
            rebirth: Default::default(),
            attack_hooks: AttackHooks::default(),
            clips: Arc::new(combat.clips.clone()),
            playback: None,
            animator_state: None,
            frozen_animation: None,
            stopped_bake: None,
            stopped_spine: None,
            spine: 0,
            resting: BTreeMap::new(),
            // On first use Reset precedes TryInitialize (2BCBCEC, 273BCC4 → 26BADBC).
            mount_sample: kept
                .last
                .and_then(|_| combat.clips.reset_mounts(kept.mount_sample)),
            moved: kept.moved,
            mesh_direction: kept.mesh_direction,
            animation_pairs: kept.animation_pairs,
            animation_excluded: kept.animation_excluded,
            skins: if kept.skins.is_empty() {
                combat
                    .clips
                    .6
                    .as_ref()
                    .map_or_else(Vec::new, |s| s.initial.clone())
            } else {
                kept.skins
            },
            escape: [Fp::default(); 2],
            buffs: Buffs::default(),
            sp_showed_buff: None,
            sp_countdown: false,
            events: EventPool::default(),
            dialog_left: Fp::from(-1),
            dialog_bundle: None,
            dialog_ear: None,
            machine: StateMachine::new(),
            finish_reason: None,
            // 2B87378, 2B69F68.
            recycle_delay: 1.,
            left: combat.left.unwrap_or(kept.shown_left),
            combat: Arc::new(combat),
            back: false,
            initial_left: Some(kept.shown_left),
            face_to: kept.face_to,
            direction: kept.direction,
            fixed: false,
            block: BlockManager::new(0, MotionMode::Walk, false),
            own: States::default(),
            palsy_limits: Vec::new(),
            disappeared: false,
            located: false,
            turn: None,
        }
    }
    fn switch(
        &mut self,
        (left, back): (bool, bool),
        to: u8,
        forced: bool,
        tweens: &mut UnitTweens,
    ) {
        // The sign of its face stays 1 (26F1290, 26A7650).
        let body = self.body.as_ref();
        if body.is_some_and(|body| body.graphic.is_none()) {
            return;
        }
        let old = (self.left, self.back);
        (self.left, self.back) = (left, back);
        if forced || self.initial_left.is_some() || self.combat.left.is_none() {
            self.initial_left = None;
            self.stop_turn(tweens);
        } else if old != (left, back) {
            // It completes the turn before (26A87A4). In its first half that shows the new side at
            // once, since the completed one takes the side of the moment (26A8FC0, 26A92AC).
            let first_half = self.turn.is_some_and(|(turn, _)| turn.from.is_some());
            self.stop_turn(tweens);
            // Without a body nothing shows it.
            self.turn = self.body.as_ref().map(|body| {
                let turn = Turn {
                    from: Some(if first_half { (left, back) } else { old }),
                    clockwise: match to {
                        1 => old.1,
                        3 => !old.1,
                        _ => true,
                    },
                    part: 0.,
                };
                (turn, tweens.start_half_turn(body.half_turn))
            });
        }
    }
    /// Shows the side it was last told to face, without a turn.
    pub fn stop_turn(&mut self, tweens: &mut UnitTweens) {
        if let Some((_, tween)) = self.turn.take() {
            tweens.stop_turn(tween);
        }
    }
    /// A step of the running half (26A8EE4, 26A91A8).
    pub fn show_turn(&mut self, part: f32) {
        if let Some((turn, _)) = &mut self.turn {
            turn.part = part;
        }
    }
    /// The first half shows the new side and starts the second (26A8FC0), after which the graphic is
    /// at rest (26A9284).
    pub fn end_half_turn(&mut self, tweens: &mut UnitTweens) {
        let first = self.turn.take().filter(|(turn, _)| turn.from.is_some());
        self.turn = first.zip(self.body.as_ref()).map(|((turn, _), body)| {
            let turn = Turn {
                from: None,
                part: 0.,
                ..turn
            };
            (turn, tweens.start_half_turn(body.half_turn))
        });
    }
    /// The radius of its trigger collider.
    #[cfg(test)]
    pub(crate) fn body_radius(&self) -> f32 {
        self.body.as_ref().map_or(0., |body| body.radius)
    }
    fn skin_face(&self) -> usize {
        if self.skins.len() == 1 {
            0
        } else {
            self.animation_face()
        }
    }
    /// 3217970 tests the active face; 26A64C0 and 26C4D6C then set all faces.
    pub(crate) fn set_spine_skin(&mut self, key: &str, fail_if_unchanged: bool) -> bool {
        let Some(data) = &self.clips.6 else {
            return false;
        };
        if key.is_empty() || fail_if_unchanged && &*self.skins[self.skin_face()] == key {
            return false;
        }
        let Some(name) = data.keys.iter().find(|k| k.as_ref() == key) else {
            return false;
        };
        self.skins.fill(name.clone());
        true
    }
    // 26B8408/450, 2705910: Spine clears its track, the bake remembers which face stopped.
    pub(crate) fn stop_animation(&mut self) -> Option<(Arc<str>, f32)> {
        if let Some(mut play) = self.playback.take() {
            *play.spine.track() = Default::default();
            self.stopped_spine = Some(Box::new(play.spine));
            self.stopped_bake = Some(play.face);
        }
        self.animator_state.take()
    }
    /// CharacterAnimator._SetFlyHitOffset 26A6F60–7030: visit front and back even if shared.
    pub(crate) fn set_fly_hit(&mut self, apply: bool) {
        let Some(hit) = self.body.as_mut().and_then(|b| b.hit.as_mut()) else {
            return;
        };
        if hit.applied == apply {
            return;
        }
        for &face in &hit.faces[..2] {
            if let Some(point) = &mut hit.points[face] {
                for (value, delta) in point.iter_mut().zip(hit.offset) {
                    *value += if apply { delta } else { -delta };
                }
            }
        }
        hit.applied = apply;
    }
    /// What its animator shows of it.
    pub fn animation_face(&self) -> usize {
        if self.clips.three() && parse_direction(self.face_to, 0.25) == 2 {
            2
        } else {
            usize::from(self.pose().back)
        }
    }
    fn settled_left(&self) -> bool {
        self.initial_left.unwrap_or(self.left)
    }
    pub fn pose(&self) -> Pose {
        let turn = self.turn.map(|(turn, _)| turn);
        let shown = turn.and_then(|turn| turn.from);
        let (left, back) = shown.unwrap_or((self.settled_left(), self.back));
        Pose {
            left,
            back,
            turn,
            holder: self.holder_position,
        }
    }
    /// SingleSpineAnimator.OnFaceChanged (26B4C28, 26F2E00) compares the direction as given. Every
    /// caller passes a unit vector or one longer than 0.2, so a mostly horizontal one always turns.
    pub fn look(&mut self, to: Vec2, forced: bool, tweens: &mut UnitTweens) {
        if let Some(mesh) = self.clips.mesh() {
            // 26F2EB4, 26AC608: MeshAnimator replaces the pivot's localRotation immediately.
            if mesh.rotation.is_some() {
                self.mesh_direction = Some(mesh_direction(to));
            }
            return;
        }
        if to.0.abs() > 0.05 {
            let left = to.0 < 0.;
            self.switch((left, false), if left { 3 } else { 1 }, forced, tweens);
        }
    }
    /// The entry `mode`, if the unit has it and is in another one. SwitchMode does nothing for any
    /// other index (2BC7A1C-30) and for the current mode, whichever index names it (2BC7750-70).
    pub fn other_mode(&self, mode: usize) -> Option<&ModeSpec> {
        let modes = &self.combat.modes;
        let next = modes.get(mode)?;
        (next.path_id != modes[self.mode].path_id).then_some(next)
    }
    pub fn mode_index(&self) -> usize {
        let modes = &self.combat.modes;
        modes
            .iter()
            .position(|m| m.path_id == modes[self.mode].path_id)
            .unwrap()
    }
    /// Entity.baseForceLevel 27B4A7C.
    pub(crate) fn force_level(&self) -> i32 {
        self.int(Attribute::BaseForceLevel)
    }
    /// Enemy.massLevel 2B7A954.
    pub(crate) fn mass_level(&self) -> i32 {
        self.int(Attribute::MassLevel)
    }
    /// Entity.tauntLevel 27B49F0.
    pub fn taunt(&self) -> i32 {
        self.int(Attribute::TauntLevel)
    }
}

#[derive(Clone)]
pub(crate) struct Character {
    pub unit: Unit,
    /// Stable index of the converted data, unrelated to the position of a card in the hand.
    pub data: usize,
    pub card_uid: u32,
    pub deploy_cost: i32,
    pub post_cost_handled: bool,
    pub occupied: Vec<crate::stage::GridPosition>,
    pub refund: f32,
    pub allow_refund: bool,
    pub motion: crate::stage::map::MotionMode,
    pub idle_locks: std::collections::BTreeSet<String>,
    pub raise_refund_cap: bool,
    pub category: i32,
    pub build_condition: super::card::Deployment,
    pub deck_grants: Vec<super::card::Grant>,
    pub advanced_build: i32,
    pub stock: i32,
    pub hit_tiles: Vec<crate::stage::GridPosition>,
    pub sp_group: Option<usize>,
    /// Original volume; the card can waive it without changing it (2B5C134).
    pub volume: i32,
    pub dont_occupy: bool,
    pub manual: bool,
    pub free: bool,
    pub predefined: bool,
    pub born_override: Fp,
    /// The time it was built (Character +3B8).
    pub built_at: Fp,
    /// Its hatred without taunt, as of when it was built or its taunt level last changed.
    pub built_hatred: Fp,
    pub tile: crate::stage::GridPosition,
    /// BornState.m_remainingTime.
    pub born_remaining: Fp,
    pub height: f32,
    /// Character +524; ctor 2B6FC2C and OnRecycle 2B687D4 reset this independently of the transform.
    pub last_tile_height: f32,
    /// `None` for a member without one.
    pub skill: Option<Skill>,
}
/// MapUtil.ParseDirection (2BFEB54): 0 up, 1 right, 2 down or 3 left, the first of the nearest.
/// `sideways` favours right and left.
pub(crate) fn parse_direction(to: Vec2, sideways: f32) -> u8 {
    let (x, y) = norm(to);
    let mut nearest = (y, 0);
    for (dot, direction) in [(sideways + x, 1), (-y, 2), (sideways - x, 3)] {
        if dot > nearest.0 {
            nearest = (dot, direction);
        }
    }
    nearest.1
}

/// UnitAnimator.OnFaceChanged (26F2EB4) → MapUtil.ParseDirection (2BFEB54).
fn mesh_direction(to: Vec2) -> u8 {
    match parse_direction(to, 0.) {
        d @ (1 | 3) => d,
        _ if to.0 < -0.05 => 3,
        _ if to.0 > 0.05 => 1,
        d => d,
    }
}

impl Character {
    // 2BC3274–B4: tagged traps ignore SetHeight after initialization.
    pub(crate) fn set_height(&mut self, height: f32, init: bool) {
        let locked = self.unit.class.token_data().is_some_and(|t| {
            t.trap
                && t.filter_tags
                    .iter()
                    .any(|tag| tag == "is_height_unchangeable_trap")
        });
        if init || !locked {
            self.height = height;
        }
    }

    /// Character.States.State.
    pub(crate) const IDLE: i32 = 1;
    pub(crate) const ATTACK: i32 = 2;
    pub(crate) const COMBAT: i32 = 3;
    pub(crate) const SKILL: i32 = 4;
    pub(crate) const STUN: i32 = 5;
    pub(crate) const DEAD: i32 = 6;
    pub(crate) const BORN: i32 = 7;
    pub(crate) const DYING: i32 = 11;
    pub(crate) const DISAPPEAR: i32 = 8;
    pub(crate) const FROZEN: i32 = 9;
    pub(crate) const REBORN: i32 = 10;
    pub(crate) const DIALOG: i32 = 12;
    pub(crate) const DOZE: i32 = 13;

    /// Character.UpdateHatred 2B65E74, constants 2B6FD9C-CC: a later one has more, and each taunt
    /// level outweighs that. `count` is how many have been built in this frame so far.
    pub fn built_hatred(count: i32, time: Fp) -> Fp {
        (Fp::from(count) + time * Fp::from(1000)).clamp(Fp::from(0), Self::TAUNT_GAP)
    }
    const TAUNT_GAP: Fp = Fp::from_float(3e8);
    pub fn hatred(&self) -> Fp {
        self.built_hatred + Fp::from(self.unit.taunt()) * Self::TAUNT_GAP
    }

    /// ShouldSwitchToAbnormalState 2B70AF4: the state that its flags ask for. It is the same one while it
    /// holds.
    pub fn abnormal_state(&self) -> Option<i32> {
        if self.unit.has(Flag::Doze) {
            Some(Self::DOZE)
        } else if self.unit.stunned() {
            Some(Self::STUN)
        } else {
            self.unit.has(Flag::Frozen).then_some(Self::FROZEN)
        }
    }
    /// The direction of its deployment.
    pub fn deployment(&self) -> Vec2 {
        DIRECTIONS[usize::from(self.unit.direction)]
    }
    /// Where Character.OnBorn turns it (2B698D0-2B699F0): up and down lean to the side of `starts`. Without
    /// one the forced turn uses the logical side.
    pub fn born_facing(&self, starts: Option<Ordering>) -> Vec2 {
        let (x, y) = self.deployment();
        match starts {
            Some(side) if x == 0. => norm((f32::from(side as i8) * 0.5, y)),
            _ => (x, y),
        }
    }
    /// Whether its animator is a CharacterAnimator with a front and a back.
    pub fn has_two_faces(&self) -> bool {
        !self.unit.combat.body.single && self.unit.clips.mesh().is_none()
    }
    /// CharacterAnimator.OnFaceChanged (26A5E8C, 26A60F0). A cast that looks sideways keeps the
    /// front or back (26A84B4); an idle or forced turn has the back only for up (26A8564-74,
    /// 26A6188-98).
    pub fn look(&mut self, to: Vec2, forced: bool, idle: bool, tweens: &mut UnitTweens) {
        if !self.has_two_faces() {
            return self.unit.look(to, forced, tweens);
        }
        let left = match parse_direction(to, 0.) {
            1 => false,
            3 => true,
            // MathUtil.LT and GT of floats (99EA7B8, 99EA740).
            _ if to.0.abs() > 0.2 + EPS => to.0 < 0.,
            _ => self.unit.left,
        };
        // 26A5EEC: the flag replaces the four-way direction by the side.
        let direction = match self.unit.front_only {
            true if left => 3,
            true => 1,
            false => parse_direction(to, 0.25),
        };
        let back = match direction {
            0 => true,
            1 | 3 if !(forced || idle) => self.unit.back,
            _ => false,
        };
        self.unit.switch((left, back), direction, forced, tweens);
    }

    pub fn state(&self) -> i32 {
        self.unit.machine.current()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// A unit with these attributes.
    fn unit(own: &[(Attribute, i32)]) -> Unit {
        let mut panel = Panel([0; Panel::LEN]);
        panel.set(Attribute::MaxHp, Fp::from(1));
        for &(attribute, value) in own {
            panel.set(attribute, Fp::from(value));
        }
        let class = Arc::new(crate::parts::unit::enemy::EnemyClass);
        let combat = Combat {
            root_layer: BattleSide::Enemy.layer(),
            tree: Arc::default(),
            modules: vec![],
            body: Body {
                radius: 0.1,
                graphic: Some(Graphic::upright([1.; 3])),
                elsewhere: Vec::new(),
                single: true,
                half_turn: Fp::from(1),
                mounts: [None; Body::MOUNTS],
                hit: None,
            },
            abilities: vec![],
            searches: Arc::default(),
            modes: vec![],
            assigned: vec![],
            refers: vec![],
            actions: ActionList::default(),
            enemy_skills: Vec::new(),
            trait_board: None,
            clips: Clips::default(),
            spines: None,
            default_mode: 0,
            strike: None,
            common_radius: -1.,
            commons: vec![],
            left: Some(false),
            clears_shots: false,
        };
        Unit::new(
            class,
            panel,
            PlayerSide::Default,
            BattleSide::Enemy,
            combat,
            Kept::default(),
        )
    }
    /// What an attack of `atk` comes to, times 42949672 for the types with a percentage.
    #[test]
    fn each_damage_type_has_its_formula() {
        use Attribute::*;
        use DamageType::*;
        let foe = unit(&[(Def, 80), (Res, 80), (EpDamageResistance, 15)]);
        let by = unit(&[(DefPenetrateFixed, 20), (ResPenetrateFixed, 20)]);
        let mut sharp = by.clone();
        sharp.overwrite(DefPenetrate, Fp::from_float(0.25));
        sharp.overwrite(ResPenetrate, Fp::from_float(0.25));
        let info = |damage| AttackInfo::new(Fp::from(190), damage, Fp::from(1));
        let percent = |rest: i64| Fp::from_raw(190 * rest * 42_949_672);
        // The fixed part goes first (2735190-27351F0).
        for (damage, by, expected) in [
            (Physical, None, Fp::from(110)),
            (Physical, Some(&by), Fp::from(130)),
            (Physical, Some(&sharp), Fp::from(145)),
            (Arts, None, percent(20)),
            (Arts, Some(&sharp), percent(55)),
            (Element, Some(&sharp), percent(85)),
            (Pure, Some(&sharp), Fp::from(190)),
            (Heal, Some(&sharp), Fp::from(190)),
        ] {
            assert_eq!(foe.calculate(&info(damage), by), expected, "{damage:?}");
        }
        // More than there is heals nobody.
        let bare = unit(&[(Def, 10), (Res, 10)]);
        assert_eq!(bare.calculate(&info(Physical), Some(&by)), Fp::from(190));
        assert_eq!(bare.calculate(&info(Arts), Some(&by)), percent(100));
    }
    /// 100-p57-t battle 0, #16384 and #16501, and prep M2: 5 percent at least, of the types that something
    /// reduces.
    #[test]
    fn a_hit_does_a_twentieth_at_least() {
        let raw = |atk: i32, damage, own: &[(Attribute, i32)]| {
            let info = AttackInfo::new(Fp::from(atk), damage, Fp::from(1));
            unit(own).calculate(&info, None).raw_value()
        };
        use Attribute::{Def, Res};
        use DamageType::{Arts, Physical};
        assert_eq!(raw(251, Physical, &[]), 1_078_036_791_296);
        assert_eq!(raw(190, Physical, &[(Def, 347)]), 40_802_189_920);
        assert_eq!(raw(130, Physical, &[(Def, 227)]), 27_917_287_840);
        assert_eq!(raw(190, Arts, &[(Res, 20)]), 652_835_014_400);
        assert_eq!(raw(190, Arts, &[(Res, 100)]), 40_802_189_920);
        assert_eq!(raw(500, Arts, &[(Res, 30)]), 1_503_238_520_000);
    }
    /// GetFinalAtk 27354B4: the addition counts from a scale above the tolerance on, and nothing goes below
    /// zero.
    #[test]
    fn an_addition_needs_a_scale() {
        for (scale, addition, expected) in [(42_949, 7, 0), (42_950, 7, 0), (42_951, 7, 7)] {
            let info = AttackInfo {
                addition: Fp::from(addition),
                ..AttackInfo::new(Fp::from(0), DamageType::Pure, Fp::from_raw(scale))
            };
            assert_eq!(info.final_atk(), Fp::from(expected), "{scale}");
        }
        let info = AttackInfo::new(Fp::from(-5), DamageType::Pure, Fp::from(1));
        assert_eq!(info.final_atk(), Fp::from(0));
    }
}
