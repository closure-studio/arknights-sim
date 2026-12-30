//! Data read from a unit prefab, also used without a card by direct and preset builds.
use super::BattleSide;
use crate::engine::{BattleController, Blackboard, CardRef, Fp, ObjectPtr, Panel};

/// DeckAura callbacks run under the deck lock (278AEA4/278B638).
pub(crate) trait DeckAura:
    Send + Sync + std::panic::RefUnwindSafe + std::panic::UnwindSafe
{
    fn group(&self) -> &str;
    fn priority(&self) -> i32 {
        0
    }
    fn enable(&self, b: &mut BattleController);
    fn disable(&self, _: &mut BattleController) {}
    fn dirty(&self, b: &mut BattleController);
}
pub(crate) type Aura = std::sync::Arc<dyn DeckAura>;

pub(crate) trait DeckModifier {
    fn price_first(&self) -> bool;
    fn priority(&self, board: &Blackboard) -> Option<i32>;
    fn init(&self, board: &Blackboard, init: &mut DeckInit);
    fn apply(
        &self,
        b: &mut BattleController,
        source: CardRef,
        target: CardRef,
        spec: &super::TalentSpec,
    );
}
#[derive(Default)]
pub(crate) struct DeckInit {
    pub initial: i32,
    pub cap: Option<Fp>,
    minimum: i32,
    extremes: std::collections::BTreeMap<String, i32>,
}
impl DeckInit {
    /// Deck.ProcessDeckModifier 2785D90: an unseen key starts with this value, not zero.
    pub fn add_min(&mut self, key: Option<&str>, max: bool, n: i32) {
        let Some(key) = key else {
            self.minimum += n;
            return;
        };
        let old = self.extremes.entry(key.into()).or_insert(n);
        *old = if max { n.max(*old) } else { n.min(*old) };
    }
    pub fn minimum(&self) -> i32 {
        self.minimum + self.extremes.values().sum::<i32>()
    }
}
use std::collections::BTreeSet;

/// ProjectileReplaceEntry stores both keys explicitly (27A85DC/8604).
#[derive(Clone, Debug)]
pub(crate) struct ShotPair {
    pub logic: String,
    pub graphic: String,
    pub muzzle: super::MountKind,
    pub skin_logic: bool,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Deployment {
    pub buildable: i32,
    pub advanced: i32,
    pub manual_type: Option<i32>,
    pub ignore_types: i32,
    pub dynamic_mask: i32,
    pub tile_key: Option<String>,
    pub extra_range: Option<String>,
    pub occupy: i32,
    pub needs_target: bool,
    pub need_specify_direction: bool,
    pub try_overlap: bool,
    pub overlap: Overlap,
    pub overlap_direction: bool,
    pub overlap_state: Option<CardState>,
    pub forbid_walk: bool,
    pub allow_walk_in_host: bool,
    pub in_host: bool,
    pub outside_host: bool,
    pub host_ability: Option<String>,
    pub real_born: bool,
    pub override_born: Fp,
    pub specific_die: bool,
    pub fixed: bool,
    pub refund_cap: f32,
    pub conditions: Vec<crate::parts::tile::Condition>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Overlap {
    pub priority: i32,
    pub ids: Option<Vec<String>>,
    pub excluded: Vec<String>,
    pub professions: Option<i32>,
    pub linked: bool,
    pub any: bool,
    pub disabled: bool,
    pub sources: Vec<String>,
    pub uids: Vec<u32>,
    pub denied: BTreeSet<String>,
}
impl Overlap {
    /// 2BF20D0–22EC: remove only one registration, even for the same source.
    pub fn source(&mut self, key: &str, uid: u32, remove: bool) {
        fn change<T: PartialEq>(v: &mut Vec<T>, x: T, remove: bool) {
            if !remove {
                v.push(x);
            } else if let Some(i) = v.iter().position(|k| *k == x) {
                v.remove(i);
            }
        }
        if uid != 0 {
            change(&mut self.uids, uid, remove);
        } else if !key.is_empty() {
            change(&mut self.sources, key.to_owned(), remove);
        }
    }
    pub fn accepts(&self, key: &str, uid: u32, profession: i32, linked: bool) -> bool {
        if self.disabled || self.denied.contains(key) || self.excluded.iter().any(|id| id == key) {
            return false;
        }
        // 2BF0814–840 seeds the accumulator with relationship && OR, not a fold identity.
        let mut allowed = self.linked && linked && self.any;
        for hit in [
            (self.ids.is_some() || !self.sources.is_empty() || !self.uids.is_empty()).then(|| {
                self.ids
                    .iter()
                    .flatten()
                    .chain(&self.sources)
                    .any(|id| id == key)
                    || self.uids.contains(&uid)
            }),
            self.professions.map(|m| m & profession != 0),
        ]
        .into_iter()
        .flatten()
        {
            allowed = if self.any {
                allowed || hit
            } else {
                allowed && hit
            };
        }
        allowed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    Default,
    Unique,
    Queued,
}
/// The record belongs to a mode, not the token prefab as a whole.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct TileEdit {
    pub buildable: Option<i32>,
    pub passable: Option<u8>,
    pub obstacle: bool,
    pub advanced: i32,
    pub rewrite_advanced: bool,
    pub highland: Option<bool>,
    pub rewrite_height: bool,
    pub height: Option<f32>,
    pub category_changed: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct TokenData {
    pub no_tile_buff: bool,
    pub policy: Policy,
    pub side: BattleSide,
    pub infinite: bool,
    pub recharge_once: bool,
    pub hidden: bool,
    pub ignore_excluded: bool,
    pub initial: i32,
    pub rally: bool,
    pub category: i32,
    pub rewrite: bool,
    pub rewrite_all: bool,
    pub height_only: bool,
    pub height_by_self: bool,
    pub allow_block: bool,
    pub sync_sp: bool,
    pub resource: bool,
    pub trap: bool,
    pub filter_tags: Vec<String>,
    pub offset: crate::stage::GridPosition,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum CardState {
    None,
    Ready,
    Using,
    Respawning,
    Queuing,
}

type RawPrice = fn(&Card, Fp, Fp, Option<(i32, i32)>) -> i32;
#[derive(Clone, Copy)]
pub(crate) struct CardClass {
    pub policy: fn(Option<&TokenData>) -> Policy,
    pub price: RawPrice,
}
/// Components resolved when the card's runtime data is assigned (2B5FDD4). Each mode creates its own graph.
#[derive(Clone)]
pub(crate) struct DynamicAbility {
    pub tree: std::sync::Arc<crate::stage::prefab::colliders::Tree>,
    pub name: std::sync::Arc<str>,
    pub graph: std::sync::Arc<[super::AbilitySpec]>,
    pub root: super::ComponentKey,
    pub data: super::Assignment,
    pub at_root: bool,
}
#[derive(Clone, Default)]
pub(crate) struct CardAssignment {
    pub talents: Option<Vec<Option<super::TalentSpec>>>,
    pub dynamics: Vec<DynamicAbility>,
}
#[derive(Clone)]
pub(crate) struct Hold {
    pub class: std::sync::Arc<dyn HoldClass>,
    pub state: Box<dyn super::PartState>,
}
pub(crate) trait HoldClass:
    Send + Sync + std::panic::RefUnwindSafe + std::panic::UnwindSafe
{
    fn tick(
        &self,
        b: &mut crate::engine::BattleController,
        c: crate::engine::CardRef,
        state: &mut dyn std::any::Any,
        dt: Fp,
    );
}
#[derive(Clone)]
pub(crate) struct Card {
    pub holds: Vec<Hold>,
    pub assignment: Option<std::sync::Arc<CardAssignment>>,
    pub managed: Vec<ObjectPtr>,
    pub class: CardClass,
    pub policy: Policy,
    pub data: usize,
    pub snapshot: Panel,
    pub before_hand: Panel,
    pub state: CardState,
    pub period: Fp,
    pub timer_period: Fp,
    pub add_count: bool,
    pub condition: Deployment,
    pub ignore_respawning: bool,
    pub invalid: bool,
    pub remaining: Option<Fp>,
    pub finishes: u32,
    pub deployed: i32,
    pub stock: i32,
    pub max_deploy: i32,
    pub max_stack: i32,
    pub queued: i32,
    pub recharged: i32,
    pub reasons: BTreeSet<String>,
    pub host_present: bool,
    pub excluded: bool,
    pub ignore_limit: bool,
    pub stopped: bool,
    pub disabled: bool,
    pub scale: Fp,
    pub delta: i32,
    pub cap_offset: Fp,
    pub combo: bool,
    pub combo_unchanged: bool,
    pub advance: i32,
    pub buffs: Vec<CardBuff>,
    pub grants: Vec<Grant>,
    pub base: Deployment,
    pub origin_cost: i32,
}
#[derive(Clone)]
pub(crate) struct Grant {
    pub key: String,
    pub given: super::AbilityBuff,
    pub in_hand: bool,
    pub off_hand: bool,
    pub next: bool,
    pub ignore_special: bool,
    pub on_switch: bool,
}
#[derive(Clone)]
pub(crate) struct CardBuff {
    pub checker: Option<fn(&BattleController, CardRef, crate::stage::GridPosition) -> bool>,
    pub key: String,
    pub board: Blackboard,
    pub ratio: bool,
    pub owner: ObjectPtr,
    pub stack_key: String,
    pub advance: i32,
    pub uid: Option<u32>,
    pub source: Option<crate::engine::BuffId>,
    pub life: Lifetime,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lifetime {
    Immediate,
    Next,
    Limited(Fp),
    Source(crate::engine::BuffId),
    Sync(crate::engine::BuffId),
    Permanent,
    AllNext,
}
