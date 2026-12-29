use super::{AbilityRef, Assignment, ComponentKey, FinishReason};
use crate::engine::{
    BattleController, Blackboard, InstanceId, Listener, UnitEvent, ability::Channel,
};
use std::fmt::Debug;
use std::panic::{RefUnwindSafe, UnwindSafe};
use std::sync::Arc;

pub(crate) trait TalentClass: Debug + Send + Sync + UnwindSafe + RefUnwindSafe {
    fn assign(&self, _: &mut BattleController, _: InstanceId, _: usize) {}
    fn hold(&self, _: &mut BattleController, _: crate::engine::CardRef, _: &TalentSpec) {}
    fn deck_modifier(&self) -> Option<&dyn super::card::DeckModifier> {
        None
    }
    /// The enemies of the database that it brings into the level (extraLoadEnemies).
    fn extra_enemies<'a>(&self, _: &'a Blackboard) -> Vec<&'a str> {
        Vec::new()
    }
    fn probability(&self, _: &Blackboard) -> f32 {
        1.
    }
    fn use_incoming(&self) -> bool {
        false
    }
    fn process_trait(&self, _: &Blackboard, _: &mut Blackboard) {}
    fn attach(&self, b: &mut BattleController, id: InstanceId, i: usize) {
        b.equip_talent(id, i, true);
    }
    fn detach(&self, b: &mut BattleController, id: InstanceId, i: usize) {
        b.equip_talent(id, i, false);
    }
    fn attached(&self, b: &BattleController, id: InstanceId, i: usize) -> bool {
        b.talent_ability(id, i)
            .is_some_and(|a| b.ability(&a).attached)
    }
    fn before(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: usize,
        _: Channel,
        _: &AbilityRef,
    ) -> bool {
        true
    }
    fn after(
        &self,
        _: &mut BattleController,
        _: InstanceId,
        _: usize,
        _: Channel,
        _: &AbilityRef,
        _: FinishReason,
    ) {
    }
    fn grant(
        &self,
        _: &BattleController,
        _: InstanceId,
        _: usize,
        _: bool,
    ) -> Option<super::RebornData> {
        None
    }
}

#[derive(Clone)]
pub(crate) struct TalentSpec {
    /// BasicTalent.talentKey 2A777EC (overwrite or object name).
    #[allow(dead_code, reason = "W4 261")]
    pub key: Arc<str>,
    pub path: super::PartPath,
    pub class: Arc<dyn TalentClass>,
    pub ability: Option<ComponentKey>,
    pub trigger: Option<super::TriggerId>,
    pub grants: Vec<Vec<Arc<super::BuffData>>>,
    pub mode: Option<usize>,
    pub dummy: bool,
    pub raw: Arc<Blackboard>,
    pub data: Assignment,
}

#[derive(Clone)]
pub(crate) struct TalentInstance {
    pub own: super::States,
    pub spec: TalentSpec,
    pub valid: bool,
    pub owner: bool,
    pub listeners: Vec<(UnitEvent, Listener)>,
    pub inherited: Option<crate::engine::Fp>,
    pub probability: f32,
    pub uses: i32,
}
impl TalentInstance {
    pub fn new(spec: TalentSpec) -> Self {
        Self {
            own: Default::default(),
            probability: spec.class.probability(&spec.data.board),
            spec,
            valid: true,
            owner: false,
            listeners: Vec::new(),
            uses: 0,
            inherited: None,
        }
    }
}
