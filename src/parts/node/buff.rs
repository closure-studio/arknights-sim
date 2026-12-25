//! Nodes that make buffs and end them.
use super::{Comes, Created, Site, Subject, require, target, wants};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, Blackboard, BuffEvent, BuffId, Fp};
use crate::entity::{Attribute, Buff, Flag, Group, Lists, Operation, Passive};
use crate::parts::buff::{ATTRIBUTES, Change, DURATION, LIFETIME, modifiers, number};
use crate::read::Rule::{Attributes, Buffs, Data, Projectiles};
use crate::read::{Field, Object, Result, Unused, every};
use crate::trace::token;

/// FinishBuff 31AF574: the buff that runs it ends.
#[derive(Debug)]
struct FinishBuff {
    /// `_updateOverrideMap`: the next one of its group acts at once.
    updates: bool,
}

pub(in crate::parts) fn finish_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // Without a stack its one count goes to zero, which ends it just so (27421A8-220C).
    node.ignore(Unused::Native, &["_decCntIfStack"]);
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishBuff { updates }))
}

impl ActionNode for FinishBuff {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(BuffId { target, uid }) = snapshot.buff else {
            return false;
        };
        battle.mark_finish(target, uid, self.updates);
        true
    }
}

/// FinishDerivedBuff 31B0C64.
#[derive(Debug)]
struct FinishDerivedBuff {
    /// `_updateOverrideMap`.
    updates: bool,
}

pub(in crate::parts) fn finish_derived_buff(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let updates = node.bool("_updateOverrideMap")?;
    Ok(Box::new(FinishDerivedBuff { updates }))
}

impl ActionNode for FinishDerivedBuff {
    fn allowed_source(&self) -> SourceType {
        BUFF
    }
    fn execute(
        &self,
        battle: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        snapshot: &mut Snapshot,
    ) -> bool {
        let Some(BuffId { target, uid }) = snapshot.buff else {
            return false;
        };
        battle.end_derived(target, uid, self.updates);
        true
    }
}

/// ClearAllBuffs 31BFEF8.
#[derive(Debug)]
struct ClearAllBuffs {
    target: ActionTargetType,
    /// The keys that stay.
    kept: Vec<String>,
}

pub(in crate::parts) fn clear_all_buffs(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    // No buff here is durable.
    node.ignore(Unused::Native, &["_alsoRemoveDurableBuff"]);
    let target = target(node, "_targetType");
    let kept = node.get("_retainedBuffsWhenClear")?;
    let mut keys = Vec::new();
    if !kept.value.is_null() {
        keys = every(kept.items()?.map(|key| key.string().map(str::to_owned)))?;
    }
    let own = site.to.key;
    if site.event == BuffEvent::BuffStart && !keys.iter().any(|key| key == own) {
        kept.reject(Buffs(
            "require ClearAllBuffs to retain the buff that runs it",
        ));
    }
    Ok(Box::new(ClearAllBuffs {
        target: target?,
        kept: keys,
    }))
}

impl ActionNode for ClearAllBuffs {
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
        let target = battle.action_target(snapshot, self.target);
        let Some(target) = target.filter(|&id| battle.valid_target(id)) else {
            return false;
        };
        battle.clear_but(target, &self.kept);
        true
    }
}

/// CreateBuff 31B13F0.
#[derive(Debug)]
struct CreateBuff {
    owner: ActionTargetType,
    /// `_specialBuffSource`, if it counts. Any other new buff has the source of the one that runs the
    /// node (31B14FC).
    source: Option<ActionTargetType>,
    /// `_finishDerivedBuffIfParentFinish` of one with `_isDerivedBuff`, which ends with the one that
    /// runs the node.
    derived: Option<bool>,
    data: BuffData,
}

pub(in crate::parts) fn create_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let owner = target(node, "_buffOwner");
    let special = target(node, "_specialBuffSource");
    let source = match node.bool("_useSpecialBuffSource")? {
        true => Some(special?),
        false => None,
    };
    let wants = wants! { "_inherateSourceProjectileFromParentBuff": "false" };
    require(node, Projectiles, wants);
    node.ignore(Unused::Battle, &["_hookEffectKeyFromSourceProjectile"]);
    let owner = owner?;
    let derived = node.get("_isDerivedBuff").and_then(|derived| {
        let flag = derived.bool()?;
        // Those of one buff are on its own unit.
        let rule = Buffs("require false for a buff on another unit");
        derived.check(!flag || owner == ActionTargetType::BuffOwner, rule);
        Ok(flag)
    });
    let ends = node.bool("_finishDerivedBuffIfParentFinish");
    // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
    if site.event == BuffEvent::BuffStart && site.to.grouped {
        let rule = "require no CreateBuff in the start of a buff that shares its key";
        node.reject("$type", Buffs(rule));
    }
    let new = node.get("_buff").and_then(Field::object);
    let data = new_buff(node, new?, owner, site)?;
    Ok(Box::new(CreateBuff {
        owner,
        source,
        derived: if derived? { Some(ends?) } else { None },
        data,
    }))
}

impl ActionNode for CreateBuff {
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
        let Some(owner) = battle.action_target(snapshot, self.owner) else {
            return false;
        };
        let source = self.source.unwrap_or(ActionTargetType::BuffSource);
        let source = battle.action_target(snapshot, source);
        // 31B15B4: with a copy of the board as it is now.
        let passive = self.data.passive(battle.board(board));
        let uid = battle.new_buff(owner, source, passive);
        if let Some((parent, ends)) = snapshot.buff.zip(self.derived) {
            battle.derive(BuffId { target: owner, uid }, parent, ends);
        }
        true
    }
}

/// The BuffData of a node. Its board decides the rest each time (273F160).
#[derive(Debug)]
struct BuffData {
    key: String,
    /// `lifeTime`, or that of its board, if it has an end.
    lifetime: Option<f32>,
    changes: Vec<Change>,
    flags: Vec<Flag>,
    lists: Lists,
    /// `None` acts beside any other, `Some(true)` is UNIQUE.
    unique: Option<bool>,
}

impl BuffData {
    fn passive(&self, board: &Blackboard) -> Passive {
        let lifetime = |own| Fp::from_float(board.number(DURATION).unwrap_or(own));
        let buff = Buff {
            key: self.key.clone(),
            lifetime: self.lifetime.map(lifetime),
            modifiers: self.changes.iter().map(|c| c.modifier(board)).collect(),
            flags: self.flags.clone(),
        };
        let group = self.unique.map(|unique| Group {
            unique,
            ..buff.group()
        });
        Passive {
            buff,
            board: board.clone().into(),
            lists: self.lists.clone(),
            group,
        }
    }
}

/// The BuffData `new` that `node` gives this `owner`, for which `site` learns what a run can create.
fn new_buff(
    node: &Object<'_>,
    mut new: Object<'_>,
    owner: ActionTargetType,
    site: &mut Site<'_, '_>,
) -> Result<BuffData> {
    let wants = wants! {
        "loadFromDB": "false",
        "isDurableBuff": "false",
        "isDamageMissable": "false",
        "isSilenceable": "false",
        "isStunnable": "false",
        "isFreezable": "false",
        "isLevitatable": "false",
        "isGroundBoundable": "false",
        "statusResistable": "\"AUTOMATIC\"",
        "independentCharacterSource": "false",
        "overrideOnEventPriority": "false",
        "durationKey": "null",
        "remainingTimeKey": "null",
        "stripBlackboardParamsWithBuffKey": "false",
        "blackboard": "[]",
        "refreshRemainingTimeWhenStackMax": "false",
        "clearAllStackCntWhenTimeUp": "false",
        "maxValidStackCnt": "-1",
        "takeSnapshotWhenExtend": "false",
        "enableInitDirectionFromSource": "false",
    };
    require(&mut new, Buffs, wants);
    // Only under `overrideOnEventPriority`.
    new.ignore(Unused::Native, &["onEventPriority"]);
    new.ignore(Unused::Battle, &["audioSignal", "overrideEffectKey"]);
    // When its triggers come. They run nothing, for no event of a trigger is wired.
    let triggers = &[
        "firstTriggerInterval",
        "triggerCnt",
        "waitFirstTriggerInterval",
    ];
    new.ignore(Unused::Battle, triggers);
    // They must not run out, which would end the buff.
    let (life, interval) = (new.get("triggerLifeType"), new.float("triggerInterval"));
    if let (Ok(life), Ok(interval)) = (life, interval) {
        let once = life.value == "IMMEDIATELY" && interval == -1.;
        let rule = "require INFINITY, or IMMEDIATELY with a triggerInterval of -1";
        life.check(once || life.value == "INFINITY", Buffs(rule));
    }
    let alone = new.bool("disableOverride");
    let kind = new.get("overrideType");
    let unique = kind.as_ref().is_ok_and(|kind| kind.value == "UNIQUE");
    if let Ok(false) = alone {
        let wants = wants! {
            "overrideKey": "null",
            "maxStackCnt": "1",
            "priority": "-1",
            "priorityBBKeys": "[]",
        };
        require(&mut new, Buffs, wants);
        if let Ok(kind) = kind {
            let known = unique || kind.value == "DEFAULT";
            kind.check(known, Buffs("require DEFAULT or UNIQUE"));
        }
    } else {
        // It is in no group.
        let unused = &["maxStackCnt", "overrideKey", "priority", "priorityBBKeys"];
        new.ignore(Unused::Native, unused);
    }
    let key = new.get("buffKey").and_then(|key| {
        let word = token(key.string()?);
        word.ok_or_else(|| key.reject(Data("require one word")))
    });
    let own = new.float("lifeTime");
    let lifetime = new
        .get("lifeTimeType")
        .and_then(|kind| match kind.string()? {
            "INFINITY" => Ok(None),
            "LIMITED" => own.map(Some),
            _ => Err(kind.reject(Buffs("require LIMITED or INFINITY"))),
        });
    let template = new.get("templateKey").and_then(|template| {
        let named = !template.string()?.is_empty();
        template.require(named, Data("require a key"))?;
        Ok(template)
    });
    let attributes = new.get("attributes").and_then(Field::object);
    new.close();
    let (changes, flags) = attributes_of(attributes?)?;
    let (key, lifetime, unique) = (key?, lifetime?, (!alone?).then_some(unique));
    // With the board that it has as far as loading knows.
    let checked = node.judge(|f| {
        if let Some(own) = lifetime {
            number(f, site.board, DURATION, own)?;
        }
        modifiers(f, &changes, site.board)
    });
    checked?;
    let mut data = BuffData {
        key: key.into(),
        lifetime,
        changes,
        flags,
        lists: Lists::default(),
        unique,
    };
    let first = data.passive(site.board);
    if first.buff.is_over() {
        return Err(match site.board.number(DURATION) {
            Some(_) => node.reject(&format!("blackboard[{DURATION}]"), Data(LIFETIME)),
            None => {
                let rule = Data("require INFINITY, or a lifetime");
                node.reject("_buff.lifeTimeType", rule)
            }
        });
    }
    let template = template?;
    let next = template.string()?;
    if site.names.contains(&next) {
        let rule = Buffs("require a template that does not create itself");
        return Err(template.reject(rule));
    }
    if !site.t.has(next) {
        let field = format!("_buff.templateKey {next}");
        return Err(node.reject(&field, Data("require a template of this name")));
    }
    let to = Subject {
        comes: match site.to.comes {
            Comes::Own => Comes::Given,
            comes => comes,
        },
        whose: site.to.whose.of(owner, site.event),
        key: &data.key,
        grouped: unique.is_some(),
    };
    site.t.created.push(Created {
        whose: to.whose,
        buff: first.buff,
        group: first.group,
    });
    let names = [site.names, &[next]].concat();
    data.lists = site.t.read(&names, to, site.board, site.user)?;
    // With a modifier it can bring others in its finish, before it leaves the group.
    if unique == Some(true) && !data.changes.is_empty() {
        let rule = Buffs("require DEFAULT for a buff with modifiers");
        node.reject("_buff.overrideType", rule);
    }
    Ok(data)
}

/// The modifiers and the flags of a new buff.
fn attributes_of(mut attributes: Object<'_>) -> Result<(Vec<Change>, Vec<Flag>)> {
    let flags = attributes.get("abnormalFlags").and_then(|flags| {
        let undeadable = flags.value == &serde_json::json!(["UNDEADABLE"]);
        if undeadable {
            return Ok(vec![Flag::Undeadable]);
        }
        let rule = Attributes("require none, or UNDEADABLE");
        flags.check(elements(&flags)?.is_empty(), rule);
        Ok(Vec::new())
    });
    for name in [
        "abnormalImmunes",
        "abnormalAntis",
        "abnormalCombos",
        "abnormalComboImmunes",
    ] {
        let rule = Attributes("require none");
        attributes.verify(name, elements, |elements| elements.is_empty(), rule);
    }
    let modifiers = attributes.get("attributeModifiers");
    attributes.close();
    let modifiers = modifiers?;
    let mut changes = Vec::new();
    if !modifiers.value.is_null() {
        changes = every(modifiers.indexed()?.map(|change| {
            let mut change = change.object()?;
            let read = self::change(&mut change);
            change.close();
            read
        }))?;
    }
    Ok((changes, flags?))
}

/// Those of a list, which can be null.
fn elements<'a>(list: &Field<'a>) -> Result<&'a [serde_json::Value]> {
    if list.value.is_null() {
        return Ok(&[]);
    }
    list.array()
}

/// One AttributeModifier.
fn change(change: &mut Object<'_>) -> Result<Change> {
    require(
        change,
        Attributes,
        wants! { "fetchBaseValueFromSourceEntity": "false" },
    );
    let attribute = change.get("attributeType").and_then(|attribute| {
        let name = attribute.string()?;
        let named = |(_, key): &(Attribute, &str)| key.eq_ignore_ascii_case(name);
        let known = ATTRIBUTES.into_iter().find(named);
        let rule = Attributes("require an attribute that a modifier can change");
        known.ok_or_else(|| attribute.reject(rule))
    });
    let operation = change
        .get("formulaItem")
        .and_then(|item| match item.string()? {
            "ADDITION" => Ok(Operation::Addition),
            "MULTIPLIER" => Ok(Operation::Multiplier),
            "FINAL_ADDITION" => Ok(Operation::FinalAddition),
            "FINAL_SCALER" => Ok(Operation::FinalScaler),
            _ => Err(item.reject(Data("require one of the four"))),
        });
    let from_board = change.bool("loadFromBlackboard");
    let value = change.float("value");
    let (attribute, key) = attribute?;
    Ok(Change {
        attribute,
        operation: operation?,
        key: from_board?.then_some(key),
        value: value?,
    })
}
