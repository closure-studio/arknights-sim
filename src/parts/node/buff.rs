//! Nodes that make buffs and end them.
use super::{Comes, Site, admit, require, wants};
use crate::engine::BuffEvent;
use crate::entity::{Attribute, Buff, Flag, Group, Node, Operation, Passive, Receiver};
use crate::parts::buff::{ATTRIBUTES, Change, DURATION, LIFETIME, modifiers};
use crate::read::Rule::{Attributes, Buffs, Data, Nodes};
use crate::read::{Field, Object, Result, Unused, every};
use crate::trace::token;

/// The keys that ClearAllBuffs keeps.
pub(crate) const RETAINED: &str = "_retainedBuffsWhenClear";

/// FinishBuff 31AF574.
pub(in crate::parts) fn finish_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.event == BuffEvent::PostTrySetHpZero;
    admit(node, admitted, "require ON_POST_TRY_SET_HP_ZERO");
    let wants = wants! {
        "_decCntIfStack": "false",
        "_updateOverrideMap": "true",
    };
    require(node, wants);
    Ok(Node::FinishBuff)
}

/// FinishDerivedBuff 31B0C64.
pub(in crate::parts) fn finish_derived_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let admitted = site.own() && (site.edge() || site.event == BuffEvent::BeforeTrySetHpZero);
    let rule =
        "require the start, the end or ON_BEFORE_TRY_SET_HP_ZERO of a buff on the operator itself";
    admit(node, admitted, rule);
    require(node, wants! { "_updateOverrideMap": "true" });
    Ok(Node::FinishDerivedBuff)
}

/// ClearAllBuffs 31BFEF8.
pub(in crate::parts) fn clear_all_buffs(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    let rule = "require the start of a buff that an ability gives";
    admit(node, site.given(), rule);
    let wants = wants! {
        "_targetType": "\"TARGET\"",
        "_alsoRemoveDurableBuff": "false",
    };
    require(node, wants);
    let kept = node.get(RETAINED)?;
    let keys = kept.nonempty()?.map(|key| key.string().map(str::to_owned));
    Ok(Node::ClearAllBuffs(every(keys)?.into()))
}

/// CreateBuff 31B13F0.
pub(in crate::parts) fn create_buff(
    node: &mut Object<'_>,
    site: &mut Site<'_, '_>,
) -> Result<Node> {
    use BuffEvent::{BeforeTrySetHpZero, PostTrySetHpZero, TakeDamage};
    let struck = [TakeDamage, BeforeTrySetHpZero, PostTrySetHpZero].contains(&site.event);
    // The source of a new buff is that of the one that creates it (2749B78), which a run does not keep.
    let foreign = site.comes == Comes::Foreign;
    let rule = "require no CreateBuff on a buff for another unit";
    admit(node, !(foreign && struck), rule);
    let rule = "require the start of a buff that an ability or a node gives, ON_TAKE_DAMAGE, ON_BEFORE_TRY_SET_HP_ZERO or ON_POST_TRY_SET_HP_ZERO";
    admit(node, site.brought() || struck, rule);
    let receiver = match site.event {
        TakeDamage => Receiver::HitSource,
        _ => Receiver::BuffOwner,
    };
    require(
        node,
        wants! {
            "_useSpecialBuffSource": "false",
            "_inherateSourceProjectileFromParentBuff": "false",
        },
    );
    require(
        node,
        match receiver {
            Receiver::BuffOwner => wants! { "_buffOwner": "\"BUFF_OWNER\"" },
            Receiver::HitSource => wants! { "_buffOwner": "\"MODIFIER_SOURCE\"" },
        },
    );
    // Only under `_useSpecialBuffSource`.
    node.ignore(Unused::Native, &["_specialBuffSource"]);
    node.ignore(Unused::Battle, &["_hookEffectKeyFromSourceProjectile"]);
    let derived = node.get("_isDerivedBuff").and_then(|derived| {
        let flag = derived.bool()?;
        let owner = receiver == Receiver::BuffOwner;
        derived.check(!flag || owner, Nodes("require false"));
        Ok(flag)
    });
    match derived {
        Ok(true) => require(node, wants! { "_finishDerivedBuffIfParentFinish": "true" }),
        _ => node.ignore(Unused::Native, &["_finishDerivedBuffIfParentFinish"]),
    }
    let new = node.get("_buff").and_then(Field::object);
    let (buff, group, template) = new_buff(node, new?, receiver, site)?;
    let next = template.string()?;
    if site.names.contains(&next) {
        let rule = Buffs("require a template that does not create itself");
        return Err(template.reject(rule));
    }
    if !site.t.has(next) {
        let field = format!("_buff.templateKey {next}");
        return Err(node.reject(&field, Data("require a template of this name")));
    }
    let comes = match receiver {
        Receiver::HitSource => Comes::Inert,
        Receiver::BuffOwner => Comes::Created,
    };
    let names = [site.names, &[next]].concat();
    let lists = site.t.read(&names, comes, site.board, site.user)?;
    // It would join a group behind the buffs that its start brings (274D708, 274D7A4).
    if group.is_some() && lists.contains_key(&BuffEvent::BuffStart) {
        let rule = Buffs("require true for a buff with a start");
        node.reject("_buff.disableOverride", rule);
    }
    // With a modifier it can bring others in its finish, before it leaves the group.
    if group.as_ref().is_some_and(|group| group.unique) && !buff.modifiers.is_empty() {
        let rule = Buffs("require DEFAULT for a buff with modifiers");
        node.reject("_buff.overrideType", rule);
    }
    let passive = Passive { buff, lists, group };
    Ok(if derived? {
        Node::CreateDerivedBuff(passive)
    } else {
        Node::CreateBuff(receiver, passive)
    })
}

/// The BuffData `new` that `node` gives this `receiver`: the buff, its group and its `templateKey`.
fn new_buff<'a>(
    node: &Object<'_>,
    mut new: Object<'a>,
    receiver: Receiver,
    site: &Site<'_, '_>,
) -> Result<(Buff, Option<Group>, Field<'a>)> {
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
    require(&mut new, wants);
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
        life.check(once || life.value == "INFINITY", Nodes(rule));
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
        require(&mut new, wants);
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
    let lifetime = new.get("lifeTimeType").and_then(|kind| {
        let endless = receiver == Receiver::BuffOwner;
        match kind.string()? {
            "INFINITY" if endless => Ok(None),
            "LIMITED" => site.entry(node, DURATION, own?).map(Some),
            _ if endless => Err(kind.reject(Attributes("require LIMITED or INFINITY"))),
            _ => Err(kind.reject(Attributes("require LIMITED"))),
        }
    });
    let template = new.get("templateKey").and_then(|template| {
        let named = !template.string()?.is_empty();
        template.require(named, Data("require a key"))?;
        Ok(template)
    });
    let attributes = new.get("attributes").and_then(Field::object);
    new.close();
    let (changes, flags) = attributes_of(attributes?, receiver)?;
    let modifiers = node.judge(|f| modifiers(f, &changes, site.board));
    let buff = Buff {
        key: key?.into(),
        lifetime: lifetime?,
        modifiers: modifiers?,
        flags,
    };
    if buff.is_over() {
        return Err(match site.board.number(DURATION) {
            Some(_) => node.reject(&format!("blackboard[{DURATION}]"), Data(LIFETIME)),
            None => {
                let rule = Data("require INFINITY, or a lifetime");
                node.reject("_buff.lifeTimeType", rule)
            }
        });
    }
    let group = Group {
        unique,
        ..buff.group()
    };
    Ok((buff, (!alone?).then_some(group), template?))
}

/// The modifiers and the flags of a new buff for this `receiver`.
fn attributes_of(
    mut attributes: Object<'_>,
    receiver: Receiver,
) -> Result<(Vec<Change>, Vec<Flag>)> {
    let flags = attributes.get("abnormalFlags").and_then(|flags| {
        let undeadable = flags.value == &serde_json::json!(["UNDEADABLE"]);
        if undeadable && receiver == Receiver::BuffOwner {
            return Ok(vec![Flag::Undeadable]);
        }
        let rule = Attributes("require none, or UNDEADABLE on the owner of the buff");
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
    // It changes only the attack of an enemy, which its hit has read already.
    let weakens = matches!(
        &*changes,
        [Change {
            attribute: Attribute::Atk,
            operation: Operation::FinalScaler,
            key: Some(_),
            ..
        }]
    );
    let rule = "require one FINAL_SCALER of ATK from the board on the source of a hit";
    modifiers.check(weakens || receiver == Receiver::BuffOwner, Attributes(rule));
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
    require(change, wants! { "fetchBaseValueFromSourceEntity": "false" });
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
