use super::schema::{Database, Reference};
use crate::Result;
use crate::content::enemies::Stats as EnemyStats;
use std::collections::BTreeMap;
pub(crate) type Stats = BTreeMap<String, EnemyStats>;
impl Database {
    pub(super) fn resolve(&self, refs: &[Reference]) -> Result<Stats> {
        let mut stats = BTreeMap::new();
        for r in refs {
            let entry = self
                .enemies
                .iter()
                .find(|e| e.key == r.id)
                .ok_or("missing enemy")?;
            let mut life_point_reduce = 1;
            let mut not_count_in_total = false;
            let (mut hp, mut defense, mut speed) = (None, None, None);
            for data in entry
                .value
                .iter()
                .filter(|v| v.level <= r.level)
                .map(|v| &v.enemy_data)
                .chain(r.overwritten_data.iter())
            {
                if let Some(value) = data.life_point_reduce.as_ref().filter(|v| v.m_defined) {
                    life_point_reduce = value.m_value;
                }
                if let Some(value) = data.not_count_in_total.as_ref().filter(|v| v.m_defined) {
                    not_count_in_total = value.m_value;
                }
                let a = &data.attributes;
                if a.max_hp.m_defined {
                    hp = Some(a.max_hp.m_value)
                }
                if a.def.m_defined {
                    defense = Some(a.def.m_value)
                }
                if a.move_speed.m_defined {
                    speed = Some(a.move_speed.m_value)
                }
            }
            stats.insert(
                r.id.clone(),
                EnemyStats {
                    not_count_in_total,
                    life_point_reduce,
                    hp: hp.ok_or("missing hp")?,
                    defense: defense.ok_or("missing defense")?,
                    speed: speed.ok_or("missing speed")?,
                },
            );
        }

        Ok(stats)
    }
}
