//! Data read from a unit prefab, also used without a card by direct and preset builds.
use super::BattleSide;
use crate::engine::{BattleController, Blackboard, CardRef, Fp, ObjectPtr, Panel};

pub(crate) trait DeckModifier {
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
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Deployment {
    pub buildable: i32,
    pub advanced: i32,
    pub manual_type: Option<i32>,
    pub ignore_types: i32,
    pub tile_key: Option<String>,
    pub extra_range: Option<String>,
    pub occupy: i32,
    pub needs_target: bool,
    pub try_overlap: bool,
    pub overlap: Overlap,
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
    pub conditions: Vec<TileCondition>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Overlap {
    pub priority: i32,
    pub ids: Option<Vec<String>>,
    pub excluded: Vec<String>,
    pub professions: Option<i32>,
    pub linked: bool,
    pub any: bool,
}
impl Overlap {
    pub fn accepts(&self, key: &str, profession: i32, linked: bool) -> bool {
        if self.excluded.iter().any(|id| id == key) {
            return false;
        }
        // 2BF0814–840 seeds the accumulator with relationship && OR, not a fold identity.
        let mut allowed = self.linked && linked && self.any;
        for hit in [
            self.ids.as_ref().map(|ids| ids.iter().any(|id| id == key)),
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

#[derive(Clone, Debug)]
pub(crate) struct TileCondition {
    pub buildable: Option<i32>,
    pub passable: Option<i32>,
    pub advanced: Option<i32>,
    pub excluded: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Policy {
    Default,
    Unique,
    Queued,
}
#[derive(Clone, Debug)]
pub(crate) struct TokenData {
    pub policy: Policy,
    pub side: BattleSide,
    pub infinite: bool,
    pub recharge_once: bool,
    pub hidden: bool,
    pub ignore_excluded: bool,
    pub initial: i32,
    pub rally: bool,
    pub hide_tile: bool,
    pub category: i32,
    pub rewrite: bool,
    pub sync_sp: bool,
    pub resource: bool,
    pub trap: bool,
    pub static_block: bool,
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
#[derive(Clone)]
pub(crate) struct Card {
    pub class: CardClass,
    pub policy: Policy,
    pub data: usize,
    pub snapshot: Panel,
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
    pub advance: i32,
    pub post_delta: i32,
    pub post_min: i32,
    pub buffs: Vec<CardBuff>,
    pub grants: Vec<Grant>,
    pub base: Deployment,
    pub origin_cost: i32,
}
#[derive(Clone)]
pub(crate) struct Grant {
    pub given: super::AbilityBuff,
    pub in_hand: bool,
    pub next: bool,
    pub ignore_special: bool,
    pub on_switch: bool,
}
#[derive(Clone)]
pub(crate) struct CardBuff {
    pub key: String,
    pub board: Blackboard,
    pub ratio: bool,
    pub owner: ObjectPtr,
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
