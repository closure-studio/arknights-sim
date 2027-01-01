use super::skill_component_tests::charged;
use super::*;
use crate::engine::{Flag, InstanceId};
use crate::entity::{Character, RebornData, TalentClass};
use std::sync::Arc;

#[derive(Debug)]
struct Grant(bool);
impl TalentClass for Grant {
    fn attached(&self, b: &BattleController, id: InstanceId, i: usize) -> bool {
        b.unit(id).talents[i].owner
    }
    fn grant(
        &self,
        b: &BattleController,
        id: InstanceId,
        i: usize,
        manual: bool,
    ) -> Option<RebornData> {
        (manual == self.0 && b.unit(id).talents[i].uses < 1).then(|| RebornData {
            duration: Fp::from(1),
            ratio: Fp::from_float(0.5),
            recharge: Fp::from(1),
            ..Default::default()
        })
    }
}
pub(super) fn grant(b: &mut BattleController, id: InstanceId, manual: bool) {
    let mut spec =
        super::ability_component_tests::talent(crate::entity::ComponentKey(0), None, false);
    spec.class = Arc::new(Grant(manual));
    spec.ability = None;
    let i = b.unit(id).talents.len();
    b.unit_mut(id)
        .talents
        .push(crate::entity::TalentInstance::new(spec));
    b.mount_talent(id, i, true);
}

fn with_refused_mode() -> (BattleController, InstanceId) {
    use crate::read::{Log, Rule};
    let (mut b, id) = charged();
    let error = Log::load::<()>(|log| {
        Err(log.refuse("test".as_ref(), "_modes[1]", Rule::Data("bad animator")))
    })
    .unwrap_err();
    Arc::make_mut(&mut b.unit_mut(id).combat).modes[1].refusal =
        Some(crate::entity::Refusal(Arc::new(error)));
    assert!(b.switch_mode(id, 1).is_err());
    assert!(b.game().unwrap().checked_result().unwrap().is_none());
    (b, id)
}

fn assert_refusal(b: &BattleController, id: InstanceId) {
    let BattleError::Mode(error) = b.game().unwrap().checked_result().unwrap_err() else {
        panic!("expected a refused mode");
    };
    assert_eq!(error.uid, b.instance_uid(id));
    assert_eq!((error.frame, error.mode), (b.fixed_frame_cnt(), 1));
    assert!(error.reason().to_string().contains("bad animator"));
    assert_eq!(b.unit(id).mode_index(), 0);
}
