//! Nodes for the tests of a battle: raw data, which the readers of loading turn into parts.
use super::BattleController;
use super::buff_tests::{buff, run_for, strike, struck};
use super::event_tests::{costs, pays};
use super::side_tests::DATA;
use super::talent_tests::{keyed, neighbours, passive};
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{AttackInfo, Layer, Snapshot};
use crate::engine::{
    Blackboard, BlackboardValue, BuffEvent, BuffId, CancelReason, Fp, InstanceId, Modifier,
    ObjectPtr,
};
use crate::entity::{
    AbilityBuff, Attribute, Buff, BuffData, BuffTemplate, ComponentKey, DamageType, LifeType,
    Lists, Operation, Unit,
};
use crate::parts::NODES;
use crate::parts::buff::BuffTable;
use crate::parts::node::{Site, Subject, Templates, User};
use crate::read::{Failure, Log, Object, Result};
use crate::stage::Run;
use crate::trace::Event;
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

/// A raw node, with the entries of the board that it reads and the templates that it names.
#[derive(Clone, Debug)]
pub(super) struct Act {
    node: Value,
    board: Vec<(String, BlackboardValue)>,
    templates: BTreeMap<String, Value>,
}

pub(super) fn shipped_act(key: &str, class: &str) -> Act {
    static RAW: std::sync::LazyLock<Value> = std::sync::LazyLock::new(|| {
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("data/battle/buff_template_data.json");
        Log::load(|log| log.json(&file)).unwrap()
    });
    let row = crate::stage::prefab::shipped::pick(&RAW[key], class)
        .unwrap_or_else(|| panic!("{class} in {key}"));
    act(class, row.clone())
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
    pub(super) fn with(mut self, key: &str, value: f32) -> Self {
        let value = BlackboardValue::Number(value);
        self.board.push((key.to_owned(), value));
        self
    }
    pub(super) fn says(mut self, key: &str, value: &str) -> Self {
        let value = BlackboardValue::String(value.to_owned());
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

pub(super) fn trigger(ability: ComponentKey, directly: bool) -> Act {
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

/// The TargetOptions of a node or a validator: every enemy on the ground whom an attack may take.
pub(super) fn options() -> Value {
    json!({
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
    })
}

/// A hit of `scale` on the enemies within a tile of the owner of the buff.
pub(super) fn area(scale: f32) -> Act {
    let fields = json!({
        "_useAbilitySourceSide": true,
        "_sourceType": "BUFF_SOURCE",
        "_targetType": "BUFF_OWNER",
        "_targetOptions": options(),
        "_damageType": "MAGICAL",
        "_sourceApplyWay": "MELEE",
        "_excludeTarget": false,
        "_rangeId": "x-5",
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
    let name = unused(&new.key);
    let buff = json!({
        "templateKey": name,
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
    templates.insert(name.clone(), template(&name, &new.lists));
    (own.board, own.templates) = (board, templates);
    own
}

fn modifier(&(attribute, operation, value): &(Attribute, Operation, f32)) -> Value {
    json!({
        "attributeType": attribute.row().name.to_uppercase(),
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

type Needs = (Vec<(String, BlackboardValue)>, BTreeMap<String, Value>);

fn gather(lists: &[(BuffEvent, Vec<Act>)]) -> Needs {
    let mut needs = Needs::default();
    for act in lists.iter().flat_map(|(_, acts)| acts) {
        needs.0.extend(act.board.iter().cloned());
        needs.1.extend(act.templates.clone());
    }
    needs
}

thread_local! {
    /// The templates that the test of this thread has made.
    static TEMPLATES: RefCell<BTreeMap<String, BuffTemplate>> = const { RefCell::new(BTreeMap::new()) };
    static COUNT_OF_NAMES: RefCell<u32> = const { RefCell::new(0) };
}

/// A name that no other template of the test has.
fn unused(key: &str) -> String {
    COUNT_OF_NAMES.with_borrow_mut(|count| {
        *count += 1;
        format!("{key}#{count}")
    })
}

/// The name of a new template with these nodes.
pub(super) fn named(lists: Lists) -> Option<String> {
    let name = unused("parts");
    let template = BuffTemplate { priority: 0, lists };
    TEMPLATES.with_borrow_mut(|known| known.insert(name.clone(), template));
    Some(name)
}

/// Gives the template of `given` this `onEventPriority`.
pub(super) fn prefer(given: &AbilityBuff, priority: i32) {
    let name = given.data.template.as_ref().unwrap();
    TEMPLATES.with_borrow_mut(|known| known.get_mut(name).unwrap().priority = priority);
}

/// The nodes that its template has for `event`.
fn nodes_of(given: &AbilityBuff, event: BuffEvent) -> ActionList {
    let name = given.data.template.as_ref().unwrap();
    TEMPLATES.with_borrow(|known| known[name].lists[&event].clone())
}

/// Gives `run` the templates that the test has made so far.
pub(super) fn learn(run: &mut Run) {
    TEMPLATES.with_borrow(|known| run.templates.extend(known.clone()));
}

impl BattleController {
    /// [`Self::new_buff`] of a buff with a template of the test. Returns its UID, or zero without one.
    pub(super) fn put(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        given: AbilityBuff,
    ) -> u32 {
        let new = self.bring(target, source, given);
        new.map_or(0, |new| new.uid)
    }
    pub(super) fn bring(
        &mut self,
        target: InstanceId,
        source: Option<InstanceId>,
        given: AbilityBuff,
    ) -> Option<BuffId> {
        learn(Arc::make_mut(&mut self.running_game().run));
        self.new_buff(target, source, &given, None)
    }
    pub(super) fn end_buff(&mut self, target: InstanceId, uid: u32) -> bool {
        self.mark_finish(BuffId { target, uid }, true)
    }
}

impl Unit {
    /// Attributes.OverwriteRawData 26FCA94, of which nobody hears.
    pub(crate) fn overwrite(&mut self, attribute: Attribute, value: Fp) {
        self.attributes.raw.set(attribute, value);
        self.attributes.mark(attribute);
    }
}

impl AbilityBuff {
    /// Its data, for a change of the test.
    pub(super) fn edit(&mut self) -> &mut BuffData {
        Arc::make_mut(&mut self.data)
    }
    pub(super) fn lasts(mut self, seconds: f32) -> Self {
        let data = self.edit();
        (data.life, data.lifetime) = (LifeType::Limited, Fp::from_float(seconds));
        self
    }
    /// `buff` with the nodes of this one.
    pub(super) fn like(self, buff: Buff) -> Self {
        let data = BuffData {
            template: self.data.template.clone(),
            alone: self.data.alone,
            ..buff.into()
        };
        Self {
            data: data.into(),
            ..self
        }
    }
}

/// What loading makes of these: the board and the name of the template.
pub(super) fn read(lists: &[(BuffEvent, Vec<Act>)]) -> (Arc<Blackboard>, String) {
    let (board, name, failures) = attempt(lists);
    assert!(failures.is_empty(), "{failures:?}");
    (board, name)
}

/// The field that loading refuses in this node, and why.
pub(super) fn refused(act: Act) -> (String, String) {
    let (.., failures) = attempt(&[(BuffEvent::TakeDamage, vec![act])]);
    let [Failure::Refused { path, rule, .. }] = &failures[..] else {
        panic!("{failures:?}");
    };
    let field = path.rsplit('.').next().unwrap();
    (field.to_owned(), rule.text().to_owned())
}

fn attempt(lists: &[(BuffEvent, Vec<Act>)]) -> (Arc<Blackboard>, String, Vec<Failure>) {
    let (entries, mut raw) = gather(lists);
    let mut board = Blackboard::default();
    for (key, value) in entries {
        let mut known = board.entries().iter().filter(|(own, _)| *own == key);
        let known = known.all(|(_, known)| *known == value);
        assert!(known, "one board has one value for {key}");
        board.put(&key, value);
    }
    let name = unused("test");
    raw.insert(name.clone(), template(&name, lists));
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("data");
    let log = Log::default();
    let nodes = [NODES, &[("Echo", echo)]].concat();
    let (buffs, breaks) = (BuffTable::new(&data), BTreeMap::new());
    let mut templates = Templates::new(&nodes, &raw, (&buffs, &breaks), (&data, &DATA.1));
    let to = Subject { own: true };
    let user = User {
        log: &log,
        file: Path::new("test"),
        path: "test",
    };
    let read = templates.read(&[(&name, to)], &board, user);
    let failures = log.failures();
    if failures.is_empty() {
        read.unwrap();
    }
    TEMPLATES.with_borrow_mut(|known| known.extend(templates.read));
    (board.into(), name, failures)
}

/// `buff` with these nodes, in the group of its key.
pub(super) fn with(buff: Buff, lists: &[(BuffEvent, Vec<Act>)]) -> AbilityBuff {
    let (board, template) = read(lists);
    let data = BuffData {
        template: Some(template),
        ..buff.into()
    };
    AbilityBuff {
        data: data.into(),
        board,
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
    let made = read(&[(BuffEvent::TakeDamage, acts.to_vec())]);
    execute(b, made, source, snapshot)
}

pub(super) fn execute(
    b: &mut BattleController,
    (board, template): (Arc<Blackboard>, String),
    source: SourceType,
    snapshot: &mut Snapshot,
) -> bool {
    let event = BuffEvent::TakeDamage;
    let board = b.boards.insert(Blackboard::clone(&board));
    let run = Arc::make_mut(&mut b.running_game().run);
    learn(run);
    let list = run.templates[&template].lists[&event].clone();
    b.run_actions(&list, Some(&board), source, snapshot)
}

/// A part of no class: the owner of the list strikes `on`, or itself, with this share of its attack.
#[derive(Debug)]
struct Strikes {
    on: Option<InstanceId>,
    scale: Fp,
}

/// The template of a buff whose only node for `event` is such a strike.
pub(super) fn strikes(event: BuffEvent, on: Option<InstanceId>, scale: f32) -> Option<String> {
    let scale = Fp::from_float(scale);
    let list = ActionList::new(vec![Box::new(Strikes { on, scale })]);
    named(Arc::new([(event, list)].into()))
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
        let info = AttackInfo::new(atk, DamageType::Arts, Fp::from(1));
        strike(battle, Some(own), target, &info)
    }
}

/// The key of the count of an [`Echo`].
const COUNT: &str = "count";

/// A part that only the table of the tests has. It counts its runs in the board of its buff and changes the
/// cost by the count. Until the third it strikes its owner once more, first in a clone of the battle.
#[derive(Debug)]
struct Echo {
    key: String,
}

fn echo(node: &mut Object<'_>, _: &mut Site<'_, '_>) -> Result<Box<dyn ActionNode>> {
    let key = node.get("_key")?.string()?.to_owned();
    Ok(Box::new(Echo { key }))
}

impl ActionNode for Echo {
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
        let count = |b: &BattleController| b.board(board).int(&self.key).unwrap_or(0);
        let runs = count(battle) + 1;
        battle.write(board, &self.key, BlackboardValue::Number(runs as f32));
        battle.modify_cost(None, runs);
        if runs < 3 {
            let own = snapshot.buff.unwrap().target;
            let mut copy = battle.clone();
            hit(&mut copy, own);
            // Nothing runs in the clone, so that it counts as deep as it needs, and in a board of its own.
            assert_eq!((count(&copy), count(battle)), (3, runs));
            hit(battle, own);
        }
        true
    }
}

fn hit(b: &mut BattleController, id: InstanceId) {
    struck(b, None, id, Fp::from(100), DamageType::Physical);
}

// 3302620, 3302790 and seq 1099507: use the modifier, not the buff's recipient.
#[test]
fn trigger_ability_casts_from_modifier_source_to_modifier_target() {
    let (mut b, owner, target) = neighbours();
    let ability =
        super::ability_component_tests::install(&mut b, owner, super::sequence_tests::gives("one"));
    let node = shipped_act("tomimi_s_2[aoe_attack]", "TriggerAbility")
        .but("_abilityName", json!("ability"));
    for (field, invalid) in [
        ("_ownerType", json!("TARGET")),
        ("_targetType", json!("BUFF_OWNER")),
        ("_triggerHostAbility", json!(true)),
        ("_castDirectly", json!(true)),
        ("_useFirstActiveAbility", json!(true)),
    ] {
        assert_eq!(refused(node.clone().but(field, invalid)).0, field);
    }
    let mut snap = b.snapshot();
    snap.buff = Some(BuffId { target, uid: 0 });
    snap.modifier.target = Some(ObjectPtr::new(&b, target));
    let nodes = &[node];
    assert!(!run_as(&mut b, nodes, BUFF, &mut snap));
    snap.modifier.source = Some(ObjectPtr::new(&b, owner));
    assert!(run_as(&mut b, nodes, BUFF, &mut snap));
    assert_eq!(
        b.ability(&ability).cast.input.unwrap().lock(&b),
        Some(target)
    );
    let from = b.instance_uid(owner);
    let to = b.instance_uid(target);
    assert!(b.trace().unwrap().iter().any(|r| matches!(r.event,
        Event::Cast3 { uid, target, .. } if uid == from && target == to)));
    // A missing target goes to CastToTarget, not to the buff owner. This ability allows a direct cast.
    snap.modifier.target = None;
    assert!(run_as(&mut b, nodes, BUFF, &mut snap));
    assert!(b.ability(&ability).cast.input.is_none());
    assert!(matches!(b.trace().unwrap().last().unwrap().event,
        Event::Cast3 { uid, target: 0, .. } if uid == from));
}

/// Chapter 7: a class of its own takes one line in the table and changes neither the events nor what runs the
/// nodes. The event reaches it, its board lasts, and it hears twice of its event within itself (2741C84).
#[test]
fn a_part_of_the_table_runs_as_every_other() {
    let (mut b, _, rangers) = neighbours();
    let echo = vec![act("Echo", json!({ "_key": COUNT }))];
    b.put(rangers, None, passive("echo", BuffEvent::TakeDamage, echo));
    assert_eq!(costs(&mut b, |b| hit(b, rangers)), [1, 2]);
    assert_eq!(costs(&mut b, |b| hit(b, rangers)), [3]);
}

/// Changes the cost by the entry `sum`.
fn pay_sum() -> Act {
    cost(0).but("_blackboardKey", "sum".into())
}

/// Half of the hit, with what that takes off added to the entry `sum`.
fn halve() -> Act {
    damage_scale(0.5).but("_cachedDeltaValueToBBKey", "sum".into())
}

/// 273F7A4: each buff has a board of its own, though the buffs of one template share the nodes. What a node
/// writes is there for the next one and for the next event. A new buff takes the board as it is (31B15B4), and
/// what is written afterwards stays apart.
#[test]
fn a_buff_keeps_what_its_nodes_write_to_itself() {
    let (mut b, _, rangers) = neighbours();
    let strike = |b: &mut BattleController| {
        struck(b, None, rangers, Fp::from(4000), DamageType::Arts);
        // It lives on.
        b.unit_mut(rangers).hp = Fp::from(5000);
    };
    b.unit_mut(rangers).hp = Fp::from(5000);
    let child = new("child", BuffEvent::BuffFinish, vec![pay_sum()]);
    let nodes = vec![halve(), pay_sum(), give("BUFF_OWNER", child)];
    let mut twice = passive("twice", BuffEvent::TakeDamage, nodes);
    twice.edit().alone = true;
    b.put(rangers, None, twice.clone());
    b.put(rangers, None, twice);
    assert_eq!(costs(&mut b, strike), [-2000, -1000]);
    assert_eq!(costs(&mut b, strike), [-4000, -2000]);
    // Each child has the sum of its time.
    let children = keyed(&b, rangers, "child").into_iter().map(|child| {
        costs(&mut b, |b| {
            b.end_buff(rangers, child);
            b.finish_buffs(rangers);
        })
    });
    let children: Vec<_> = children.collect();
    assert_eq!(children, [[-2000], [-1000], [-4000], [-2000]]);
}

/// 273FAF4: a buff finds its template by the key, so two of them can create each other, as
/// `mudrok_t_1[recharge]` and `mudrok_t_1[shield_a]` do. Loading once refused that.
#[test]
fn two_templates_can_create_each_other() {
    let (mut b, _, rangers) = neighbours();
    let event = BuffEvent::TakeDamage;
    let ends = |key| give("BUFF_OWNER", new(key, event, vec![finish_buff()]));
    let (mut one, other) = (ends("one"), ends("other"));
    one.templates.extend(other.templates.clone());
    for (of, creates) in [(one.clone(), other.clone()), (other, one.clone())] {
        let template = of.node["_buff"]["templateKey"].as_str().unwrap();
        let nodes = &mut one.templates.get_mut(template).unwrap()["eventToActions"];
        let nodes = nodes[event.row().name].as_array_mut().unwrap();
        nodes.push(creates.node);
    }
    b.put(
        rangers,
        None,
        passive("first", event, vec![finish_buff(), one]),
    );
    let lasting = |b: &BattleController| ["one", "other"].map(|key| keyed(b, rangers, key).len());
    for expected in [[1, 0], [0, 1], [1, 0]] {
        hit(&mut b, rangers);
        assert_eq!(lasting(&b), expected);
    }
}

/// The modifier of a hit of 100, which nothing reduces.
pub(super) fn damage(
    b: &BattleController,
    source: Option<InstanceId>,
    target: InstanceId,
    damage: DamageType,
) -> Modifier {
    let info = AttackInfo::new(Fp::from(100), damage, Fp::from(1));
    let source = source.map(|id| ObjectPtr::new(b, id));
    Modifier::damage(Fp::from(100), &info, source, ObjectPtr::new(b, target))
}

/// Runs `acts` for `source` with a hit of 100 of the first of `neighbours` on the second.
fn on_hit(
    acts: &[Act],
    source: SourceType,
    edit: impl FnOnce(&mut Modifier),
) -> (BattleController, Snapshot, usize) {
    let (mut b, croissant, rangers) = neighbours();
    let mut hit = damage(&b, Some(croissant), rangers, DamageType::Physical);
    edit(&mut hit);
    let mut snapshot = Snapshot {
        target: Some(rangers),
        modifier: hit,
        ..b.snapshot()
    };
    let from = b.trace().unwrap().len();
    run_as(&mut b, acts, source, &mut snapshot);
    let rows = b.trace().unwrap()[from..].iter();
    let draws = rows.filter(|row| matches!(row.event, Event::Draw { .. }));
    let draws = draws.count();
    (b, snapshot, draws)
}

#[test]
fn hit_filters_require_the_way_and_the_custom_key() {
    let scale = damage_scale(0.5)
        .but("_filterApplyWay", true.into())
        .but("_applyWayFilter", "MELEE".into())
        .but("_filterModifierKey", true.into())
        .but("_modifierKey", "normal_attack".into());
    for (way, key, expected) in [
        (1, false, 100),
        (2, true, 100),
        (3, true, 100),
        (1, true, 50),
    ] {
        let (_, s, _) = on_hit(std::slice::from_ref(&scale), BUFF, |hit| {
            hit.apply_way = way;
            if key {
                hit.add_key("normal_attack");
            }
        });
        assert_eq!(s.modifier.value(), Fp::from(expected));
    }
    let skip = evade("PHYSICAL", 1.).but("_applyWayFilter", "RANGED".into());
    let (_, s, draws) = on_hit(&[skip], BUFF, |hit| hit.apply_way = 1);
    assert!(!s.modifier.is_cancelled());
    assert_eq!(draws, 0);
}

/// 32E3520: the condition runs whatever its source and its own condition say, here IfNot first in its list and
/// a class for buffs only (32796BC). The branch shares the snapshot with the nodes after the IfElse, and an
/// empty one is a success (33772D4).
#[test]
fn a_branch_shares_the_snapshot_and_its_condition_always_runs() {
    let change = |acts: &[Act]| {
        let (_, snapshot, _) = on_hit(acts, 2, |_| {});
        snapshot.modifier.final_delta()
    };
    let half = || damage_scale(0.5);
    let both = [if_else(if_not(), vec![half()], vec![]), half()];
    assert_eq!(change(&both), Fp::from(-25));
    let other = [if_else(is_consumer(), vec![], vec![half()]), half()];
    assert_eq!(change(&other), Fp::from(-25));
    assert_eq!(change(&[is_consumer(), half()]), Fp::from(-100));
    let empty = [if_else(is_consumer(), vec![half()], vec![]), half()];
    assert_eq!(change(&empty), Fp::from(-50));
}

/// Evade 31D8BF4 draws only for a hit that it can cancel, and Dice 3B38E30 only for a chance above 1e-5.
#[test]
fn an_evasion_that_cannot_be_draws_nothing() {
    let draws = |act: Act, edit: fn(&mut Modifier)| on_hit(&[act], BUFF, edit).2;
    let sure = || evade("PHYSICAL", 1.);
    assert_eq!(draws(sure(), |_| {}), 1);
    let cancel = |hit: &mut Modifier| assert!(hit.cancel(CancelReason::Miss));
    assert_eq!(draws(sure(), cancel), 0);
    assert_eq!(draws(sure(), |hit| hit.damage = Some(DamageType::Arts)), 0);
    assert_eq!(draws(evade("PHYSICAL", 1.1e-5), |_| {}), 1);
    assert_eq!(draws(evade("PHYSICAL", 0.), |_| {}), 0);
    let mut absent = sure();
    absent.board.clear();
    assert_eq!(draws(absent, |_| {}), 0);
}

/// No node asks which event brings it: one that ends its buff does so in each, also with an IfElse around it.
#[test]
fn a_node_runs_in_any_event() {
    use BuffEvent::{GameOver, OwnerLocate, ProjectileBorn, TargetKilled};
    for event in [GameOver, OwnerLocate, ProjectileBorn, TargetKilled] {
        let (mut b, _, rangers) = neighbours();
        let ends = if_else(if_not(), vec![finish_buff()], vec![]);
        b.put(rangers, None, passive("ends", event, vec![ends]));
        b.raise(event, rangers, Layer::default());
        assert!(keyed(&b, rangers, "ends").is_empty(), "{event:?}");
    }
}

/// A part of no class: its nodes run with another target, which the nodes after it do not see.
#[derive(Debug)]
struct For(Option<InstanceId>, ActionList);

impl ActionNode for For {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let own = snapshot.target;
        snapshot.target = self.0.or(own);
        let result = battle.run_actions(&self.1, board, source, snapshot);
        snapshot.target = own;
        result
    }
}

#[test]
fn a_list_runs_for_another_unit_with_the_same_function() {
    let (mut b, croissant, rangers) = neighbours();
    let event = BuffEvent::TakeDamage;
    let mark = give("TARGET", new("mark", event, vec![]));
    let mut passive = passive("own", event, vec![mark]);
    let marks = nodes_of(&passive, event);
    let own = [Some(croissant), None]
        .map(|id| -> Box<dyn ActionNode> { Box::new(For(id, marks.clone())) });
    passive.edit().template = named(Arc::new([(event, ActionList::new(own.into()))].into()));
    b.put(rangers, None, passive);
    hit(&mut b, rangers);
    let marked = [croissant, rangers].map(|id| keyed(&b, id, "mark").len());
    assert_eq!(marked, [1, 1]);
}

/// A part of no class, which forgets the modifier.
#[derive(Debug)]
struct Forgets(ActionList);

impl ActionNode for Forgets {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        source: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        snapshot.modifier = Modifier::default();
        battle.run_actions(&self.0, board, source, snapshot)
    }
}

/// 2781E24: a node changes its snapshot and not the context. An event within it still has the modifier of the
/// one outside, and ON_AFTER_OUTPUT_DAMAGE takes nothing back for the next buff (2749CB0).
#[test]
fn an_event_within_takes_the_context_and_not_the_snapshot() {
    let (mut b, croissant, rangers) = neighbours();
    let event = BuffEvent::AfterOutputDamage;
    let mark = |key: &str| give("MODIFIER_TARGET", new(key, BuffEvent::TakeDamage, vec![]));
    let within = new("within", BuffEvent::BuffStart, vec![mark("inner")]);
    let nodes = vec![give("BUFF_OWNER", within), mark("lost")];
    let mut first = passive("first", event, nodes);
    let forgets = ActionList::new(vec![Box::new(Forgets(nodes_of(&first, event)))]);
    first.edit().template = named(Arc::new([(event, forgets)].into()));
    b.put(rangers, None, first);
    b.put(rangers, None, passive("second", event, vec![mark("next")]));
    struck(
        &mut b,
        Some(rangers),
        croissant,
        Fp::from(100),
        DamageType::Physical,
    );
    let marked = ["lost", "inner", "next"].map(|key| keyed(&b, croissant, key).len());
    assert_eq!(marked, [0, 1, 1]);
}

/// Reset 273F160 reads the time that is left apart from the lifetime (273F7F0-8A8), and from the board as it is
/// now (31B15B4): here a node has written the entry within the event. Once the entry had no effect and the new
/// buff its 5 s left.
#[test]
fn a_new_buff_has_the_time_left_that_a_node_has_written() {
    let (mut b, _, rangers) = neighbours();
    let mut child = give("BUFF_OWNER", new("child", BuffEvent::BuffFinish, vec![]));
    let data = &mut child.node["_buff"];
    (data["lifeTimeType"], data["lifeTime"]) = (json!("LIMITED"), json!(5.));
    let scale = damage_scale(1.5).but("_cachedDeltaValueToBBKey", "buff_remaining_time".into());
    let nodes = vec![scale, child];
    b.put(rangers, None, passive("own", BuffEvent::TakeDamage, nodes));
    struck(&mut b, None, rangers, Fp::from(2), DamageType::Arts);
    let child = b.unit(rangers).buffs.iter().last().unwrap();
    assert_eq!(child.data.key, "child");
    let times = (child.lifetime, child.remaining);
    assert_eq!(times, (Fp::from(5), Fp::from(1)));
    run_for(&mut b, 30);
    assert_eq!(keyed(&b, rangers, "child").len(), 1);
    run_for(&mut b, 1);
    assert!(keyed(&b, rangers, "child").is_empty());
}

/// Reset 273FB00 asks for the priority before it decides about a group (273FB5C). Once a buff with
/// `disableOverride` had none.
#[test]
fn a_buff_has_its_priority_with_and_without_a_group() {
    let (mut b, _, rangers) = neighbours();
    let mut own = pays("own", &[]);
    let mut board = Blackboard::default();
    board.put("x", BlackboardValue::Number(-2.));
    board.put("y", BlackboardValue::Number(0.0625));
    own.board = board.into();
    own.edit().priority_keys = ["x", "Y", "z"].map(String::from).into();
    for alone in [true, false] {
        own.edit().alone = alone;
        b.put(rangers, None, own.clone());
        let last = b.unit(rangers).buffs.iter().last().unwrap();
        // 2062.5 rounds to even.
        assert_eq!(last.priority, 2062, "{alone}");
    }
}

/// 27A9F3C: the ended buffs finish from the last to the first, each once, though an event within the finish of
/// one asks for all of them again.
#[test]
fn the_ended_buffs_finish_backwards_and_once() {
    let (mut b, _, rangers) = neighbours();
    let finish = BuffEvent::BuffFinish;
    let one = b.put(rangers, None, pays("one", &[(finish, 1)]));
    let two = b.put(rangers, None, pays("two", &[(finish, 2)]));
    let mut three = pays("three", &[]);
    three.edit().template = strikes(finish, None, 0.01);
    let three = b.put(rangers, None, three);
    let ended = |b: &BattleController, uids: &[u32]| {
        let mut b = b.clone();
        for &uid in uids {
            b.end_buff(rangers, uid);
        }
        costs(&mut b, |b| b.finish_buffs(rangers))
    };
    assert_eq!(ended(&b, &[one, two]), [2, 1]);
    assert_eq!(ended(&b, &[one, two, three]), [2, 1]);
}

/// 27C2D38: once a buff has ended the new one, nobody hears of that any more, not even of 45.
#[test]
fn the_other_buffs_hear_no_more_of_a_new_one_that_has_ended() {
    use BuffEvent::{OtherBuffStart, OtherResistableBuffStart};
    let (mut b, _, rangers) = neighbours();
    let clears = [
        (
            OtherBuffStart,
            vec![cost(1), clear_all(&["clears", "hears"])],
        ),
        (OtherResistableBuffStart, vec![cost(2)]),
    ];
    b.put(rangers, None, with(buff("clears", &[]), &clears));
    let hears = [(OtherBuffStart, 10), (OtherResistableBuffStart, 20)];
    let paid = costs(&mut b, |b| {
        b.put(rangers, None, pays("hears", &hears));
    });
    // It is kept.
    assert_eq!(paid, [1]);
    let stun = pays("", &[]).like(super::buff_tests::stunning());
    let paid = costs(&mut b, |b| {
        b.put(rangers, None, stun);
    });
    assert_eq!(paid, [1]);
}

/// A lookup by UID takes the buffs as they are (275C98C), so that a buff that comes within an event can end
/// itself in its start, and one by key takes its letters as they are.
#[test]
fn a_new_buff_can_end_itself_within_an_event() {
    let (mut b, _, rangers) = neighbours();
    let mut brief = new("brief", BuffEvent::BuffStart, vec![finish_buff()]);
    brief.modifiers = vec![(Attribute::Atk, Operation::Multiplier, 1.)];
    let nodes = vec![give("BUFF_OWNER", brief)];
    b.put(rangers, None, passive("own", BuffEvent::TakeDamage, nodes));
    let atk = b.unit(rangers).atk();
    hit(&mut b, rangers);
    assert!(keyed(&b, rangers, "brief").is_empty());
    assert_eq!(b.unit(rangers).atk(), atk);
    assert!(!b.remove_buff_by_key(rangers, "OWN"));
    assert!(b.remove_buff_by_key(rangers, "own"));
}

/// 2781F7C and 2782024: a snapshot always has a modifier and an attack. Outside their events both are zero, and a
/// node works on them as on any other: only what filters or cancels fails.
#[test]
fn a_modifier_and_an_attack_without_an_event_are_zero() {
    let (battle, _, rangers) = neighbours();
    let any = || damage_scale(0.5).but("_filterDamageType", false.into());
    let on_cost = |act: Act| {
        let nodes = vec![act, cost(1)];
        let mut b = battle.clone();
        b.put(rangers, None, passive("own", BuffEvent::OwnerBorn, nodes));
        let raise = |b: &mut BattleController| {
            b.raise(BuffEvent::OwnerBorn, rangers, Layer::default());
        };
        !costs(&mut b, raise).is_empty()
    };
    for (act, goes_on) in [
        (atk_scale(2.), true),
        (
            atk_scale(2.).but("_cancelIfAtkScaleZero", true.into()),
            false,
        ),
        (any(), true),
        (any().but("_isOneMinus", true.into()), true),
        // The DamageType NONE is in no mask (322C22C).
        (damage_scale(0.5), false),
        (evade("PHYSICAL_AND_MAGICAL", 1.), false),
        (consume(), false),
    ] {
        assert_eq!(on_cost(act.clone()), goes_on, "{act:?}");
    }
    let mut snapshot = battle.snapshot();
    let own = atk_scale(2.).but("_overwriteAtkScale", true.into());
    assert!(run_as(
        &mut battle.clone(),
        &[own, any()],
        BUFF,
        &mut snapshot
    ));
    assert_eq!(snapshot.atk_info.atk_scale, Fp::from(2));
    assert_eq!(snapshot.modifier.value(), Fp::from(0));
}

/// 322C598: an attempt to leave no HP is a modifier too, of the DamageType NONE (29D26FC). Consumed, it takes what
/// is left of it (32799EC), and one of no value is cancelled for the buff that has made it so (276BB90).
#[test]
fn an_attempt_is_scaled_like_any_modifier() {
    let (battle, _, rangers) = neighbours();
    let left = |acts: Vec<Act>| {
        let mut b = battle.clone();
        b.unit_mut(rangers).hp = Fp::from(100);
        let own = passive("own", BuffEvent::BeforeTrySetHpZero, acts);
        b.put(rangers, None, own);
        struck(&mut b, None, rangers, Fp::from(4000), DamageType::Arts);
        b.any_unit(rangers).map(|unit| unit.hp)
    };
    let scale = |by| damage_scale(by).but("_filterDamageType", false.into());
    let whole = left(vec![consume()]).unwrap();
    assert_eq!(whole, Fp::from(1));
    let nothing = left(vec![scale(0.)]).unwrap();
    assert_eq!(nothing, Fp::from(100));
    let part = left(vec![scale(0.001), consume()]).unwrap();
    assert!(part > Fp::from(90) && part < Fp::from(100), "{part:?}");
}
