use super::{Site, one_of, optional_key, target};
use crate::engine::{
    Attribute, BattleController as B, BlackboardValue as Value, Fp, InstanceId,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType as Target, Snapshot},
};
use crate::entity::AbilityRef;
use crate::parts::target::Comparison;
use crate::read::{Fields, Object, Result, Rule::Data};

/// Character.traitOrTraitAsTalentAbility (2B47D54).
pub(in crate::parts) fn trait_ability(b: &B, id: InstanceId) -> Option<AbilityRef> {
    if !b.is_character(id) {
        return None;
    }
    b.own_trait_ability(id)
        .or_else(|| b.talent_ability(id, b.character_data(id).trait_as_talent?))
}

type Node = Result<Box<dyn ActionNode>>;
#[derive(Clone, Copy, Debug)]
enum HpRecord {
    Ratio,
    Current,
    Max,
}
#[derive(Debug)]
enum AttributeSource {
    Live,
    Raw,
    Host { current_hp: bool },
}
#[derive(Debug)]
pub(in crate::parts) enum EnemyKey {
    AddShared,
    CheckShared,
    Assign,
    Check,
}

#[derive(Debug)]
enum Op {
    EnemyKey(Target, Target, EnemyKey, bool),
    AddShared {
        target: Target,
        is_string: bool,
        key: Option<String>,
        key_from_bb: Option<String>,
        value: f32,
        value_str: Option<String>,
        overwrite: bool,
        use_value_key: bool,
        value_key: Option<String>,
    },
    Heal,
    Scale(Option<String>),
    Sp(Target, String, bool),
    SpCost(Target, String),
    Hp(Target, String),
    RecordHp(Target, Option<String>, HpRecord, bool),
    Blocked(Target, String),
    CopyShared(Target, String, Option<String>, bool),
    TokenCount(Target, bool, String),
    Attribute(Target, String, Attribute, AttributeSource, Option<String>),
    Add {
        key: String,
        indirect: Option<String>,
        addition: i32,
        delta: Option<String>,
        float: bool,
        output: Option<String>,
        max: Option<String>,
    },
    HasKey(Entry),
    Assign {
        entry: Entry,
        copy: Option<String>,
        text: bool,
        value: f32,
    },
    ModifyStr {
        key: String,
        from: String,
        value: String,
        check: bool,
    },
    Modify {
        from_trait: Option<Target>,
        key: String,
        from: Option<String>,
        value: f32,
        add: bool,
        check: bool,
    },
    Calculate(Box<Calculation>),
    AssignTrait {
        who: Target,
        key: String,
        value: f32,
    },
    CalculateTrait {
        who: Target,
        from: Option<String>,
        add: Option<String>,
        target_key: String,
        use_trait_add: bool,
        sub: bool,
    },
    CheckTrait {
        who: Target,
        left: String,
        right: Option<String>,
        value: f32,
        compare: Comparison,
    },
}
#[derive(Debug)]
struct Calculation {
    ability: Option<String>,
    input: String,
    output: String,
    multiply: Option<String>,
    divide: Option<String>,
    add: Option<String>,
    subtract: Option<String>,
    min: Option<String>,
    max: Option<String>,
    remainder: bool,
    absolute: bool,
    ceil: bool,
    floor: bool,
    round: bool,
}
pub(in crate::parts) fn heal(_: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Heal))
}
pub(in crate::parts) fn scale(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Scale(o.word("_scaleKey")?)))
}
pub(in crate::parts) fn add(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Add {
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        indirect: o.word("_blackboardKeyFromBb")?,
        addition: o.int("_addition")?,
        delta: o.word("_additionKey")?,
        float: o.bool("_isFloat")?,
        output: o.word("_outputKey")?,
        max: o.word("_maxKey")?,
    }))
}
pub(in crate::parts) fn copy_shared(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::CopyShared(
        target(o, "_target")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
        o.word("_outputKey")?,
        o.bool("_copyToSharedBlackboard")?,
    )))
}

/// AddCharacterSharedBlackboard 3217F58.
pub(in crate::parts) fn add_shared_board(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::AddShared {
        target: target(o, "_target")?,
        is_string: o.bool("_isStringBB")?,
        key: optional_key(o, "_blackboardKey")?,
        key_from_bb: optional_key(o, "_bbKeyFromBB")?,
        value: o.get("_value")?.float()?,
        value_str: optional_key(o, "_valueStr")?,
        overwrite: o.bool("_isOverwrite")?,
        use_value_key: o.bool("_useValueKey")?,
        value_key: optional_key(o, "_valueKey")?,
    }))
}
pub(in crate::parts) fn token_count(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::TokenCount(
        target(o, "_actionTargetType")?,
        o.bool("_useTargetHost")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn blocked(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Blocked(
        target(o, "_targetType")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn attribute(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Attribute(
        target(o, "_targetType")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
        super::buff::attribute(o)?,
        if o.bool("_useRawValue")? {
            AttributeSource::Raw
        } else {
            AttributeSource::Live
        },
        o.word("_scaleVar")?,
    )))
}
pub(in crate::parts) fn host_attribute(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Attribute(
        target(o, "_targetType")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
        super::buff::attribute(o)?,
        AttributeSource::Host {
            current_hp: o.bool("_setCurrentHp")?,
        },
        o.word("_scaleVar")?,
    )))
}
pub(in crate::parts) fn raw(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    // 31A1EB4: ContainsKey's result is discarded, even when the key is new.
    Ok(Box::new(Op::Attribute(
        target(o, "_targetType")?,
        o.string("_blackBoardKey")?.into(),
        super::buff::attribute(o)?,
        AttributeSource::Raw,
        None,
    )))
}
pub(in crate::parts) fn sp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let ratio = o.bool("_isRatio")?;
    for key in [
        "_useProgressToFull",
        "_useProgressToReady",
        "_useProgressLayer",
    ] {
        if o.bool(key)? && !ratio {
            return Err(o.reject(key, Data("SP recovery timer progress is unavailable")));
        }
    }
    Ok(Box::new(Op::Sp(
        target(o, "_targetType")?,
        o.string("_blackboardKey")?.into(),
        ratio,
    )))
}
pub(in crate::parts) fn hp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Hp(
        target(o, "_targetType")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn sp_cost(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::SpCost(
        target(o, "_targetType")?,
        o.word("_blackboardKey")?.unwrap_or_default(),
    )))
}
pub(in crate::parts) fn record_hp(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::RecordHp(
        target(o, "_ownerType")?,
        o.word("_recordKey")?,
        one_of(
            o,
            "_recordType",
            &[
                ("hpRatio", HpRecord::Ratio),
                ("hp", HpRecord::Current),
                ("maxHp", HpRecord::Max),
            ],
            Data("require hpRatio, hp or maxHp"),
        )?,
        o.bool("_needOffset")?,
    )))
}
#[derive(Debug)]
struct Entry {
    shared: bool,
    key: String,
    uid: Option<Target>,
}
impl Entry {
    fn read(o: &mut Object<'_>) -> Result<Self> {
        let shared = one_of(
            o,
            "_blackboardSource",
            &[("CURRENT", false), ("PROJECTILE_SHARED", true)],
            Data("require an action blackboard source"),
        )?;
        let uid = one_of(
            o,
            "_keySource",
            &[("CONSTANT", false), ("TARGET_INSTANCE_UID", true)],
            Data("require an action key source"),
        )?;
        Ok(Self {
            shared,
            key: o.word("_blackboardKey")?.unwrap_or_default(),
            uid: uid.then_some(target(o, "_keyTargetType")?),
        })
    }
    /// 315CDA4: no fallback to the current board when a volley has none.
    fn resolve(
        &self,
        b: &B,
        current: Option<&BoardRef>,
        s: &Snapshot,
    ) -> Option<(BoardRef, String)> {
        let board = if self.shared {
            b.shot(s.projectile?).shared_board.as_ref()?
        } else {
            current?
        };
        let key = if let Some(target) = self.uid {
            let uid = b.instance_uid(b.action_target(s, target)?);
            if uid == 0 {
                return None;
            }
            uid.to_string()
        } else {
            self.key.clone()
        };
        (!key.is_empty()).then(|| (board.clone(), key))
    }
}
pub(in crate::parts) fn enemy_key(o: &mut Object<'_>, op: EnemyKey) -> Node {
    let skip = matches!(op, EnemyKey::Check) && o.bool("_doNotCheckSourceType")?;
    Ok(Box::new(Op::EnemyKey(
        target(o, "_source")?,
        target(o, "_target")?,
        op,
        skip,
    )))
}

pub(in crate::parts) fn has_key(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::HasKey(Entry::read(o)?)))
}
/// CheckBlackboardContainsKey.Execute 32D36C0.
pub(in crate::parts) fn contains_key(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::HasKey(Entry {
        shared: false,
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        uid: None,
    })))
}
pub(in crate::parts) fn assign(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::Assign {
        entry: Entry::read(o)?,
        copy: o.word("_copyFromKey")?,
        text: o.bool("_assignString")?,
        value: o.float("_value")?,
    }))
}
pub(in crate::parts) fn modify_str(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::ModifyStr {
        key: o.word("_blackboardKeys")?.unwrap_or_default(),
        from: o.word("_fromBlackboardKeys")?.unwrap_or_default(),
        value: o.word("_value")?.unwrap_or_default(),
        check: o.bool("_checkFromBlackboardValue")?,
    }))
}

pub(in crate::parts) fn modify(o: &mut Object<'_>, from_trait: bool) -> Node {
    Ok(Box::new(Op::Modify {
        from_trait: from_trait.then(|| target(o, "_targetType")).transpose()?,
        key: o.word("_blackboardKeys")?.unwrap_or_default(),
        from: o.word("_fromBlackboardKeys")?,
        value: o.float("_value")?,
        add: o.bool("_addBasedOriginValue")?,
        check: o.bool("_checkFromBlackboardValue")?,
    }))
}
pub(in crate::parts) fn assign_trait(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::AssignTrait {
        who: target(o, "_targetType")?,
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        value: o.float("_value")?,
    }))
}
pub(in crate::parts) fn calculate_trait(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::CalculateTrait {
        who: target(o, "_targetType")?,
        from: o.word("_fromBlackboardKey")?,
        add: o.word("_addBlackboardKey")?,
        target_key: o.word("_targetBlackboardKey")?.unwrap_or_default(),
        use_trait_add: o.bool("_useTraitBBToAdd")?,
        sub: o.bool("_isSub")?,
    }))
}
pub(in crate::parts) fn check_trait(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    Ok(Box::new(Op::CheckTrait {
        who: target(o, "_targetType")?,
        left: o.word("_leftBlackboardKey")?.unwrap_or_default(),
        right: o.word("_rightBlackboardKey")?,
        value: o.float("_rightValue")?,
        compare: Comparison::read(o, "_compareType")?,
    }))
}
pub(in crate::parts) fn calculate(o: &mut Object<'_>, _: &mut Site<'_, '_>) -> Node {
    let use_ability = o.bool("_useAbilityBlackboard")?;
    Ok(Box::new(Op::Calculate(Box::new(Calculation {
        ability: use_ability.then_some(o.word("_abilityName")?.unwrap_or_default()),
        input: o.word("_inputKey")?.unwrap_or_default(),
        output: o.word("_outputKey")?.unwrap_or_default(),
        multiply: o.word("_multiplyParamKey")?,
        divide: o.word("_dividedParamKey")?,
        add: o.word("_addParamKey")?,
        subtract: o.word("_minusParamKey")?,
        min: o.word("_minValueKey")?,
        max: o.word("_maxValueKey")?,
        remainder: o.bool("_useRemainder")?,
        absolute: o.bool("_finalAbs")?,
        ceil: o.bool("_finalCeil")?,
        floor: o.bool("_finalFloor")?,
        round: o.bool("_finalRound")?,
    }))))
}
impl ActionNode for Op {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut B,
        _: NodeRef<'_>,
        src: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        match self {
            // 2B868AC: Entity.id is the prefab key, not the level alias or instance UID.
            Self::EnemyKey(from, to, op, skip) => {
                let source = b.action_target(s, *from).filter(|&id| b.is_character(id));
                let Some(enemy) = b.action_target(s, *to).filter(|&id| b.is_enemy(id)) else {
                    return false;
                };
                let key = b.unit_key(enemy).to_owned();
                match (op, source) {
                    // 319EF44: only the local FP check can bypass the source type.
                    (EnemyKey::Check, _) => {
                        return (*skip || source.is_some()) && b.fp(src, &key, 0.) != Fp::from(0);
                    }
                    (_, None) => return false,
                    // 319EC4C / 333B724.
                    (EnemyKey::Assign, _) => b.write(src, &key, Value::Number(1.)),
                    (EnemyKey::AddShared, Some(id)) => {
                        b.shared_data(id).put(&key, Value::Number(1.))
                    }
                    // 333DF74: GetInt floors before comparing.
                    (EnemyKey::CheckShared, Some(id)) => {
                        return b.shared_data(id).int(&key).unwrap_or(0) != 0;
                    }
                }
                true
            }
            // 3218360: a missing float is still success, without a write.
            Self::CopyShared(who, key, output, to_shared) => {
                let Some(id) = b
                    .action_target(s, *who)
                    .filter(|&id| b.is_character(id) && !key.is_empty())
                else {
                    return false;
                };
                let out = output.as_deref().unwrap_or(key);
                if *to_shared {
                    if let Some(value) = b.board(src).number(key) {
                        b.shared_data(id).put(out, Value::Number(value));
                    }
                } else if let Some(value) = b.shared_data(id).number(key) {
                    b.write(src, out, Value::Number(value));
                }
                true
            }
            // AddCharacterSharedBlackboard 3217F58.
            Self::AddShared {
                target,
                is_string,
                key,
                key_from_bb,
                value,
                value_str,
                overwrite,
                use_value_key,
                value_key,
            } => {
                let Some(id) = b.operator(s, *target) else {
                    return false;
                };
                let resolved = key_from_bb
                    .as_deref()
                    .and_then(|k| b.board(src).text(k))
                    .or(key.as_deref());
                let Some(resolved) = resolved.filter(|k| !k.is_empty()).map(str::to_owned) else {
                    return false;
                };
                if *is_string {
                    let text = if *use_value_key {
                        value_key
                            .as_deref()
                            .and_then(|k| b.board(src).text(k))
                            .or(value_str.as_deref())
                            .unwrap_or("")
                    } else {
                        value_str.as_deref().unwrap_or("")
                    }
                    .to_owned();
                    b.shared_data(id).put(&resolved, Value::String(text));
                } else {
                    let num = if *use_value_key {
                        value_key
                            .as_deref()
                            .and_then(|k| b.board(src).number(k))
                            .unwrap_or(*value)
                    } else {
                        *value
                    };
                    let final_val = if *overwrite {
                        num
                    } else {
                        b.shared_data(id)
                            .number(&resolved)
                            .map_or(num, |prev| prev + num)
                    };
                    b.shared_data(id).put(&resolved, Value::Number(final_val));
                }
                true
            }
            // 319FD98 / 319FFE0: integer mode floors both inputs before addition.
            Self::Add {
                key,
                indirect,
                addition,
                delta,
                float,
                output,
                max,
            } => {
                let Some(h) = src else { return false };
                let bb = b.board(Some(h));
                let key = indirect.as_ref().and_then(|k| bb.text(k)).unwrap_or(key);
                if key.is_empty() {
                    return false;
                }
                let value = if *float {
                    let by = delta
                        .as_ref()
                        .and_then(|k| bb.number(k))
                        .unwrap_or(*addition as f32);
                    let sum = bb.number(key).unwrap_or(0.) + by;
                    max.as_ref()
                        .and_then(|k| bb.number(k))
                        .map_or(sum, |cap| sum.min(cap))
                } else {
                    let by = delta.as_ref().and_then(|k| bb.int(k)).unwrap_or(*addition);
                    let sum = bb.int(key).unwrap_or(0).wrapping_add(by);
                    max.as_ref()
                        .and_then(|k| bb.int(k))
                        .map_or(sum, |cap| sum.min(cap)) as f32
                };
                let to = output.as_deref().unwrap_or(key).to_owned();
                b.write(src, &to, Value::Number(value));
                true
            }
            // 319E154 / 2B5C940 / 2B8EFA4: not the sum of block volumes.
            // AssignTokenCntToBB 336B5F4; FetchTokenOrHost cap 2B5075C.
            Self::TokenCount(who, host, key) => {
                if key.is_empty() {
                    return false;
                }
                let Some(mut id) = b.action_target(s, *who).filter(|&id| b.is_character(id)) else {
                    return false;
                };
                if *host {
                    let Some(owner) = b.fetch_host(id) else {
                        return false;
                    };
                    id = owner;
                }
                let count = b.token_or_host(id).take(128).count();
                b.write(src, key, Value::Number(count as f32));
                true
            }
            Self::Blocked(who, key) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                if key.is_empty() || !(b.is_character(id) || b.is_enemy(id) && b.can_block(id)) {
                    return false;
                }
                b.write(src, key, Value::Number(b.unit(id).block.list.len() as f32));
                true
            }
            // 31AB6B8: returns true without writing when the character has no mainSkill.
            Self::SpCost(who, key) => {
                let Some(id) = b
                    .action_target(s, *who)
                    .filter(|&id| b.is_character(id) && !key.is_empty())
                else {
                    return false;
                };
                if b.has_skill(id) {
                    b.write(src, key, Value::Number(b.skill(id).config.cost as f32));
                }
                true
            }
            // 31A0B7C / 31A1EB4 / 31A1278: FetchHost is virtual; current HP overrides GetValue.
            Self::Attribute(who, key, attr, source, scale) => {
                let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let value = match source {
                    AttributeSource::Raw => b.unit(id).attributes.raw.get(*attr),
                    AttributeSource::Live => b.unit(id).get(*attr),
                    AttributeSource::Host { current_hp } => {
                        if src.is_none() || b.any_unit(id).is_none() {
                            return false;
                        }
                        let Some(host) = b.host_of(id) else {
                            return false;
                        };
                        let u = b.unit(host);
                        if *current_hp { u.hp } else { u.get(*attr) }
                    }
                };
                let factor = scale.as_ref().map_or(Fp::from(1), |k| b.fp(src, k, 1.));
                b.write(src, key, Value::Number((value * factor).as_float()));
                true
            }
            // 31A32D4: ratio takes precedence over every progress option.
            Self::Sp(who, key, ratio) => {
                let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let value = if *ratio {
                    b.sp_ratio(id)
                } else {
                    b.unit(id).sp.value()
                };
                b.write(src, key, Value::Number(value.as_float()));
                true
            }
            // 31A64D4, 31A65C0: without a board there is nothing to write to.
            Self::Hp(..) if src.is_none() => false,
            Self::Hp(who, key) => {
                let Some(id) = b.action_target(s, *who).filter(|_| !key.is_empty()) else {
                    return false;
                };
                let value = crate::parts::target::sort::hp_ratio(b, id);
                b.write(src, key, Value::Number(value.as_float()));
                true
            }
            // 3331E78: a Unit need not be alive. Offset the selected FP before Assign.
            Self::RecordHp(who, key, kind, offset) => {
                let Some(id) = b.action_target(s, *who) else {
                    return false;
                };
                let Some(unit) = b.any_unit(id) else {
                    return false;
                };
                let Some(key) = key else { return true };
                if src.is_none() {
                    return false;
                }
                let mut value = match kind {
                    HpRecord::Ratio => crate::parts::target::sort::hp_ratio(b, id),
                    HpRecord::Current => unit.hp,
                    HpRecord::Max => unit.max_hp(),
                };
                if *offset {
                    value = value + b.fp(src, "hp_ratio_offset", 0.);
                }
                b.write(src, key, Value::Number(value.as_float()));
                true
            }
            Self::Heal => s.modifier.is_heal(),
            Self::Scale(key) => {
                let m = &mut s.modifier;
                if m.is_cancelled() {
                    return false;
                }
                let key = match key {
                    Some(k) => k,
                    None if m.is_damage() => "damage_scale",
                    None if m.is_heal() => "heal_scale",
                    None => return true,
                };
                let by = src.map_or(Fp::from(1), |h| b.fp(Some(h), key, 1.));
                m.set_value(m.value() * by);
                true
            }
            Self::HasKey(entry) => entry
                .resolve(b, src, s)
                .is_some_and(|(board, key)| b.board(Some(&board)).has(&key)),
            Self::Assign {
                entry,
                copy,
                text,
                value,
            } => {
                let Some((board, key)) = entry.resolve(b, src, s) else {
                    return false;
                };
                let src = Some(&board);
                let bb = b.board(src);
                let v = if *text {
                    Value::String(
                        copy.as_ref()
                            .and_then(|k| bb.text(k))
                            .unwrap_or_default()
                            .into(),
                    )
                } else {
                    Value::Number(copy.as_ref().and_then(|k| bb.number(k)).unwrap_or(*value))
                };
                b.write(src, &key, v);
                true
            }
            // ModifyBlackboardStr 3338140: a missing copy reads empty, not the literal.
            Self::ModifyStr {
                key,
                from,
                value,
                check,
            } => {
                if key.is_empty() || src.is_none() || *check && !b.board(src).has(from) {
                    return false;
                }
                let text = if from.is_empty() {
                    value.clone()
                } else {
                    b.board(src).text(from).unwrap_or_default().into()
                };
                b.write(src, key, Value::String(text));
                true
            }
            // 3337EB4 / 33754E4: ContainsKey accepts text, TryGetFP does not. Only a copied FP can be added.
            Self::Modify {
                from_trait,
                key,
                from,
                value,
                add,
                check,
            } => {
                if key.is_empty() || src.is_none() {
                    return false;
                }
                let bb = if let Some(who) = from_trait {
                    let Some(a) = b.action_target(s, *who).and_then(|id| trait_ability(b, id))
                    else {
                        return false;
                    };
                    b.board(Some(&b.ability(&a).board))
                } else {
                    b.board(src)
                };
                if *check && !from.as_ref().is_some_and(|k| bb.has(k)) {
                    return false;
                }
                let number = match from.as_ref().and_then(|k| bb.number(k)).map(Fp::from_float) {
                    Some(n) if *add => (n + b.fp(src, key, 0.)).as_float(),
                    Some(n) => n.as_float(),
                    None => *value,
                };
                b.write(src, key, Value::Number(number));
                true
            }
            Self::Calculate(c) => {
                let h = if let Some(name) = &c.ability {
                    if name.is_empty() {
                        return false;
                    }
                    b.action_target(s, Target::BuffOwner)
                        .and_then(|id| b.named_ability(id, name))
                        .map(|a| b.ability(&a).board.clone())
                } else {
                    src.cloned()
                };
                let Some(h) = h else {
                    return false;
                };
                let bb = b.board(Some(&h));
                if !bb.has(&c.input) || c.output.is_empty() {
                    return false;
                }
                let get = |key: &Option<String>, default| {
                    key.as_ref().and_then(|k| bb.number(k)).unwrap_or(default)
                };
                let d = get(&c.divide, 1.);
                if d <= 0. {
                    return true;
                }
                let x = bb.number(&c.input).unwrap_or_default() * get(&c.multiply, 1.);
                let mut v = if c.remainder { x % d } else { x / d };
                // 319F898/319F8B0: either signed zero keeps the previous result, including its sign.
                let add = get(&c.add, 0.);
                let subtract = get(&c.subtract, 0.);
                if add != 0. {
                    v += add;
                }
                if subtract != 0. {
                    v -= subtract;
                }
                if c.absolute {
                    v = v.abs();
                }
                if c.ceil {
                    v = v.ceil();
                }
                if c.floor {
                    v = v.floor();
                }
                if c.round {
                    v = v.round_ties_even();
                }
                // 319FA64/319FA94: a tie selects the bound.
                if c.min.is_some() {
                    let min = get(&c.min, 0.);
                    v = if v > min { v } else { min };
                }
                if c.max.is_some() {
                    let max = get(&c.max, 0.);
                    v = if v < max { v } else { max };
                }
                b.write(Some(&h), &c.output, Value::Number(v));
                true
            }
            // 31A2750: AssignValueToTraitBB::Execute.
            Self::AssignTrait { who, key, value } => {
                if key.is_empty() {
                    return false;
                }
                let Some(a) = b.action_target(s, *who).and_then(|id| trait_ability(b, id)) else {
                    return false;
                };
                let h = b.ability(&a).board.clone();
                b.write(Some(&h), key, Value::Number(*value));
                true
            }
            // 31A23C0: CalculateTraitAbilityBlackboard::Execute.
            Self::CalculateTrait {
                who,
                from,
                add,
                target_key,
                use_trait_add,
                sub,
            } => {
                let Some(a) = b.action_target(s, *who).and_then(|id| trait_ability(b, id)) else {
                    return false;
                };
                let h = b.ability(&a).board.clone();
                let lhs = from
                    .as_ref()
                    .and_then(|k| b.board(Some(&h)).number(k))
                    .unwrap_or(0.);
                let result = if let Some(key) = add {
                    let rhs = if *use_trait_add {
                        b.board(Some(&h)).number(key)
                    } else {
                        b.board(src).number(key)
                    }
                    .unwrap_or(0.);
                    if *sub { lhs - rhs } else { lhs + rhs }
                } else {
                    lhs
                };
                b.write(Some(&h), target_key, Value::Number(result));
                true
            }
            // 31A2A34: CheckTraitAbilityBlackboard::Execute.
            Self::CheckTrait {
                who,
                left,
                right,
                value,
                compare,
            } => {
                let Some(a) = b.action_target(s, *who).and_then(|id| trait_ability(b, id)) else {
                    return false;
                };
                let bb = b.board(Some(&b.ability(&a).board));
                let lhs = bb.number(left).unwrap_or(0.);
                let rhs = right
                    .as_ref()
                    .map_or(*value, |k| bb.number(k).unwrap_or(0.));
                compare.test(Fp::from_float(lhs), Fp::from_float(rhs))
            }
        }
    }
}
