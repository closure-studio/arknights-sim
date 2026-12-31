//! AOEDamageFromProjectile 322FC78: a hit for everyone in the first circle of the projectile.
use super::damage::{create_effect, effect_index};
use super::modifier::{damage_fields, way};
use super::{Site, optional_key, target};
use crate::engine::action::{ALL, ActionList, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, AttackInfo, Snapshot};
use crate::engine::{
    BattleController, Fp, InstanceId, ObjectPtr, OptionsData, Shape, TargetOptions,
};
use crate::entity::{DamageType, HitRef, PartRef};
use crate::parts::effect::Index;
use crate::read::{Object, Result, Rule::Data, Unused};
use std::sync::Arc;

#[derive(Clone, Debug)]
struct FromProjectile {
    source: ActionTargetType,
    options: Arc<OptionsData>,
    kind: DamageType,
    attack: u8,
    way: u8,
    /// `_damageKey`, if the hit is of the board and not of the attack.
    value: Option<String>,
    radius: f32,
    condition: ActionList,
    /// `_succScaleKey` and `_failScaleKey`.
    scales: [String; 2],
    effects: Option<Arc<Index>>,
    /// m_sideType, which stands for m_inited too, and m_cachedAtk.
    shot: Option<HitRef>,
}

pub(in crate::parts) fn read(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let buffs = node.get("_buffs")?;
    let none = buffs.value.is_null() || buffs.value.as_array().is_some_and(Vec::is_empty);
    if !none {
        return Err(node.reject("_buffs", Data("require no buffs")));
    }
    let (kind, attack) = damage_fields(node)?;
    let effects = if node.bool("_createEffect")? {
        let key = site.board.text("effect").unwrap_or_default();
        Some(effect_index(node, site, key, "blackboard[effect]")?)
    } else {
        None
    };
    let value = if node.bool("_useDamageFromBlackboard")? {
        Some(node.string("_damageKey")?.to_owned())
    } else {
        node.ignore(Unused::Native, &["_damageKey"]);
        None
    };
    let condition = super::node(node.get("_conditionActions")?, &mut site.nested(false))?;
    Ok(Box::new(FromProjectile {
        source: target(node, "_sourceType")?,
        options: super::flow::options(node)?,
        kind,
        attack,
        way: way(node, "_sourceApplyWay")?,
        value,
        radius: node.float("_circleRadius")?,
        condition: ActionList::new(vec![condition]),
        scales: [
            optional_key(node, "_succScaleKey")?.unwrap_or_default(),
            optional_key(node, "_failScaleKey")?.unwrap_or_default(),
        ],
        effects,
        shot: None,
    }))
}

impl ActionNode for FromProjectile {
    fn bind_hit(
        &self,
        b: &mut BattleController,
        cache: &mut Option<HitRef>,
    ) -> Option<Arc<dyn ActionNode>> {
        let mut node = self.clone();
        node.shot = Some(cache.get_or_insert_with(|| b.make_hit(Fp::from(1))).clone());
        Some(Arc::new(node))
    }
    /// 32308D4: without a source what it has stays.
    fn prepare_shot(&self, b: &mut BattleController, source: Option<InstanceId>) {
        if let Some(h) = self.shot.as_ref().filter(|_| source.is_some()) {
            b.cache_attack(h, source);
        }
    }
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// 322FC10.
    fn purpose(&self) -> u8 {
        1
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        from: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let source = b.action_target(s, self.source);
        let cache = self.shot.as_ref().map(|h| b.hit_state(h));
        let (Some(shot), Some(cache)) = (s.projectile, cache.filter(|c| c.side.is_some())) else {
            return false;
        };
        let holds = self.condition.node(0).execute(b, board, from, s);
        let scale = b.fp(board, &self.scales[usize::from(!holds)], 1.);
        let effect = b.board(board).text("effect").unwrap_or_default().to_owned();
        let ptr = source.map_or(ObjectPtr::NULL, |id| ObjectPtr::new(b, id));
        let options = TargetOptions::bind_from(self.options.clone(), b, cache.side, ptr);
        let radius = b.fp(board, "range_radius", self.radius).as_float();
        // 3230028: the first of the circles, which has this radius for the search alone.
        let circle = (0..b.shot(shot).parts.len()).find_map(|index| {
            let me = PartRef {
                projectile: shot,
                index,
            };
            let own = b.shot(shot).parts[index].class.colliders(b, me);
            own.into_iter().find_map(|shape| match shape {
                Shape::Circle { center, .. } => Some(Shape::Circle { center, radius }),
                Shape::Box { .. } => None,
            })
        });
        let Some(circle) = circle else {
            return false;
        };
        let mut found = b.find_around(shot, &[circle], &options);
        // 3230AE0.
        found.retain(|&id| source.is_none_or(|by| b.unit(by).map_layer == b.unit(id).map_layer));
        let value = self.value.as_ref().map(|key| b.fp(board, key, 0.));
        for id in found {
            let zero = Fp::from(0);
            let mut hit = match (value, source) {
                (None, Some(by)) => {
                    let info = AttackInfo::new(b.unit(by).atk(), self.kind, scale);
                    super::hit::by_source(b, by, id, info)
                }
                (value, _) => {
                    let atk = value.unwrap_or(cache.cached).max(zero);
                    b.damage_by_atk(None, id, AttackInfo::new(atk, self.kind, scale), false)
                }
            };
            hit.apply_way = self.way;
            hit.attack_type = self.attack;
            b.apply_modifier(id, &mut hit, false);
            if let Some(index) = &self.effects {
                create_effect(index, b, &effect, source, id);
            }
        }
        true
    }
}
