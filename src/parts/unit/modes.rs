use super::enemy::EnemyClass;
use crate::engine::{
    BattleController as B, Blackboard, InstanceId as I, UnitClass, scheduler::Options,
};
use crate::entity::card::DynamicAbility;
use crate::stage::route::RouteRef;

#[derive(Debug)]
pub(super) struct Dex;
impl UnitClass for Dex {
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn cannot_exit(&self, _: &B, _: I) -> bool {
        true
    }
    // 2B58270: a present zero overrides the enemy radius before the common scaling.
    fn mode_radius(&self, _: usize, board: &Blackboard, default: f32) -> f32 {
        board.number("range_radius").unwrap_or(default)
    }
}

// 29F4AC4-E54: the mode supplies resolved talent graphs first, followed by item graphs.
#[derive(Clone)]
pub(crate) struct RacingData(pub Vec<DynamicAbility>);
#[derive(Debug)]
pub(super) struct Racing;
impl UnitClass for Racing {
    fn only_unbalanced(&self, _: &B, _: I) -> bool {
        false
    }
    fn base(&self) -> Option<&dyn UnitClass> {
        Some(&EnemyClass)
    }
    fn start_enemy(&self, b: &mut B, id: I, route: RouteRef, options: Options) {
        if let Some(data) = options
            .extra_meta
            .as_ref()
            .and_then(|h| {
                b.extra_data
                    .get(h)
                    .as_ref()
                    .read()
                    .downcast_ref::<RacingData>()
            })
            .cloned()
        {
            b.unit_mut(id).own.add(data);
        }
        b.common_start_enemy(id, route, options);
    }
    fn assign_dynamic(&self, b: &mut B, id: I, rows: &[DynamicAbility]) {
        let mut defs = rows.to_vec();
        if let Some(data) = b.unit(id).own.find::<RacingData>() {
            for row in &data.0 {
                if let Some(key) = row.data.board.text("key") {
                    defs.push(DynamicAbility {
                        name: key.into(),
                        at_root: true,
                        ..row.clone()
                    });
                }
            }
        }
        b.common_assign_dynamic(id, &defs);
    }
}
