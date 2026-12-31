//! Nodes that change what a unit has beside its HP: the shield, the HP that it can owe and its elements.
use super::{ELEMENT, Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Blackboard, Fp, Modifier, ObjectPtr};
use crate::entity::{ELEMENT_NAMES, ELEMENTS, Element};
use crate::read::Rule::Data;
use crate::read::{Fields, Object, Result, Unused};

/// What a unit can have, as a share of its maximum HP.
#[derive(Clone, Copy, Debug)]
enum Limit {
    /// SetCharacterMaxEs 3216CD4.
    Shield,
    /// SetMaxMinusHpRatio 3332824.
    Debt,
}

/// Writes a share, that of the board if it is there. What the unit has stays until the next write of it.
#[derive(Debug)]
struct SetLimit {
    limit: Limit,
    target: ActionTargetType,
    key: String,
    absent: f32,
}

pub(in crate::parts) fn set_max_es(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, absent) = (target(node, "_targetType"), node.float("_maxEsRatio"));
    let key = optional_key(node, "_blackboardKey");
    Ok(Box::new(SetLimit {
        limit: Limit::Shield,
        target: target?,
        key: key?.unwrap_or_else(|| "max_es_ratio".into()),
        absent: absent?,
    }))
}

pub(in crate::parts) fn set_max_minus_hp(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, absent) = (target(node, "_targetType"), node.float("_value"));
    Ok(Box::new(SetLimit {
        limit: Limit::Debt,
        target: target?,
        key: "max_minus_hp_ratio".into(),
        absent: absent?,
    }))
}

impl ActionNode for SetLimit {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(id) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let share = battle.fp(board, &self.key, self.absent);
        match self.limit {
            Limit::Shield => battle.set_max_es(id, share),
            Limit::Debt => {
                battle.set_max_minus_hp(id, share);
                true
            }
        }
    }
}

/// The element that ApplyFixedElementDamage hurts: that of the `board` before its `own` one.
fn hurt(own: Element, board: &Blackboard) -> Option<Element> {
    match board.int(ELEMENT) {
        None => Some(own),
        Some(named) => ELEMENTS
            .into_iter()
            .find(|&element| element as i32 == named),
    }
}

/// ApplyFixedElementDamage 32357C0.
#[derive(Debug)]
struct ApplyFixedElementDamage {
    element: Element,
    source: ActionTargetType,
    target: ActionTargetType,
    /// Without one, or without its entry, it is a damage of zero.
    value: Option<String>,
    scale: Option<String>,
    /// `_allowNoSourceDamage`.
    sourceless: bool,
    /// `_isEnvDamage`.
    environment: bool,
    /// `_calculateDamage`: whether the target resists.
    resisted: bool,
}

pub(in crate::parts) fn element_damage(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let rule = Data("require an ElementType");
    let element = one_of(node, "_elementType", &ELEMENT_NAMES, rule);
    // 3235980 reads a mutable board. Prepare every possible break before battle.
    for kind in ELEMENTS {
        site.t.read_break(kind, site.user)?;
    }
    let (source, target) = (target(node, "_sourceType"), target(node, "_targetType"));
    let (value, scale) = (
        optional_key(node, "_damageValueKey"),
        optional_key(node, "_damageScaleKey"),
    );
    let (sourceless, environment, resisted) = (
        node.bool("_allowNoSourceDamage"),
        node.bool("_isEnvDamage"),
        node.bool("_calculateDamage"),
    );
    Ok(Box::new(ApplyFixedElementDamage {
        element: element?,
        source: source?,
        target: target?,
        value: value?,
        scale: scale?,
        sourceless: sourceless?,
        environment: environment?,
        resisted: resisted?,
    }))
}

impl ActionNode for ApplyFixedElementDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let source = battle.action_target(snapshot, self.source);
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        if source.is_none() && !self.sourceless {
            return false;
        }
        let Some(element) = hurt(self.element, battle.board(board)) else {
            return false;
        };
        let entry = |key: &Option<String>, absent| match key {
            Some(key) => battle.fp(board, key, absent),
            None => Fp::from_float(absent),
        };
        let mut value = entry(&self.value, 0.) * entry(&self.scale, 1.);
        if self.resisted {
            value = battle.unit(target).resisted_element(value);
        }
        let mut damage = battle.element_damage(value, element, source, target);
        if self.environment {
            damage.flags |= Modifier::IS_ENVIRONMENT_ELEMENT_DAMAGE;
        }
        battle.apply_modifier(target, &mut damage, false);
        true
    }
}

#[derive(Clone, Debug)]
enum EpPower {
    Fixed {
        key: Option<String>,
        fallback: f32,
        scale: Option<String>,
    },
    Attack {
        ratio: Option<String>,
        host: bool,
        force: bool,
        stack: Option<(ActionTargetType, String)>,
    },
}

#[derive(Clone, Debug)]
struct ApplyElementDamage {
    element: Option<Element>,
    shot: Option<crate::entity::HitRef>,
    source: Option<ActionTargetType>,
    target: ActionTargetType,
    power: EpPower,
    environment: bool,
}

#[derive(Debug)]
struct Aoe {
    source: ActionTargetType,
    target: ActionTargetType,
    element: Element,
    area: super::modifier::Area,
    options: std::sync::Arc<crate::engine::OptionsData>,
    fixed: bool,
    key: Option<String>,
    fallback: f32,
    exclude: bool,
}

pub(in crate::parts) fn aoe(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    use super::modifier::Area;
    let element = one_of(
        node,
        "_elementDamageType",
        &ELEMENT_NAMES,
        Data("require an ElementType"),
    )?;
    site.t.read_break(element, site.user)?;
    let area = if node.bool("_useRadius")? {
        node.ignore(Unused::Native, &["_rangeId"]);
        Area::Radius(0., false)
    } else {
        Area::Range(optional_key(node, "_rangeId")?)
    };
    let fallback = node.float("_fixedEpDamage")?;
    if !crate::parts::buff::in_range(fallback) {
        return Err(node.reject("_fixedEpDamage", Data("require binary32 within FP range")));
    }
    let key = optional_key(node, "_fixedEpDamageKey")?;
    for k in [Some("ep_damage_ratio"), key.as_deref()]
        .into_iter()
        .flatten()
    {
        node.judge(|f| crate::parts::buff::number(f, site.board, k, 0.))?;
    }
    Ok(Box::new(Aoe {
        source: target(node, "_sourceType")?,
        target: target(node, "_targetType")?,
        element,
        area,
        options: super::flow::options(node)?,
        fixed: node.bool("_isFixedEpDamage")?,
        key,
        fallback,
        exclude: node.bool("_excludeTarget")?,
    }))
}

impl ActionNode for Aoe {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        4
    } // 3234504
    // 323456C / 3234A1C / 3234FB8 / 3235064 / 3234CF8. No projectile cache (3234EC8).
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let (Some(source), Some(main), Some(owner)) = (
            b.action_target(s, self.source),
            b.action_target(s, self.target),
            s.source,
        ) else {
            return false;
        };
        let options = crate::engine::TargetOptions::bind(self.options.clone(), b, owner);
        let ratio = b.fp(board, "ep_damage_ratio", 0.);
        let fixed = self
            .key
            .as_ref()
            .map_or_else(
                || Fp::from_float(self.fallback),
                |key| b.fp(board, key, self.fallback),
            )
            .max(Fp::default());
        let mut targets = self.area.find(b, board, main, &options).unwrap_or_default();
        targets.retain(|&id| b.unit(id).map_layer == b.unit(source).map_layer);
        for id in targets {
            if self.exclude && id == main {
                continue;
            }
            let base = if self.fixed {
                fixed
            } else {
                b.unit(source).atk() * ratio
            };
            let value = b.unit(id).resisted_element(base);
            let mut hit = b.element_damage(value, self.element, Some(source), id);
            b.apply_modifier(id, &mut hit, false);
        }
        true
    }
}

pub(in crate::parts) fn apply_element_damage(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    if matches!(
        site.preprocess,
        super::Preprocess::Shared | super::Preprocess::Projectile
    ) {
        return Err(node.reject("$type",Data("require ApplyElementDamage without projectile preprocessing outside an ability carrier")));
    }
    let element = if node.bool("_loadElementTypeFromBb")? {
        node.ignore(Unused::Native, &["_elementDamageType"]);
        for kind in ELEMENTS {
            site.t.read_break(kind, site.user)?;
        }
        None
    } else {
        let kind = one_of(
            node,
            "_elementDamageType",
            &ELEMENT_NAMES,
            Data("require an ElementType"),
        )?;
        site.t.read_break(kind, site.user)?;
        Some(kind)
    };
    let source = if node.bool("_noSource")? {
        node.ignore(Unused::Native, &["_sourceType"]);
        None
    } else {
        Some(target(node, "_sourceType")?)
    };
    let to = target(node, "_targetType")?;
    let environment = node.bool("_isEnvElementDamage")?;
    let key = |n: &mut Object<'_>, field| -> Result<Option<String>> {
        let key = optional_key(n, field)?;
        if let Some(k) = &key {
            n.judge(|f| crate::parts::buff::number(f, site.board, k, 0.))?;
        }
        Ok(key)
    };
    let power = if node.bool("_isFixedEpDamage")? {
        node.ignore(
            Unused::Native,
            &[
                "_epDamageScale",
                "_multiplyWithBuffValidStackCnt",
                "_buffKey",
                "_buffSourceType",
                "_forceUseProjectileCachedAtk",
                "_baseOnHostAtk",
            ],
        );
        let fallback = node.float("_fixedEpDamage")?;
        if !crate::parts::buff::in_range(fallback) {
            return Err(node.reject("_fixedEpDamage", Data("require binary32 within FP range")));
        }
        EpPower::Fixed {
            key: key(node, "_fixedEpDamageKey")?,
            fallback,
            scale: key(node, "_fixedEpDamageScale")?,
        }
    } else {
        node.ignore(
            Unused::Native,
            &["_fixedEpDamageKey", "_fixedEpDamage", "_fixedEpDamageScale"],
        );
        let force = node.bool("_forceUseProjectileCachedAtk")?;
        if force && site.preprocess == super::Preprocess::None {
            return Err(node.reject(
                "_forceUseProjectileCachedAtk",
                Data("require a projectile attack cache"),
            ));
        }
        let stack = if node.bool("_multiplyWithBuffValidStackCnt")? {
            let key = optional_key(node, "_buffKey")?
                .ok_or_else(|| node.reject("_buffKey", Data("require the stack buff key")))?;
            Some((target(node, "_buffSourceType")?, key))
        } else {
            node.ignore(Unused::Native, &["_buffKey", "_buffSourceType"]);
            None
        };
        EpPower::Attack {
            force,
            stack,
            ratio: key(node, "_epDamageScale")?,
            host: node.bool("_baseOnHostAtk")?,
        }
    };
    // 3233FA0 selects the FP overload with the same source.atk, not an enemy host lookup.
    node.ignore(Unused::Native, &["_baseOnEnemyHostAtk"]);
    Ok(Box::new(ApplyElementDamage {
        shot: None,
        element,
        source,
        target: to,
        power,
        environment,
    }))
}

impl ActionNode for ApplyElementDamage {
    fn bind_hit(
        &self,
        b: &mut BattleController,
        cache: &mut Option<crate::entity::HitRef>,
    ) -> Option<std::sync::Arc<dyn ActionNode>> {
        let mut node = self.clone();
        node.shot = Some(cache.get_or_insert_with(|| b.make_hit(Fp::from(1))).clone());
        Some(std::sync::Arc::new(node))
    }
    fn prepare_shot(&self, b: &mut BattleController, source: Option<crate::engine::InstanceId>) {
        if let Some(h) = &self.shot {
            b.cache_attack(h, source);
        }
    }
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        4 // EP_DAMAGE, 32335B8
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        me: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let mut source = self
            .source
            .and_then(|who| battle.action_target(snapshot, who));
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let cache = self.shot.as_ref().map(|h| battle.hit_state(h));
        if source.is_none()
            && self.source.is_some()
            && cache
                .is_none_or(|c| c.cached < Fp::from(0) || c.side == Some(battle.unit(target).side))
        {
            return false;
        }
        // 3233A0C / 3233B3C: the previous value belongs to the node, not to the buff.
        let saved = |battle: &mut BattleController, key: &str, initial| {
            let input = battle.board(board).number(key);
            let value = me.value(battle, initial);
            if let Some(n) = input {
                *value = Fp::from_float(n);
            }
            *value
        };
        let zero = Fp::from(0);
        let value = match &self.power {
            EpPower::Fixed {
                key,
                fallback,
                scale,
            } => {
                let base = key.as_ref().map_or_else(
                    || Fp::from_float(*fallback),
                    |k| battle.fp(board, k, *fallback),
                );
                let resisted = battle.unit(target).resisted_element(base.max(zero));
                scale
                    .as_ref()
                    .map_or(resisted, |k| resisted * saved(battle, k, Fp::from(1)))
            }
            EpPower::Attack {
                ratio,
                host,
                force,
                stack,
            } => {
                let mut ratio = ratio.as_ref().map_or(zero, |k| saved(battle, k, zero));
                if let Some((id, key)) = stack
                    .as_ref()
                    .and_then(|(who, key)| Some((battle.action_target(snapshot, *who)?, key)))
                {
                    let count = battle.stack_of(id, key, crate::engine::By::Anyone, true);
                    ratio = (ratio * Fp::from(count)).max(zero);
                    *me.value(battle, zero) = ratio;
                }
                if *force {
                    source = None;
                }
                let atk = match source {
                    Some(id) if *host => battle.host_attack(id).unwrap_or(zero),
                    Some(id) => battle.unit(id).atk(),
                    None => cache.map_or(zero, |c| c.cached.max(zero)),
                };
                battle.unit(target).resisted_element(atk * ratio)
            }
        };
        let Some(element) = self.element.or_else(|| {
            let n = battle.board(board).int(ELEMENT)?;
            ELEMENTS.into_iter().find(|&e| e as i32 == n)
        }) else {
            return false;
        };
        let mut damage = battle.element_damage(value, element, source, target);
        if self.environment {
            damage.flags |= Modifier::IS_ENVIRONMENT_ELEMENT_DAMAGE;
        }
        battle.apply_modifier(target, &mut damage, false)
    }
}

#[derive(Debug)]
struct BasedOnDamage {
    from: ActionTargetType,
    to: ActionTargetType,
    mask: Option<u32>,
    element: Element,
}
pub(in crate::parts) fn based_on_damage(
    n: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let node = BasedOnDamage {
        from: target(n, "_sourceType")?,
        to: target(n, "_targetType")?,
        mask: super::modifier::damage_mask(n)?,
        element: one_of(
            n,
            "_elementType",
            &ELEMENT_NAMES,
            Data("require an ElementType"),
        )?,
    };
    for kind in ELEMENTS {
        site.t.read_break(kind, site.user)?;
    }
    Ok(Box::new(node))
}
impl ActionNode for BasedOnDamage {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        4
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some((from, to)) = b
            .action_target(s, self.from)
            .zip(b.action_target(s, self.to))
        else {
            return false;
        };
        let m = &s.modifier;
        if m.is_cancelled() || m.value() <= Fp::from(0) || !b.alive(to) {
            return false;
        }
        let bb = b.board(board);
        if self.mask.is_some_and(|mask| {
            !super::modifier::within(bb.int("damage_type").map_or(mask, |v| v as u32), m.damage)
        }) {
            return false;
        }
        let Some(kind) = hurt(self.element, bb) else {
            return false;
        };
        let value = b
            .unit(to)
            .resisted_element(m.value() * b.fp(board, "ep_damage_ratio", 1.));
        let mut hit = b.element_damage(value, kind, Some(from), to);
        b.apply_modifier(to, &mut hit, false);
        true
    }
}

/// ApplyElementHeal 326152C, of every element.
#[derive(Debug)]
struct ApplyElementHeal {
    target: ActionTargetType,
    /// `_isCont`.
    continuous: bool,
    amount: HealAmount,
}

#[derive(Debug)]
enum HealAmount {
    FromSource {
        whole: bool,
    },
    Fixed {
        source: ActionTargetType,
        key: String,
        scales: Vec<String>,
        force: bool,
    },
}

/// FixedValueElementHeal 3262118; PreprocessForProjectile 3262428 does nothing.
pub(in crate::parts) fn fixed_element_heal(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(ApplyElementHeal {
        target: target(n, "_targetType")?,
        continuous: n.bool("_isCont")?,
        amount: HealAmount::Fixed {
            source: target(n, "_sourceType")?,
            key: n.word("_valueKey")?.unwrap_or_else(|| "value".into()),
            scales: n.words("_scaleUpKeys")?,
            force: n.bool("_ignoreHealFree")?,
        },
    }))
}

pub(in crate::parts) fn element_heal(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_healTarget");
    let (continuous, whole) = (node.bool("_isCont"), node.bool("_maxEpHeal"));
    let whole = whole?;
    if !whole && site.board.number("ep_heal_ratio").is_none() {
        // The node keeps the ratio of whichever buff has run it last (32616FC).
        let rule = Data("require a ratio, without which that of another buff counts");
        node.reject("blackboard[ep_heal_ratio]", rule);
    }
    Ok(Box::new(ApplyElementHeal {
        target: target?,
        continuous: continuous?,
        amount: HealAmount::FromSource { whole },
    }))
}

impl ActionNode for ApplyElementHeal {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn purpose(&self) -> u8 {
        8 // EP_HEAL, 32614C4 and 32620B0
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let (source, value, force) = match &self.amount {
            HealAmount::Fixed {
                source,
                key,
                scales,
                force,
            } => {
                let source = battle.action_target(snapshot, *source);
                let value = battle.fp(board, key, 0.);
                let scale = scales.iter().fold(Fp::from(1), |scale, key| {
                    crate::parts::ability::hit::merge_scale(battle.fp(board, key, 1.), scale)
                });
                (source, value * scale, *force)
            }
            HealAmount::FromSource { whole } => {
                // 326169C: no attack is kept for one without a source.
                let Some(source) = snapshot.source else {
                    return false;
                };
                let value = if *whole {
                    battle.max_ep(target)
                } else {
                    battle.unit(source).atk() * battle.fp(board, "ep_heal_ratio", 1.)
                };
                (Some(source), value, false)
            }
        };
        let by = source.map(|id| ObjectPtr::new(battle, id));
        let mut heal = Modifier::element_heal(value, by, ObjectPtr::new(battle, target));
        if self.continuous {
            heal.flags |= Modifier::IS_CONTINUOUS;
        }
        battle.apply_modifier(target, &mut heal, force)
    }
}

/// ReduceEpBreakCooldownDuration 3301098.
#[derive(Debug)]
struct ReduceBreak {
    target: ActionTargetType,
    key: Option<String>,
}

pub(in crate::parts) fn reduce_break(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, key) = (
        target(node, "_target"),
        optional_key(node, "_durationSecondsKey"),
    );
    Ok(Box::new(ReduceBreak {
        target: target?,
        key: key?,
    }))
}

impl ActionNode for ReduceBreak {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let target = battle.action_target(snapshot, self.target);
        let (Some(target), Some(key)) = (target, &self.key) else {
            return false;
        };
        let seconds = battle.fp(board, key, 0.);
        battle.reduce_break(target, seconds)
    }
}
