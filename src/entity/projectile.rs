//! A projectile in the object table. `engine::battle::projectile` runs it; nothing here has a flow.
use super::{AbilityPtr, Attachments, BattleSide, BuffData, States};
use crate::engine::action::ActionList;
use crate::engine::projectile::{ProjectileClass, ProjectilePart};
use crate::engine::{BoardRef, BuffId, CoroutineHost, Fp, InstanceId, ObjectPtr, PlayerSide};
use crate::math::Vec2;
use crate::stage::GridPosition;
use std::sync::Arc;

/// Projectile.Event (cs 794996), by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProjectileEvent {
    HitObject,
    Reached,
    HitTile,
    Stop,
    Eliminate,
    Born,
    Trigger,
}
impl ProjectileEvent {
    pub const ALL: [Self; 7] = [
        Self::HitObject,
        Self::Reached,
        Self::HitTile,
        Self::Stop,
        Self::Eliminate,
        Self::Born,
        Self::Trigger,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::HitObject => "ON_HIT_OBJECT",
            Self::Reached => "ON_REACHED_TARGET",
            Self::HitTile => "ON_HIT_TILE",
            Self::Stop => "ON_PROJECTILE_STOP",
            Self::Eliminate => "ON_PROJECTILE_ELIMINATE",
            Self::Born => "ON_PROJECTILE_BORN",
            Self::Trigger => "ON_PROJECTILE_TRIGGER",
        }
    }
}

/// Projectile.OuterAdjustable (cs 794792): `None` is AUTOMATIC.
pub(crate) type Adjustable = Option<bool>;

/// Projectile.ActionController (cs 794905) as the prefab has it.
#[derive(Clone, Debug)]
pub(crate) struct Controller {
    pub detach_on_leave: bool,
    pub detach_on_stop: bool,
    pub only_trace: bool,
    pub once: bool,
    pub no_buffs: bool,
    pub no_attachments: bool,
    pub own_board: bool,
    /// `_extraBuffsInTheEnd` with the three switches that say when they come and go.
    pub closing: Arc<[Arc<BuffData>]>,
    pub closing_on_hit: bool,
    pub closing_on_reach: bool,
    pub detach_closing: bool,
}

/// The fields of Projectile itself (cs 794758).
#[derive(Clone, Debug)]
pub(crate) struct BaseFields {
    /// Projectile.Type (cs 794783): DEFAULT or ALCHEMY_UNIT.
    pub kind: u8,
    pub delay: f32,
    pub delay_key: Option<Arc<str>>,
    pub keep: f32,
    /// Whether it has a `_mainEffect`: without one nobody can slow or eliminate it (29E5F7C, 29ED928).
    pub main: Option<Arc<str>>,
    pub fix_left: bool,
    pub reached_event: bool,
    /// `_stopGraphicProjectileWhenClearMainEffect`: ClearMainEffectIfNot 29EBBD0 also stops the graphic half.
    pub stops_graphic: bool,
    /// `_clearMainEffectWhenReached`: the first arrival already does so (29EC7A0).
    pub clears_on_reach: bool,
    pub eliminatable: Adjustable,
    pub adjustable: Adjustable,
    pub managed: bool,
    pub repeat: bool,
    pub controller: Controller,
}

/// A prefab, which all projectiles of its key share.
#[derive(Clone, Debug)]
pub(crate) struct ProjectileData {
    pub tree: Arc<crate::stage::prefab::colliders::Tree>,
    pub name: &'static str,
    pub key: Arc<str>,
    pub class: Arc<dyn ProjectileClass>,
    pub has_body: bool,
    pub base: BaseFields,
    /// In the order of the components.
    pub shape_nodes: Vec<usize>,
    pub parts: Vec<(&'static str, Arc<dyn ProjectilePart>)>,
}

/// Projectile.Behaviour in a battle.
#[derive(Clone)]
pub(crate) struct Part {
    pub class: Arc<dyn ProjectilePart>,
    /// behaviourUniqueId, the second key of the queue of contacts (29EE4DC).
    pub uid: u32,
    pub own: States,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PartRef {
    pub projectile: InstanceId,
    pub index: usize,
}

/// Projectile.ActionController in a battle. Its lists are its own, their nodes are shared.
#[derive(Clone)]
pub(crate) struct Payload {
    pub board: BoardRef,
    pub buffs: Vec<Arc<BuffData>>,
    pub attachments: Attachments,
    pub actions: [ActionList; ProjectileEvent::ALL.len()],
    /// What it has put on whom, and which of the closing ones.
    pub given: super::Dictionary<ObjectPtr, Vec<BuffId>>,
    pub closing: super::Dictionary<ObjectPtr, Vec<BuffId>>,
    /// How often it has put its buffs on somebody.
    pub times: u32,
}

/// MountPointType (cs 762210), by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct MountKind(pub u8);
impl MountKind {
    pub const HIT: Self = Self(1);
    pub const GROUND: Self = Self(7);
}

/// ILocatable. Whoever flies to a fixed place has no target to trace (29E5B10).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Aim {
    None,
    Unit(ObjectPtr),
    Mount(ObjectPtr, MountKind),
    /// Entity.hitMountPoint keeps the face transform chosen at lookup (27B2328).
    FaceHit(ObjectPtr, usize),
    Tile(GridPosition),
    /// Another projectile, which is followed and not traced.
    Shot(ObjectPtr),
    Fixed([f32; 3]),
    /// A FixedPosition with an explicit faceTo (27CC1A4).
    Directed([f32; 3], Vec2),
}

#[derive(Clone)]
pub(crate) struct Projectile {
    pub data: Arc<ProjectileData>,
    pub ranges: Vec<(Arc<dyn crate::engine::RangeClass>, crate::engine::RangeRef)>,
    /// A graphic never resolves the actions of its partner (29E6B3C).
    pub only_graphic: bool,
    pub graphic: ObjectPtr,
    pub logic: ObjectPtr,
    pub own: States,
    pub side: BattleSide,
    pub player: PlayerSide,
    pub source: ObjectPtr,
    /// m_sourceMapPos.
    pub source_at: Vec2,
    /// m_startMapPos (29E3E74, 29E4DDC, 29E5558), before the entity rounds its position.
    pub start_at: Vec2,
    pub ability: Option<AbilityPtr>,
    /// damageMissFlag, which the entry with an explicit source leaves as the last flight had it.
    pub missed: bool,
    pub trace: Option<ObjectPtr>,
    pub trace_at: Option<Vec2>,
    pub payload: Payload,
    /// Shared by lanes of one volley, never copied with the payload of a parent projectile.
    pub shared_board: Option<BoardRef>,
    pub callbacks: [Vec<crate::engine::projectile::ShotCallback>; ProjectileEvent::ALL.len()],
    pub time: Fp,
    pub life: Fp,
    pub limit: i32,
    pub keep: Fp,
    pub stopped: bool,
    pub eliminated: bool,
    pub reached: bool,
    pub forced: bool,
    pub count: i32,
    /// m_targetsAlreadyHit: until when each is not hit again; below zero is for good.
    pub hits: Vec<(ObjectPtr, Fp)>,
    pub position: [f32; 3],
    /// Square to its flight in the plane, a unit vector: where the x axis of its body points.
    pub facing: Vec2,
    /// What is left of that axis in the plane, seen from `facing`: all of it unless a camera turns the body.
    pub across: Vec2,
    /// How much of the y axis of its body is left in the plane.
    pub tilt: f32,
    /// Its object, on which its waits run while it is active.
    pub host: CoroutineHost,
    pub parts: Vec<Part>,
    /// m_behavioursInited.
    pub ready: bool,
    pub movement: Option<usize>,
    pub scales: Vec<Fp>,
    pub adjustable: bool,
    pub eliminatable: bool,
}
impl Projectile {
    /// _CalculateFinalMoveScale 29DE968.
    pub fn move_scale(&self) -> Fp {
        self.scales.iter().fold(Fp::from(1), |all, &by| all * by)
    }
    /// timeRatio 29E2EE4.
    pub fn time_ratio(&self) -> f32 {
        let (zero, one) = (Fp::from(0), Fp::from(1));
        if self.life.near(zero) {
            return 1.;
        }
        (self.time / self.life).max(zero).min(one).as_float()
    }
}
/// What a projectile leaves in its pool for the next one of its key, as nothing resets it (29E59E0).
#[derive(Clone)]
pub(crate) struct Spare {
    pub parts: Vec<Part>,
    pub own: States,
    pub missed: bool,
    pub host: CoroutineHost,
}
