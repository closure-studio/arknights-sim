//! Nodes for the tests of a battle: raw data, which the readers of loading turn into parts.
use super::BattleController;
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::{Blackboard, BlackboardValue, BuffEvent, BuffId, Fp, InstanceId};
use crate::entity::{AbilityId, Attribute, Buff, DamageType, Lists, Operation, Passive};
use crate::parts::buff::ATTRIBUTES;
use crate::parts::node::{Castable, Comes, Own, Subject, Templates, User, Whose};
use crate::read::Log;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// A raw node, with the entries of the board that it reads and the templates that it names.
#[derive(Clone, Debug)]
pub(super) struct Act {
    node: Value,
    board: Vec<(String, f32)>,
    templates: BTreeMap<String, Value>,
}

/// The node of this class with these fields.
pub(super) fn act(class: &str, mut fields: Value) -> Act {
    fields["$type"] = format!("Torappu.Battle.Action.Nodes+{class}, Assembly-CSharp").into();
    Act {
        node: fields,
        board: Vec::new(),
        templates: BTreeMap::new(),
    }
}

impl Act {
    fn with(mut self, key: &str, value: f32) -> Self {
        self.board.push((key.to_owned(), value));
        self
    }
    /// The same but for one field.
    pub fn but(mut self, field: &str, value: Value) -> Self {
        assert!(self.node.get(field).is_some(), "{field}");
        self.node[field] = value;
        self
    }
}

pub(super) fn always_next() -> Act {
    act("AlwaysNext", json!({}))
}

pub(super) fn if_not() -> Act {
    act("IfNot", json!({}))
}

pub(super) fn cost(delta: i32) -> Act {
    let key = format!("cost_{delta}");
    let fields = json!({
        "_sourceType": "BUFF_OWNER",
        "_forceToDisplayNumber": false,
        "_forceToDisplayNegativeNumber": false,
        "_blackboardKey": key,
    });
    act("ModifyCost", fields).with(&key, delta as f32)
}

pub(super) fn evade(mask: &str, share: f32) -> Act {
    let fields = json!({ "_damageMask": mask, "_applyWayFilter": "ALL" });
    act("Evade", fields).with("prob", share)
}

pub(super) fn atk_scale(by: f32) -> Act {
    let key = format!("atk_scale_{by}");
    let fields = json!({
        "_filterApplyWay": false,
        "_filterProjectileKey": "",
        "_applyWay": "NONE",
        "_defaultValue": 1.0,
        "_filterNoneApplyWay": false,
        "_cancelIfAtkScaleZero": false,
        "_atkScaleKey": key,
        "_overwriteAtkScale": false,
    });
    act("AtkScaleUp", fields).with(&key, by)
}

pub(super) fn damage_scale(by: f32) -> Act {
    let fields = json!({
        "_filterDamageType": true,
        "_damageMask": "ANY_ATTACK_EXCEPT_ELEMENT",
        "_filterApplyWay": false,
        "_applyWayFilter": "NONE",
        "_filterModifierKey": false,
        "_modifierKey": "",
        "_isOneMinus": false,
        "_isStackable": false,
        "_isValidStackCnt": false,
        "_cachedDeltaValueToBBKey": "",
        "_customKey": "",
    });
    act("DamageScale", fields).with("damage_scale", by)
}

pub(super) fn if_flies() -> Act {
    let fields = json!({
        "_targetType": "TARGET",
        "_motionMask": "FLY_ONLY",
        "_checkTargetAlive": false,
        "_checkApplyWay": false,
        "_checkTargetUnitType": false,
        "_unitType": "ENEMY",
        "_applyWay": "NONE",
        "_checkTargetFree": false,
        "_checkMotionTargetFree": false,
    });
    act("IfTarget", fields)
}

pub(super) fn if_blocked() -> Act {
    let fields = json!({
        "_targetType": "TARGET",
        "_checkBlockedBySource": false,
        "_checkBlockedBySourceToken": false,
        "_sourceType": "BUFF_SOURCE",
        "_checkBlockedCount": false,
    });
    act("CheckBlocked", fields)
}

/// A share of the maximum of the owner, of which no buff hears.
pub(super) fn heal(share: f32) -> Act {
    let fields = json!({
        "_healTarget": "BUFF_OWNER",
        "_getMaxHpFromTarget": false,
        "_ignoreHealFree": false,
        "_skipModifierEvent": true,
    });
    act("HealViaMaxHpRatio", fields).with("hp_ratio", share)
}

pub(super) fn consume() -> Act {
    let fields = json!({ "_blockThisHpSet": false, "_dontConsumeWhenUndeadable": true });
    act("ConsumeTrySetHpZeroModifier", fields)
}

pub(super) fn is_consumer() -> Act {
    act("IsConsumerOfTrySetHpZeroModifier", json!({}))
}

pub(super) fn finish_buff() -> Act {
    let fields = json!({ "_decCntIfStack": false, "_updateOverrideMap": true });
    act("FinishBuff", fields)
}

pub(super) fn finish_derived() -> Act {
    act("FinishDerivedBuff", json!({ "_updateOverrideMap": true }))
}

pub(super) fn clear_all(kept: &[&str]) -> Act {
    let fields = json!({
        "_targetType": "TARGET",
        "_alsoRemoveDurableBuff": false,
        "_retainedBuffsWhenClear": kept,
    });
    act("ClearAllBuffs", fields)
}

/// To this mode, or to the default one.
pub(super) fn switch_mode(mode: Option<usize>, restart: bool) -> Act {
    let fields = json!({
        "_modeIndex": mode.unwrap_or(0),
        "_loadModeFromBlackboard": false,
        "_restoreDefault": mode.is_none(),
        "_restartFSM": restart,
        "_targetType": "TARGET",
    });
    act("SwitchMode", fields)
}

pub(super) fn knockback(force: i32) -> Act {
    let fields = json!({
        "_source": "SOURCE",
        "_target": "TARGET",
        "_useSourceDirection": false,
        "_decreaseForceLevelWhenNotInDirection": 1,
    });
    act("Knockback", fields).with("force", force as f32)
}

/// The name that [`trigger`] gives the ability with this index.
pub(super) fn ability_name(index: usize) -> Option<String> {
    Some(format!("ability {index}"))
}

pub(super) fn trigger(ability: AbilityId, directly: bool) -> Act {
    let fields = json!({
        "_ownerType": "BUFF_OWNER",
        "_targetType": "BUFF_OWNER",
        "_abilityName": ability_name(ability.0),
        "_checkCanUseAblityFlag": false,
        "_castDirectly": directly,
        "_useFirstActiveAbility": false,
        "_useCastResult": false,
        "_triggerHostAbility": false,
        "_notInterruptAbilityIfCasting": false,
    });
    act("TriggerAbility", fields)
}

pub(super) fn interrupt() -> Act {
    let fields = json!({
        "_switchOutFromSkillState": false,
        "_interruptSkillSelf": false,
        "_charFrom": "BUFF_OWNER",
        "_resetAbilityCooldown": false,
        "_resetAbilityCooldownIgnoreAffecting": false,
    });
    act("InterruptCharacterSkill", fields)
}

pub(super) fn rally() -> Act {
    act("OnRallyPointLikeReborn", json!({ "_targetType": "TARGET" }))
}

pub(super) fn clear_sp() -> Act {
    let fields = json!({ "_forceFlag": false, "_charFrom": "BUFF_OWNER" });
    act("ClearCharacterSp", fields)
}

pub(super) fn show_sp() -> Act {
    let fields = json!({
        "_spShowBuffKey": "",
        "_isSelf": true,
        "_isSkillCountDown": false,
        "_advancedShowType": "NONE",
        "_targetType": "BUFF_OWNER",
    });
    act("SpShowBuff", fields)
}

/// A hit of `scale` on the enemies within a tile of the owner of the buff.
pub(super) fn area(scale: f32) -> Act {
    let options = json!({
        "targetSide": "ENEMY",
        "targetMotion": "WALK_ONLY",
        "targetCategory": "DEFAULT",
        "enableAdvancedOptions": true,
        "ignoreTargetFree": false,
        "onlyIgnoreSomeOfTargetFreeCase": false,
        "abnormalFlag": "E_NUM",
        "abnormalCombo": "E_NUM",
        "ignoreAllyTargetFree": false,
        "ignoreHealFree": false,
        "ignoreMotionMode": false,
        "ignoreTargetSide": false,
        "excludeSomeAbnormalFlags": false,
        "excludeAbnormalFlag": "E_NUM",
        "containSomeAbnormalFlags": false,
        "containAbnormalFlag": "E_NUM",
        "excludedBuffKeys": null,
        "purposeMask": "NONE",
        "professionMask": "NONE",
        "checkUnitType": false,
        "unitTypeMask": "NONE",
    });
    let fields = json!({
        "_useAbilitySourceSide": true,
        "_sourceType": "BUFF_SOURCE",
        "_targetType": "BUFF_OWNER",
        "_targetOptions": options,
        "_damageType": "MAGICAL",
        "_sourceApplyWay": "MELEE",
        "_excludeTarget": false,
        "_rangeId": "around",
        "_useRadius": false,
        "_useDynamicTreeForRadius": false,
        "_radius": 0.0,
        "_useAbilitySelector": false,
        "_abilityName": null,
        "_damageScale": "atk_scale",
        "_attackType": "NORMAL",
        "_createEffect": false,
        "_hitEffectKey": null,
        "_hitEffectUseSourceFaceTo": false,
        "_useDamageFromBB": false,
        "_damageKey": "",
        "_isNoSourceDamage": false,
        "_checkTargetAlive": false,
        "_modifierKey": "",
        "_maxTargetCountKey": "",
        "_filterType": "ALL",
        "_buffs": [],
    });
    act("AOEDamage", fields).with("atk_scale", scale)
}

/// One branch or the other by the mode of the owner.
pub(super) fn if_mode(mode: usize, then: Vec<Act>, otherwise: Vec<Act>) -> Act {
    let condition = act(
        "CheckUnitCurrentMode",
        json!({
            "_targetType": "BUFF_OWNER",
            "_checkCurModeIndex": mode,
            "_loadCurModeBbKey": "",
        }),
    );
    if_else(condition, then, otherwise)
}

pub(super) fn if_else(condition: Act, then: Vec<Act>, otherwise: Vec<Act>) -> Act {
    let raw = |acts: &[Act]| acts.iter().map(|act| act.node.clone()).collect::<Vec<_>>();
    let fields = json!({
        "_conditionNode": condition.node,
        "_succeedNodes": raw(&then),
        "_failNodes": raw(&otherwise),
    });
    let mut own = act("IfElse", fields);
    for act in [condition].into_iter().chain(then).chain(otherwise) {
        own.board.extend(act.board);
        own.templates.extend(act.templates);
    }
    own
}

/// The BuffData of a node: a buff without an end that shares its key with none.
#[derive(Clone)]
pub(super) struct New {
    pub key: String,
    pub grouped: bool,
    pub modifiers: Vec<(Attribute, Operation, f32)>,
    pub lists: Vec<(BuffEvent, Vec<Act>)>,
}

pub(super) fn new(key: &str, event: BuffEvent, acts: Vec<Act>) -> New {
    New {
        key: key.to_owned(),
        grouped: false,
        modifiers: Vec::new(),
        lists: vec![(event, acts)],
    }
}

/// CreateBuff of `new` for `owner`.
pub(super) fn give(owner: &str, new: New) -> Act {
    let modifiers: Vec<_> = new.modifiers.iter().map(modifier).collect();
    let buff = json!({
        "templateKey": new.key,
        "buffKey": new.key,
        "lifeTime": 0.0,
        "lifeTimeType": "INFINITY",
        "disableOverride": !new.grouped,
        "attributes": {
            "abnormalFlags": null,
            "abnormalImmunes": null,
            "abnormalAntis": null,
            "abnormalCombos": null,
            "abnormalComboImmunes": null,
            "attributeModifiers": modifiers,
        },
        "loadFromDB": false,
        "isDurableBuff": false,
        "isDamageMissable": false,
        "isSilenceable": false,
        "isStunnable": false,
        "isFreezable": false,
        "isLevitatable": false,
        "isGroundBoundable": false,
        "statusResistable": "AUTOMATIC",
        "independentCharacterSource": false,
        "overrideOnEventPriority": false,
        "onEventPriority": "DEFAULT",
        "durationKey": null,
        "remainingTimeKey": null,
        "stripBlackboardParamsWithBuffKey": false,
        "blackboard": [],
        "refreshRemainingTimeWhenStackMax": false,
        "clearAllStackCntWhenTimeUp": false,
        "maxStackCnt": 1,
        "maxValidStackCnt": -1,
        "takeSnapshotWhenExtend": false,
        "enableInitDirectionFromSource": false,
        "audioSignal": null,
        "overrideEffectKey": null,
        "triggerLifeType": "INFINITY",
        "triggerInterval": -1.0,
        "firstTriggerInterval": -1.0,
        "triggerCnt": 0,
        "waitFirstTriggerInterval": false,
        "overrideType": "DEFAULT",
        "overrideKey": null,
        "priority": -1,
        "priorityBBKeys": [],
    });
    let fields = json!({
        "_buffOwner": owner,
        "_useSpecialBuffSource": false,
        "_specialBuffSource": "BUFF_SOURCE",
        "_isDerivedBuff": false,
        "_finishDerivedBuffIfParentFinish": false,
        "_inherateSourceProjectileFromParentBuff": false,
        "_hookEffectKeyFromSourceProjectile": false,
        "_buff": buff,
    });
    let mut own = act("CreateBuff", fields);
    let (board, mut templates) = gather(&new.lists);
    templates.insert(new.key.clone(), template(&new.key, &new.lists));
    (own.board, own.templates) = (board, templates);
    own
}

fn modifier(&(attribute, operation, value): &(Attribute, Operation, f32)) -> Value {
    let (_, name) = ATTRIBUTES
        .into_iter()
        .find(|(own, _)| *own == attribute)
        .unwrap();
    json!({
        "attributeType": name.to_uppercase(),
        "formulaItem": match operation {
            Operation::Addition => "ADDITION",
            Operation::Multiplier => "MULTIPLIER",
            Operation::FinalAddition => "FINAL_ADDITION",
            Operation::FinalScaler => "FINAL_SCALER",
        },
        "loadFromBlackboard": false,
        "fetchBaseValueFromSourceEntity": false,
        "value": value,
    })
}

/// [`give`] to the owner, for a buff that ends with this one.
pub(super) fn derive(new: New) -> Act {
    give("BUFF_OWNER", new)
        .but("_isDerivedBuff", true.into())
        .but("_finishDerivedBuffIfParentFinish", true.into())
}

/// A buff for the owner that does nothing.
pub(super) fn create(key: &str) -> Act {
    let mut new = new(key, BuffEvent::BuffStart, vec![]);
    new.grouped = true;
    give("BUFF_OWNER", new)
}

fn template(key: &str, lists: &[(BuffEvent, Vec<Act>)]) -> Value {
    let raw = lists.iter().map(|(event, acts)| {
        let nodes = acts.iter().map(|act| act.node.clone()).collect::<Value>();
        (event.row().name.to_owned(), nodes)
    });
    json!({
        "templateKey": key,
        "effectKey": null,
        "onEventPriority": "DEFAULT",
        "eventToActions": raw.collect::<serde_json::Map<_, _>>(),
    })
}

type Needs = (Vec<(String, f32)>, BTreeMap<String, Value>);

fn gather(lists: &[(BuffEvent, Vec<Act>)]) -> Needs {
    let mut needs = Needs::default();
    for act in lists.iter().flat_map(|(_, acts)| acts) {
        needs.0.extend(act.board.iter().cloned());
        needs.1.extend(act.templates.clone());
    }
    needs
}

/// What loading makes of these: the board and the parts.
pub(super) fn read(lists: &[(BuffEvent, Vec<Act>)]) -> (Arc<Blackboard>, Lists) {
    let (entries, mut raw) = gather(lists);
    let mut board = Blackboard::default();
    for (key, value) in entries {
        let known = board.number(&key).is_none_or(|known| known == value);
        assert!(known, "one board has one value for {key}");
        board.put(&key, BlackboardValue::Number(value));
    }
    raw.insert("test".into(), template("test", lists));
    let around = [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)];
    let around = around.map(|(col, row)| json!({ "col": col, "row": row }));
    let ranges = json!({ "around": { "grids": around } });
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let log = Log::default();
    let mut templates = Templates::new(&raw, &ranges, &data);
    let castable = |index| Castable {
        name: ability_name(index),
        buffs: true,
    };
    templates.own = Own {
        abilities: Ok((0..64).map(castable).collect()),
        enters_state: false,
    };
    let to = Subject {
        comes: Comes::Given,
        whose: Whose::Same,
        key: "test",
        grouped: false,
    };
    let user = User {
        log: &log,
        file: Path::new("test"),
        path: "test",
    };
    let lists = templates.read(&["test"], to, &board, user);
    let failures = log.failures();
    assert!(failures.is_empty(), "{failures:?}");
    (board.into(), lists.unwrap())
}

/// `buff` with these nodes, in the group of its key.
pub(super) fn with(buff: Buff, lists: &[(BuffEvent, Vec<Act>)]) -> Passive {
    let (board, lists) = read(lists);
    Passive {
        group: Some(buff.group()),
        buff,
        board,
        lists,
    }
}

/// Runs a list as the buff `buff` of `id` does, with its own source, on `id` as the target.
pub(super) fn run(b: &mut BattleController, id: InstanceId, buff: u32, acts: &[Act]) -> bool {
    let mut snapshot = Snapshot {
        buff: Some(BuffId {
            target: id,
            uid: buff,
        }),
        source: Some(id),
        target: Some(id),
        ..b.snapshot()
    };
    run_as(b, acts, BUFF, &mut snapshot)
}

pub(super) fn run_as(
    b: &mut BattleController,
    acts: &[Act],
    source: SourceType,
    snapshot: &mut Snapshot,
) -> bool {
    let event = BuffEvent::TakeDamage;
    let (board, lists) = read(&[(event, acts.to_vec())]);
    let board = b.boards.insert(Blackboard::clone(&board));
    let list: &ActionList = &lists[&event];
    b.run_actions(list, Some(&board), source, snapshot)
}

/// A part of no class: the owner of the list strikes `on`, or itself, with this share of its attack.
#[derive(Debug)]
struct Strikes {
    on: Option<InstanceId>,
    scale: Fp,
}

/// The lists of a buff whose only node for `event` is such a strike.
pub(super) fn strikes(event: BuffEvent, on: Option<InstanceId>, scale: f32) -> Lists {
    let scale = Fp::from_float(scale);
    let list = ActionList::new(vec![Box::new(Strikes { on, scale })]);
    Arc::new([(event, list)].into())
}

impl ActionNode for Strikes {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let own = snapshot.buff.unwrap().target;
        let target = self.on.unwrap_or(own);
        let atk = battle.unit(own).atk() * self.scale;
        let amount = battle.unit(target).calculate(atk, DamageType::Arts);
        battle.settle(Some(own), target, amount, DamageType::Arts)
    }
}
