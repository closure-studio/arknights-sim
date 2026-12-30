//! Skill and revival actions. Target lookup and the executing board are those of the node,
//! not necessarily those of the owner of the skill.
use super::{Site, one_of, optional_key, target};
use crate::engine::{
    BattleController, BlackboardValue as Value, BuffEvent, Fp, InstanceId,
    action::{ALL, ActionNode, BoardRef, NodeRef, SourceType},
    context::{ActionTargetType, Layer, Snapshot},
};
use crate::entity::ProgressAction;
use crate::parts::target::Comparison;
use crate::read::{Object, Result, Rule::Data, Unused};

#[derive(Debug)]
struct Node(ActionTargetType, Action);
#[derive(Debug)]
enum Action {
    Free(bool),
    CastCost(i32, Option<String>, Option<String>),
    Manual(bool),
    HideRange(bool),
    Range(i32),
    Pending,
    Overload,
    Wake,
    Reborn,
    CheckReborn,
    Distance(String),
    Speed(String, [String; 3]),
    Mark(bool),
    Duration(Vec<i32>),
    Update(bool),
    Selector(String, bool, i32, Option<String>),
    Trigger(bool),
    Token(bool),
    /// Whom it is cast on, and whether that is the source of the projectile if there is nobody.
    Auto(bool, Option<(ActionTargetType, bool)>),
    Sp {
        cost: Option<String>,
        ratio: Option<String>,
        store: Option<String>,
        minimum: bool,
        only: bool,
    },
    Ammo(Box<crate::parts::skill::AmmoChange>),
    Progress(ProgressAction),
    Remaining(Comparison, Fp),
    Assign(Option<String>),
}
macro_rules! readers {
    ($($name:ident($n:ident,$key:literal) => $action:expr;)+) => {$(
        pub(in crate::parts) fn $name($n:&mut Object<'_>,_:&mut Site<'_,'_>)->Result<Box<dyn ActionNode>> {
            Ok(Box::new(Node(target($n,$key)?,$action)))
        }
    )+};
}
readers! {
    ammo(n,"_targetType")=>{
        let modify = n.bool("_modifyMaxCount")?;
        let restore = n.bool("_restoreMaxCount")?;
        let add = optional_key(n,"_addCountBBKey")?.filter(|_| !restore);
        let maximum = modify.then_some((add,n.int("_addCount")?,n.bool("_addCountUsePercent")?));
        let enabled = n.bool("_recoverEventCount")?;
        let key = optional_key(n,"_recoverCountBBKey")?.filter(|_| enabled);
        let base = n.int("_recoverCount")?;
        let percent = n.bool("_recoverCountUsePercent")?;
        let skip = n.bool("_recoverSkipLimitCheck")?;
        let recover = key.map(|key| (key,base,percent,skip));
        let consume = n.bool("_consumeEventCount")?;
        let count = n.int("_consumeCount")?;
        let consume = optional_key(n,"_consumeCountBBKey")?.filter(|_| consume).map(|key| (key,count));
        let discard = n.bool("_discardRemainingCount")?.then_some((n.bool("_discardSoft")?,n.bool("_triggerConsumeEvent")?));
        Action::Ammo(Box::new(crate::parts::skill::AmmoChange{maximum,recover,consume,discard,use_result:n.bool("_useEvtRetAsReturnValue")?}))
    };
    free(n,"_targetType")=>Action::Free(n.bool("_noSp")?);
    cast_cost(n,"_targetType")=>Action::CastCost(n.int("_value")?,optional_key(n,"_valueBbKey")?,optional_key(n,"_assignOldValueKey")?);
    manual(n,"_targetType")=>Action::Manual(n.bool("_value")?);
    hide_range(n,"_target")=>Action::HideRange(n.bool("_hide")?);
    range(n,"_targetType")=>Action::Range(n.int("_mode")?);
    duration(n,"_targetType")=>{
        let field=n.get("_checkTypes")?;
        let mut types=vec![];
        if !field.value.is_null(){for ty in field.items()? {types.push(match ty.string()? {"NONE"=>0,"AMMO"=>1,_=>return Err(ty.reject(Data("require NONE or AMMO")))});}}
        Action::Duration(types)
    };
    pending(n,"_targetType")=>Action::Pending;
    overload(n,"_targetType")=>Action::Overload;
    wake(n,"_targetType")=>Action::Wake;
    in_reborn(n,"_ownerType")=>Action::CheckReborn;
    reborn(n,"_targetType")=>{n.ignore(Unused::Native,&["_isForce"]);Action::Reborn};
    distance(n,"_targetType")=>Action::Distance(n.string("_blackboardKey")?.into());
    speed(n,"_targetType")=>{
        let key = n.string("_blackboardKey")?;
        let keys = ["dist","sample_duration","invalid_sample_count"].map(|suffix|format!("enemy_move_speed_state@{key}@{suffix}"));
        Action::Speed(key.into(),keys)
    };
    mark(n,"_target")=>Action::Mark(n.bool("_markInBlackboard")?);
    modify_board(n,"_targetType")=>Action::Update(n.bool("_updateSkillAbilitySelector")?);
    token(n,"_hostType")=>Action::Token(n.bool("_isAutoSkill")?);
    trigger(n,"_targetType")=>Action::Trigger(n.bool("_checkBeforeTrigger")?);
    auto(n,"_targetType")=>{
        let input=if n.bool("_useInputTarget")? {
            Some((target(n,"_inputTargetType")?,n.bool("_fallbackToProjectileSource")?))
        }else{n.ignore(Unused::Native,&["_fallbackToProjectileSource","_inputTargetType"]);None};
        Action::Auto(n.bool("_checkBeforeTrigger")?,input)
    };
    selector(n,"_targetType")=>Action::Selector(n.string("_blackboardKey")?.to_owned(),n.bool("_useNumberValue")?,n.int("_defaultNum")?,optional_key(n,"_defaultStr")?);
    modify_data(n,"_targetType")=>Action::Sp{cost:optional_key(n,"_spCostString")?,ratio:optional_key(n,"_updateSpCostViaMaxRatioKey")?,store:optional_key(n,"_assignOldValueKey")?,minimum:n.bool("_updateSkillSpCostMin")?,only:n.bool("_onlyUpdateSpCost")?};
    lock(n,"_targetType")=>Action::Progress(ProgressAction::Lock);
    unlock(n,"_targetType")=>Action::Progress(ProgressAction::Unlock);
    restore(n,"_targetType")=>Action::Progress(ProgressAction::Restore);
    remaining(n,"_ownerType")=>Action::Remaining(Comparison::read(n,"_condType")?,Fp::from_float(n.float("_compareValue")?));
    assign_progress(n,"_character")=>Action::Assign(optional_key(n,"_progressBBKey")?);
}
// Character.TriggerAutoSkill 2B6010C / 2A54460: an explicit request skips the tick's trigger search.
fn trigger_auto(b: &mut BattleController, id: InstanceId) -> bool {
    b.skill_available(id)
        && b.skill(id).kind == crate::stage::SkillType::Auto
        && b.skill(id).class.clone().use_skill(b, id)
}

impl ActionNode for Node {
    fn allowed_source(&self) -> SourceType {
        if matches!(self.1, Action::Distance(_)) {
            crate::engine::action::BUFF
        } else {
            ALL
        }
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        match &self.1 {
            Action::Wake => {
                b.raise(BuffEvent::NightmareWake, id, Layer::default());
            }
            Action::Reborn => return b.try_reborn(id, true),
            Action::Distance(key) => {
                if !b.is_enemy(id) {
                    return false;
                }
                b.write(board, key, Value::Number(b.enemy(id).travel.distance));
            }
            Action::Speed(key, [dist, time, invalid]) => {
                if !b.is_enemy(id) || key.is_empty() {
                    return false;
                }
                let sample = b.enemy(id).travel;
                let data = b.board(board);
                let distance = Fp::from_float(sample.distance);
                let mut speed = Fp::from(0);
                // Similar uses FP.EN2 (99EA174, 99EC80C), not the ordinary comparison tolerance.
                let similar = |a: Fp, b: Fp| (a - b).raw_value().abs() <= 42_949_673;
                if let (Some(d), Some(t), Some(n)) =
                    (data.number(dist), data.number(time), data.int(invalid))
                {
                    let (d, t) = (Fp::from_float(d), Fp::from_float(t));
                    if (!distance.below(d) || similar(distance, d))
                        && (!sample.sampled.below(t) || similar(sample.sampled, t))
                    {
                        if similar(sample.sampled, t) {
                            return true;
                        }
                        if n == sample.invalid {
                            speed = (distance - d).max(Fp::from(0)) / (sample.sampled - t);
                        }
                    }
                }
                b.write(board, dist, Value::Number(sample.distance));
                b.write(board, time, Value::Number(sample.sampled.as_float()));
                b.write(board, invalid, Value::Number(sample.invalid as f32));
                b.write(board, key, Value::Number(speed.as_float()));
            }
            Action::CheckReborn => return b.is_reborning(id),
            Action::Mark(write) => {
                let hp = b.unit(id).hp / b.unit(id).max_hp();
                if *write {
                    b.write(board, "max_hp_ratio", Value::Number(hp.as_float()));
                } else {
                    b.inherit_reborn_hp(id, hp);
                }
            }
            Action::Token(auto) => {
                if !b.is_character(id) {
                    return false;
                }
                // 32AAF38–32AB02C: a snapshot of the links, not a fold over cast results.
                for unit in b.token_or_host(id).collect::<Vec<_>>() {
                    if *auto {
                        trigger_auto(b, unit);
                    } else {
                        b.op_trig_skill(unit, true, false);
                    }
                }
            }
            Action::HideRange(_) | Action::Remaining(..) if !b.is_character(id) => return false,
            _ if !b.has_skill(id) => return false,
            // 32EEBAC / 32EEE0C: compare remaining progress, not the elapsed fraction.
            Action::Remaining(op, value) => return op.test(b.skill_progress(id), *value),
            Action::Duration(types) => return types.contains(&b.skill(id).duration_type),
            Action::Pending => b.skill_mut(id).state.pending_appear = true,
            Action::Range(mode) => b.skill_mut(id).ranges.index = *mode,
            Action::Free(value) => b.skill_mut(id).state.free = *value,
            // 32AD2AC precedes 32AD378 even when the two keys alias.
            Action::CastCost(default, key, store) => {
                if !b.unit(id).class.token_data().is_some_and(|t| t.trap) {
                    return false;
                }
                let Some(old) = b.skill(id).state.required_cost else {
                    return false;
                };
                let cost = key
                    .as_ref()
                    .and_then(|k| b.board(board).int(k))
                    .unwrap_or(*default);
                if let Some(k) = store {
                    b.write(board, k, Value::Number(old as f32));
                }
                b.skill_mut(id).state.required_cost = Some(cost);
            }
            // 32AD8B0: only a cast skill has the manual-only latch.
            Action::Manual(_) if !b.skill(id).fields.cast => return false,
            Action::Manual(value) => b.skill_mut(id).state.manual_only = *value,
            // 3366CA4: skills other than CastSkill also succeed, without a write.
            Action::HideRange(hide) => {
                if b.skill(id).fields.cast {
                    b.skill_mut(id).state.hide_range = *hide;
                }
            }
            Action::Overload => return b.force_overload(id),
            Action::Trigger(check) => {
                return (!check || b.skill_cast_check(id)) && b.op_trig_skill(id, true, false);
            }
            Action::Auto(check, input) => {
                if *check && !b.skill_available(id) {
                    return false;
                }
                // 32AA9AC: only look up the projectile source on a miss with fallback enabled.
                return if let Some((t, fallback)) = input {
                    let target = b.action_target(s, *t).or_else(|| {
                        if *fallback {
                            b.action_target(s, ActionTargetType::ProjectileSource)
                        } else {
                            None
                        }
                    });
                    b.use_auto_skill_to_target(id, target)
                } else {
                    trigger_auto(b, id)
                };
            }
            Action::Update(refresh) => {
                let a = b.main_skill(id);
                let values = b.board(board).clone();
                b.update_board(&a, &values);
                if *refresh {
                    b.update_selector(&a);
                }
            }
            Action::Selector(key, number, num, text) => {
                let data = b.board(board);
                if data.entries().is_empty() {
                    return false;
                }
                let value = if *number {
                    Value::Number(data.int(key).unwrap_or(*num) as f32)
                } else {
                    Value::String(
                        data.text(key)
                            .or(text.as_deref())
                            .unwrap_or_default()
                            .into(),
                    )
                };
                b.update_skill_selector(id, key, value);
            }
            // 31D6C3C: the previous value can itself supply an input to the update.
            Action::Sp {
                cost,
                ratio,
                store,
                minimum,
                only,
            } => {
                let mut config = b.skill(id).config;
                if let Some(k) = store {
                    b.write(board, k, Value::Number(config.cost as f32));
                }
                let values = b.board(board);
                config.cost = if let Some(k) = ratio {
                    (config.cost as f32 * values.number(k).unwrap_or(1.)).ceil() as i32
                } else {
                    cost.as_ref()
                        .and_then(|k| values.int(k))
                        .unwrap_or(config.cost)
                };
                b.update_sp_data(id, config, *only);
                if *minimum {
                    b.skill_mut(id).state.minimum = config.cost;
                }
            }
            Action::Ammo(change) => {
                let values = b.board(board).clone();
                return change.apply(b, id, s.buff, &values);
            }
            Action::Progress(action) => return b.progress_action(id, *action),
            Action::Assign(key) => {
                let Some(key) = key else { return false };
                if !b.skill_affecting(id) {
                    return false;
                }
                let progress = b.skill_progress(id);
                b.shared_data(id)
                    .put(key, Value::Number(progress.as_float()));
            }
        }
        true
    }
}

#[derive(Debug)]
struct Shared(u32, bool);
pub(in crate::parts) fn shared(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let mask = one_of(
        n,
        "_sharedFlags",
        &[
            ("IS_CONTINUOUS", 1),
            ("FORCE_TO_DISPLAY_NUMBER", 2),
            ("FORCE_NOT_TO_DISPLAY_SP", 4),
            ("DAMAGE_IS_UNDEADABLE_THIS_TIME", 8),
            ("DAMAGE_WITHOUT_MODIFY", 16),
            ("IS_ENVIRONMENT_DAMAGE", 32),
            ("FORCE_TO_DISPLAY_NEGATIVE_NUMER", 64),
            ("SKIP_MODIFIER_EVENT", 128),
            ("DAMAGE_CAN_HURT_SLEEPING_ENTITY", 256),
            ("LIFE_POINT_LOSS_BY_REACH_EXIT", 512),
            ("HEAL_CAN_GENERAL_SHIELD", 1024),
            ("FORCE_TO_DISPLAY_CRITICAL_NUMBER", 2048),
            ("ALLOW_ADD_TEMP_LIFE_POINT_FLAG", 4096),
            ("INSTANT_KILL_LIKE_DAMAGE", 8192),
            ("IS_ENVIRONMENT_ELEMENT_DAMAGE", 16384),
            ("SKIP_MODIFIER_CONSIDER_UNHURTABLE", 32768),
            ("IS_NOT_CHANGEABLE_VALUE_MODIFIER", 65536),
            ("IS_RETRIGGER_SKILL_USING", 0x20000),
            ("IS_CAST_SKILL_WITH_COST_USING", 0x40000),
            ("APPLY_TO_HAMMER_SUBCLASS_MAIN_TARGET", 0x80000),
            ("APPLY_TO_HAMMER_SUBCLASS_SPLASH_TARGET", 0x100000),
            ("IS_DEPLOY_COST_POST_DELTA", 0x200000),
        ],
        Data("require a shared modifier flag"),
    )?;
    Ok(Box::new(Shared(mask, n.bool("_isUnset")?)))
}
impl ActionNode for Shared {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        _: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        s.modifier.has(self.0) ^ self.1
    }
}
