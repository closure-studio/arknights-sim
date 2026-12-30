//! Nodes that trigger buffs that are there, or change them.
use super::{Site, flag, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Fp};
use crate::entity::{ATTRIBUTES, Attribute, AttributeModifier, AttributeRow, FLAGS, Flag};
use crate::parts::buff::OPERATIONS;
use crate::read::Rule::Data;
use crate::read::{Fields, Object, Result, Unused};

/// TriggerBuffsByKeys 31BD308.
#[derive(Debug)]
struct TriggerBuffsByKeys {
    target: ActionTargetType,
    host_of_enemy: Option<bool>,
    keys: Vec<String>,
    /// Whether the one that runs the node stays out: `_excludeThisBuff`, or `_excludeInTriggerAll`.
    spares: bool,
    /// `_triggerAllBuffs`, but not beside `_excludeThisBuff` (31BD418).
    all: bool,
    /// `_forceTrigger`.
    force: bool,
}

pub(in crate::parts) fn trigger_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, keys) = (target(node, "_targetType"), node.words("_buffKeys"));
    let force = node.bool("_forceTrigger");
    let (every, but) = ("_triggerAllBuffs", "_excludeInTriggerAll");
    let (spares, all) = if let Ok(true) = node.bool("_excludeThisBuff") {
        node.ignore(Unused::Native, &[every, but]);
        (Ok(true), Ok(false))
    } else if let Ok(true) = node.bool(every) {
        (node.bool(but), Ok(true))
    } else {
        node.ignore(Unused::Native, &[but]);
        (Ok(false), Ok(false))
    };
    Ok(Box::new(TriggerBuffsByKeys {
        target: target?,
        host_of_enemy: None,
        keys: keys?,
        spares: spares?,
        all: all?,
        force: force?,
    }))
}

/// TriggerHostsBuffsByKeys 31BD594, TriggerBuffByKeys 31BD7C8.
pub(in crate::parts) fn trigger_host_buffs(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(TriggerBuffsByKeys {
        target: target(node, "_targetType")?,
        host_of_enemy: Some(node.bool("_isEnemy")?),
        keys: node.words("_buffKeys")?,
        spares: false,
        all: false,
        force: false,
    }))
}

impl ActionNode for TriggerBuffsByKeys {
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
        if self.host_of_enemy.is_some() && self.keys.is_empty() {
            return false;
        }
        let mut target = battle.action_target(snapshot, self.target);
        if let Some(enemy) = self.host_of_enemy {
            // Character.FetchHost also checks that the character is a token.
            target = target
                .filter(|&id| battle.is_enemy(id) == enemy)
                .and_then(|id| battle.host_of(id));
        }
        let except = snapshot.buff.filter(|_| self.spares);
        let how = (self.all, self.force);
        target.is_some_and(|target| battle.trigger_buffs(target, &self.keys, except, how))
    }
}

/// ResetAllBuffsTriggerTimer 31C01A8.
#[derive(Debug)]
struct ResetAllBuffsTriggerTimer(ActionTargetType);

pub(in crate::parts) fn reset_timers(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType")?;
    Ok(Box::new(ResetAllBuffsTriggerTimer(target)))
}

impl ActionNode for ResetAllBuffsTriggerTimer {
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
        let target = battle.action_target(snapshot, self.0);
        let Some(target) = target.filter(|&id| battle.alive(id)) else {
            return false;
        };
        battle.reset_trigger_timers(target);
        true
    }
}

/// SetBuffLifeTimeAndRemainingTime 333A808.
#[derive(Debug)]
struct SetBuffLifeTimeAndRemainingTime {
    /// Whether `_buffType` is MAIN_BUFF, and not the one that runs the node.
    main: bool,
    /// `_lifeTimeKey`.
    key: Option<String>,
}

pub(in crate::parts) fn set_time(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let key = optional_key(node, "_lifeTimeKey");
    let buffs = [("BUFF", false), ("MAIN_BUFF", true)];
    let main = one_of(node, "_buffType", &buffs, Data("require BUFF or MAIN_BUFF"));
    Ok(Box::new(SetBuffLifeTimeAndRemainingTime {
        main: main?,
        key: key?,
    }))
}

impl ActionNode for SetBuffLifeTimeAndRemainingTime {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    /// It fails without a time above zero (333A8E4), but not for a buff that has no end (2743F4C).
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let own = match self.main {
            true => snapshot.main_buff,
            false => snapshot.buff,
        };
        let key = self.key.as_ref();
        let time = key.and_then(|key| battle.board(board).number(key));
        let Some((own, time)) = own.zip(time.filter(|&time| time > 0.)) else {
            return false;
        };
        battle.set_buff_time(own, Fp::from_float(time));
        true
    }
}

/// UpdateStackBuffMaxStackCnt 31B0F84.
#[derive(Debug)]
struct UpdateStackBuffMaxStackCnt {
    owner: ActionTargetType,
    /// `_maxStackCntKey`, without whose entry it is `absent`.
    key: Option<String>,
    absent: i32,
}

pub(in crate::parts) fn stack_limit(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (owner, key) = (
        target(node, "_buffOwner"),
        optional_key(node, "_maxStackCntKey"),
    );
    let absent = node.int("_defaultMaxStackCnt")?;
    Ok(Box::new(UpdateStackBuffMaxStackCnt {
        owner: owner?,
        key: key?,
        absent,
    }))
}

impl ActionNode for UpdateStackBuffMaxStackCnt {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let owner = battle.action_target(snapshot, self.owner);
        let Some((owner, own)) = owner.zip(snapshot.buff) else {
            return false;
        };
        let key = self.key.as_ref();
        let most = key.and_then(|key| battle.board(board).int(key));
        battle.set_max_stack(owner, own, most.unwrap_or(self.absent))
    }
}

/// SetStackCountViaBlockNum 31C0B64: changes the group limit, not the current stack.
#[derive(Debug)]
struct BlockLimit;

pub(in crate::parts) fn block_limit(
    _: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(BlockLimit))
}
impl ActionNode for BlockLimit {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if let Some((id, buff)) = s.target.zip(s.buff) {
            let count = b.block_cnt(id);
            if count == 0 {
                b.mark_finish(buff, true);
            } else {
                b.set_max_stack(id, buff, count);
            }
        }
        true
    }
}

/// UpdateBuffPriorityBlackboardValues 31C1030, with its `_blackboardKeys`.
#[derive(Debug)]
struct UpdateBuffPriorityBlackboardValues(Vec<String>);

pub(in crate::parts) fn set_priority(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let keys = node.words("_blackboardKeys")?;
    Ok(Box::new(UpdateBuffPriorityBlackboardValues(keys)))
}

impl ActionNode for UpdateBuffPriorityBlackboardValues {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    /// It fails only without keys, not if the board lacks one of them (31C10F8).
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some((board, own)) = board.zip(snapshot.buff) else {
            return false;
        };
        if self.0.is_empty() {
            return false;
        }
        battle.set_priority_entries(own, &self.0, board);
        true
    }
}

/// UpdateBuffAttributeModifier 31C0DCC.
#[derive(Debug)]
struct UpdateBuffAttributeModifier {
    /// With its `_value`.
    new: AttributeModifier,
    /// `_useBlackboard`: the entry with the name of the attribute comes first, if there is one (31C0F00).
    key: Option<&'static str>,
}

pub(in crate::parts) fn set_modifier(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let attribute = attribute(node);
    // It takes a FINAL_SCALER as it is, and not as 1 - x (2742680).
    let rule = Data("require one of the four");
    let operation = one_of(node, "_formulaType", &OPERATIONS, rule);
    let value = node.float("_value");
    let from_board = node.bool("_useBlackboard")?;
    let attribute = attribute?;
    Ok(Box::new(UpdateBuffAttributeModifier {
        new: AttributeModifier {
            attribute,
            operation: operation?,
            value: Fp::from_float(value?),
        },
        key: from_board.then_some(attribute.row().name),
    }))
}

impl ActionNode for UpdateBuffAttributeModifier {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(own) = snapshot.buff else {
            return false;
        };
        let written = self.key.and_then(|key| battle.board(board).number(key));
        let value = written.map_or(self.new.value, Fp::from_float);
        battle.set_modifier(own, AttributeModifier { value, ..self.new });
        true
    }
}

/// HpRatioToAttributeAdd 321A550 and Mul 321A6FC share CalculateFinalValue 321A0C4.
#[derive(Debug)]
struct HpRatio {
    operation: crate::entity::Operation,
    attribute: Attribute,
    source: ActionTargetType,
    override_source: bool,
    min_hp: f32,
    max_hp: f32,
    low: String,
    high: String,
}

pub(in crate::parts) fn hp_ratio_add(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    hp_ratio(n, crate::entity::Operation::Addition)
}

pub(in crate::parts) fn hp_ratio_mul(
    n: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    hp_ratio(n, crate::entity::Operation::Multiplier)
}

fn hp_ratio(
    n: &mut Object<'_>,
    operation: crate::entity::Operation,
) -> Result<Box<dyn ActionNode>> {
    let attribute = attribute(n)?;
    let key = attribute.row().name;
    Ok(Box::new(HpRatio {
        operation,
        attribute,
        source: target(n, "_hpRatioSource")?,
        override_source: n.bool("_overrideSource")?,
        min_hp: n.float("_minHpRatio")?,
        max_hp: n.float("_maxHpRatio")?,
        low: format!("min_{key}"),
        high: format!("max_{key}"),
    }))
}

impl ActionNode for HpRatio {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(buff) = s.buff else { return false };
        let source = if b
            .board(board)
            .truth("override_source")
            .unwrap_or(self.override_source)
        {
            b.action_target(s, self.source)
        } else {
            s.source
        };
        let Some(source) = source else { return false };
        let min = b.fp(board, "min_hp_ratio", self.min_hp);
        let max = b.fp(board, "max_hp_ratio", self.max_hp);
        let low = b.fp(board, &self.low, 0.);
        let high = b.fp(board, &self.high, 0.);
        let hp = crate::parts::target::sort::hp_ratio(b, source);
        // InverseLerp 99E9AE0 tests exact equality, including reversed intervals.
        let amount = if min == max {
            Fp::from(0)
        } else {
            (hp - min) / (max - min)
        };
        let value = low + amount.clamp(Fp::from(0), Fp::from(1)) * (high - low);
        super::buff::replace_terms(b, buff, self.attribute, self.operation, value);
        true
    }
}

/// ModifyAttributeDataRangeOverride 321B2C0.
#[derive(Debug)]
struct ModifyAttributeDataRangeOverride {
    target: ActionTargetType,
    attribute: Attribute,
    /// `_minValueKey` and `_maxValueKey`, unless it is one with `_doClear`.
    keys: Option<[Option<String>; 2]>,
    /// `_refresh`: the value is computed at once, as if someone read it.
    refresh: bool,
}

pub(in crate::parts) fn override_range(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, attribute) = (target(node, "_targetType"), attribute(node));
    let keys = ["_minValueKey", "_maxValueKey"];
    let keys = match node.bool("_doClear") {
        Ok(true) => {
            node.ignore(Unused::Native, &keys);
            None
        }
        clears => {
            let own = keys.map(|key| optional_key(node, key));
            clears?;
            let [min, max] = own;
            Some([min?, max?])
        }
    };
    let refresh = node.bool("_refresh");
    Ok(Box::new(ModifyAttributeDataRangeOverride {
        target: target?,
        attribute: attribute?,
        keys,
        refresh: refresh?,
    }))
}

impl ActionNode for ModifyAttributeDataRangeOverride {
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
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let end = |key: &Option<String>| battle.board(board).number(key.as_deref()?);
        let range = self.keys.as_ref().map(|[min, max]| {
            let float = |key| end(key).map(Fp::from_float);
            (float(min), float(max))
        });
        battle.override_range(target, self.attribute, range, self.refresh);
        true
    }
}

/// ModifyAttributeRawDataByEntity 321B5A0. The whole source is sampled before any write to the target.
#[derive(Debug)]
struct CopyRaw {
    source: ActionTargetType,
    target: ActionTargetType,
    card: bool,
    attributes: Vec<Attribute>,
    scaled: Vec<Attribute>,
}
pub(in crate::parts) fn copy_raw(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let source = target(node, "_sourceType")?;
    let target = target(node, "_targetType")?;
    let card = node.bool("_useCardSnapshot")?;
    let ratio = node.bool("_useRatio")?;
    let attributes = node
        .get("_typesNeedtoModify")?
        .items()?
        .map(attribute_field)
        .collect::<Result<_>>()?;
    let scaled = if ratio {
        node.get("_typesNeedtoUseRatio")?
            .items()?
            .map(attribute_field)
            .collect::<Result<_>>()?
    } else {
        node.ignore(Unused::Native, &["_typesNeedtoUseRatio"]);
        Vec::new()
    };
    Ok(Box::new(CopyRaw {
        source,
        target,
        card,
        attributes,
        scaled,
    }))
}
impl ActionNode for CopyRaw {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let character = |which| b.action_target(s, which).filter(|&id| b.is_character(id));
        let (Some(target), Some(source)) = (character(self.target), character(self.source)) else {
            return false;
        };
        let mut raw = if self.card {
            // 321B8C4 / 321C010: each active deck may supply the last matching data uid.
            let uid = b.character_data(source).member.card;
            let Some(card) = b
                .active_sides()
                .filter_map(|side| b.find_card(side, uid))
                .last()
            else {
                return false;
            };
            b.card(card).snapshot
        } else {
            b.unit(source).attributes.raw
        };
        let scale = b.fp(board, "scale", 1.);
        for &a in &self.scaled {
            raw.set(a, raw.get(a) * scale);
        }
        for &a in &self.attributes {
            b.overwrite_raw(target, a, raw.get(a), true);
        }
        true
    }
}

/// UpdateAttributeRawData 321B050.
#[derive(Debug)]
struct UpdateAttributeRawData {
    target: ActionTargetType,
    attribute: Attribute,
    /// `_valueKey`, without whose entry the value is 1.
    key: Option<String>,
}

pub(in crate::parts) fn overwrite_raw(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, attribute) = (target(node, "_targetType"), attribute(node));
    let key = optional_key(node, "_valueKey");
    Ok(Box::new(UpdateAttributeRawData {
        target: target?,
        attribute: attribute?,
        key: key?,
    }))
}

impl ActionNode for UpdateAttributeRawData {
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
        let Some(target) = battle.action_target(snapshot, self.target) else {
            return false;
        };
        let value = battle.fp(board, self.key.as_deref().unwrap_or_default(), 1.);
        battle.overwrite_raw(target, self.attribute, value, true);
        true
    }
}

/// UpdateAbnormalResistanceModifier 31C11EC.
#[derive(Debug)]
struct UpdateAbnormalResistanceModifier(Flag);

/// The entry with the name of another flag than its `_abnormalFlag`.
const RESISTED: &str = "abnormal_flag";

fn named(name: &str) -> Option<Flag> {
    let row = FLAGS.iter().find(|row| row.name.eq_ignore_ascii_case(name));
    row.map(|row| row.flag)
}

pub(in crate::parts) fn set_resistance(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let own = flag(node);
    let written = site.board.text(RESISTED).filter(|name| !name.is_empty());
    if written.is_some_and(|name| named(name).is_none()) {
        let field = format!("blackboard[{RESISTED}]");
        return Err(node.reject(&field, Data("require a flag")));
    }
    Ok(Box::new(UpdateAbnormalResistanceModifier(own?)))
}

impl ActionNode for UpdateAbnormalResistanceModifier {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(own) = snapshot.buff else {
            return false;
        };
        let board = battle.board(board);
        let flag = board.text(RESISTED).and_then(named).unwrap_or(self.0);
        let value = Fp::from_float(board.number("abnormal_resistance").unwrap_or(0.));
        battle.set_resistance(own, flag, value);
        true
    }
}

/// The attribute that a node changes.
fn attribute(node: &mut Object<'_>) -> Result<Attribute> {
    // As in `add_buff`, an end animation could start before the event of its attack.
    attribute_field(node.get("_attributeType")?)
}
pub(super) fn attribute_field(field: crate::read::Field<'_>) -> Result<Attribute> {
    let name = field.string()?;
    let named = |row: &&AttributeRow| row.name.eq_ignore_ascii_case(name);
    let row = ATTRIBUTES.iter().find(named);
    let row = row.ok_or_else(|| field.reject(Data("require an attribute")))?;
    Ok(row.attribute)
}
