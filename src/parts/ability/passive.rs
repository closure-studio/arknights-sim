//! Passive abilities never start a cast. The attachment lives on its unit, not on any one attack.
use crate::engine::ability::{AbilityClass, BuffList};
use crate::engine::action::ActionList;
use crate::engine::{Arg, BattleController, Fp, InstanceId, Listener, UnitEvent, Validator};
use crate::entity::{AbilityRef, Attachment, Effects, TargetSource};
use std::sync::Arc;

#[derive(Debug)]
pub(crate) struct Passive;
impl AbilityClass for Passive {
    fn active_category(&self, _: &BattleController, _: &AbilityRef) -> bool {
        false
    }
    fn cooldown(&self, _: &BattleController, _: &AbilityRef) -> Fp {
        Fp::from(0)
    }
}
/// BslimeTalent_1: a passive of which the projectiles that its buffs emit carry actions and buffs.
#[derive(Debug)]
pub(crate) struct Carrier {
    pub actions: ActionList,
    pub buffs: BuffList,
    pub ignored: Vec<i32>,
}
impl AbilityClass for Carrier {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    /// 30BF718
    fn active_buffs(&self, _: &BattleController, _: &AbilityRef) -> BuffList {
        self.buffs.clone()
    }
    /// 30BF578: those of ON_HIT_OBJECT, ON_REACHED_TARGET and ON_HIT_TILE (0 to 2) are the same.
    fn shot_actions(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        event: u8,
    ) -> Option<ActionList> {
        if event > 2 || self.ignored.contains(&event.into()) {
            return None;
        }
        b.prepare_shot(a, &self.actions);
        Some(self.actions.clone())
    }
}
#[derive(Debug)]
pub(crate) struct Prohibit(pub Vec<crate::stage::GridPosition>);
struct BlockEmpty;
impl crate::parts::tile::TileHandler for BlockEmpty {
    fn allows(
        &self,
        b: &BattleController,
        at: crate::stage::GridPosition,
        _: Option<(crate::engine::PlayerSide, usize)>,
    ) -> bool {
        b.bottom(at).is_some()
    }
}
#[derive(Clone, Default)]
struct ManagedTiles {
    root: Option<crate::stage::GridPosition>,
    occupied: Vec<crate::stage::GridPosition>,
    checker: Option<Arc<dyn crate::parts::tile::TileHandler>>,
}
impl Prohibit {
    fn clear(b: &mut BattleController, a: &AbilityRef) {
        let old = std::mem::take(b.ability_mut(a).own.get_mut::<ManagedTiles>());
        if let Some(checker) = old.checker {
            for at in old.occupied {
                b.build_checker(at, &checker, false);
            }
        }
    }
}
impl AbilityClass for Prohibit {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn init_state(&self, own: &mut crate::entity::States) {
        own.add(ManagedTiles::default());
    }
    /// 30966E0 / 30968CC: grid offsets are not rotated. A tile with a character still allows overlap.
    fn tick_ability(&self, b: &mut BattleController, a: &AbilityRef, dt: Fp) {
        Passive.tick_ability(b, a, dt);
        let Some(id) = b.ability(a).owner.lock(b) else {
            return;
        };
        // 30967C0: a temporarily unregistered enemy does not move the checkers.
        let Some(root) = b.root_tile(id) else {
            return;
        };
        if b.ability(a).own.get::<ManagedTiles>().root == Some(root) {
            return;
        }
        let old = std::mem::take(b.ability_mut(a).own.get_mut::<ManagedTiles>());
        let checker = old.checker.unwrap_or_else(|| Arc::new(BlockEmpty));
        let mut occupied = vec![];
        for g in &self.0 {
            let at = crate::stage::GridPosition {
                row: root.row + g.row,
                col: root.col + g.col,
            };
            if b.on_map(at) && !occupied.contains(&at) {
                occupied.push(at);
            }
        }
        for &at in old.occupied.iter().rev().filter(|g| !occupied.contains(g)) {
            b.build_checker(at, &checker, false);
        }
        for &at in occupied.iter().filter(|g| !old.occupied.contains(g)) {
            b.build_checker(at, &checker, true);
        }
        *b.ability_mut(a).own.get_mut() = ManagedTiles {
            root: Some(root),
            checker: Some(checker),
            occupied,
        };
    }
    fn detached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.detached(b, a);
        Self::clear(b, a);
    }
}
#[derive(Debug)]
pub(crate) struct PassiveAttachment {
    pub buffs: BuffList,
    pub families: u32,
    pub key: String,
    pub check: Option<Validator>,
}
impl AbilityClass for PassiveAttachment {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn affecting(&self, b: &BattleController, a: &AbilityRef) -> bool {
        b.ability(a).attached
    }
    fn set_data(
        &self,
        b: &mut BattleController,
        a: &AbilityRef,
        owner: InstanceId,
        data: &crate::entity::Assignment,
    ) {
        Passive.set_data(b, a, owner, data);
        if let Some(check) = &self.check {
            b.set_validator(a, check);
        }
    }
    /// 3094A78. Registration does not target only the ability active at attach time.
    fn attach(&self, b: &mut BattleController, a: &AbilityRef, id: InstanceId, dummy: bool) {
        Passive.attach(b, a, id, dummy);
        let board = b.ability(a).board.clone();
        let probability = if self.key.is_empty() {
            -1.
        } else {
            b.board(Some(&board)).number(&self.key).unwrap_or(-1.)
        };
        let extra = Attachment {
            by: a.clone(),
            board,
            probability,
            check: self.check.clone(),
            buffs: self.buffs.clone(),
            families: self.families,
        };
        b.unit_mut(id).attachments.push(extra);
    }
    fn detach(&self, b: &mut BattleController, a: &AbilityRef) {
        if let Some(id) = b.ability(a).owner.lock(b) {
            b.unit_mut(id).attachments.retain(|entry| &entry.by != a);
        }
        Passive.detach(b, a);
    }
}

#[derive(Clone, Debug)]
pub(crate) struct TakenDamage {
    pub buffs: BuffList,
    pub actions: ActionList,
    pub include_self: bool,
}
impl AbilityClass for TakenDamage {
    fn base(&self) -> Option<&dyn AbilityClass> {
        Some(&Passive)
    }
    fn target_source(&self, _: &BattleController, _: &AbilityRef) -> TargetSource {
        TargetSource::Owner
    }
    fn attached(&self, b: &mut BattleController, a: &AbilityRef) {
        Passive.attached(b, a);
        let me = a.clone();
        let class = self.clone();
        let listener: Listener = Arc::new(move |b, (_, arg)| {
            if matches!(arg, Arg::Modifier(hit) if !hit.is_cancelled() && !hit.ignore_for_sp) {
                class.trigger(b, &me);
            }
        });
        let id = b.ability_owner(a);
        b.unit_mut(id)
            .events
            .listen(UnitEvent::TakeDamage, false, &listener);
        b.ability_mut(a)
            .subscriptions
            .push((UnitEvent::TakeDamage, listener));
    }
}
impl TakenDamage {
    /// 30A8D6C: no cast, no selector acknowledgement and no output SP.
    pub(crate) fn trigger(&self, b: &mut BattleController, a: &AbilityRef) {
        let effects = Effects {
            actions: Some(self.actions.clone()),
            buffs: self.buffs.clone(),
            attachments: b.attachments(a),
        };
        let owner = b.ability(a).owner;
        let Some(id) = owner.lock(b) else {
            return;
        };
        b.within(
            |top| {
                top.ability = Some(a.clone());
                top.source = Some(owner);
            },
            |b| {
                let mut include = self.include_self;
                if let Some(targets) = b.ability_selector(a).and_then(|s| b.find_targets(&s)) {
                    for target in targets {
                        b.cast_on_target(a, Some(target), &effects);
                        include &= target != id;
                    }
                }
                if include {
                    b.cast_on_target(a, Some(id), &effects);
                }
            },
        );
    }
}
