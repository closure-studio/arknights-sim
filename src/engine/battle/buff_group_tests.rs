//! Which buffs a unit takes, in which order it has them, and which of a group acts.
use super::buff_tests::{buff, run_for, struck};
use super::event_tests::{costs, pays};
use super::node_tests::{
    clear_all, cost, damage, damage_scale, derive, finish_buff, give, named, new, prefer, run_as,
    with,
};
use super::talent_tests::{keyed, neighbours, passive, uids};
use super::{BattleController, Layer};
use crate::engine::action::{ALL, ActionList, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::Snapshot;
use crate::engine::{BlackboardValue, BuffEvent, BuffId, Fp, InstanceId};
use crate::entity::{
    AbilityBuff, Attribute, BuffState, DamageType, LifeType, Limits, Operation, OverrideType,
};
use crate::trace::Event;
use OverrideType::{Default as Each, Extend, ExtendTime, Stack, Unique};
use std::sync::Arc;

use BuffEvent::{BuffBeforeFinish, BuffDisable, BuffEnable, BuffFinish, BuffStart, TakeDamage};

/// A part of no class, which lets the test look at the battle as the buff of the context.
struct Looks(fn(&mut BattleController, BuffId));

impl std::fmt::Debug for Looks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Looks")
    }
}

impl ActionNode for Looks {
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
        (self.0)(battle, snapshot.buff.unwrap());
        true
    }
}

pub(super) fn looks(
    key: &str,
    event: BuffEvent,
    look: fn(&mut BattleController, BuffId),
) -> AbilityBuff {
    let list = ActionList::new(vec![Box::new(Looks(look))]);
    let mut looks = pays(key, &[]);
    looks.edit().template = named(Arc::new([(event, list)].into()));
    looks
}

impl BattleController {
    #[track_caller]
    pub(super) fn assert_enumeration_error(&self, site: &str, uid: u32) {
        let error = self
            .game()
            .unwrap()
            .checked_result()
            .unwrap_err()
            .to_string();
        let frame = self.fixed_frame_cnt();
        assert_eq!(
            error,
            format!("F{frame} {site} uid {uid}: dictionary changed during enumeration")
        );
    }
}

/// Adds 10 to the attack in the group "own", and pays 1 for its start and 2 for its finish.
fn grouped(kind: OverrideType) -> AbilityBuff {
    let modifiers = [(Attribute::Atk, Operation::Addition, 10.)];
    let mut own = pays("own", &[(BuffStart, 1), (BuffFinish, 2)]).like(buff("own", &modifiers));
    own.edit().alone = false;
    own.edit().limits = Limits {
        kind,
        most: 3,
        valid: -1,
    };
    own
}

/// What the buffs of `id` add to its attack, and what is left of the time of `uid`.
fn state(b: &BattleController, id: InstanceId, uid: u32) -> (Fp, Fp, Option<i32>) {
    let mut plain = b.unit(id).clone();
    plain.buffs = Default::default();
    plain.attributes.mark(Attribute::Atk);
    let added = b.unit(id).atk() - plain.atk();
    (
        added,
        object(b, id, uid).remaining,
        b.unit(id).buffs.stack(uid, false),
    )
}

pub(super) fn object(b: &BattleController, id: InstanceId, uid: u32) -> &BuffState {
    let mut buffs = b.unit(id).buffs.iter();
    buffs.find(|buff| buff.uid == uid).unwrap()
}

fn seconds(seconds: f32) -> Fp {
    Fp::from_float(seconds)
}

/// D41, 274D7AC-B8 and 274E788: there is no buff if it is over after its start or if its group does not
/// take it, although its start and its finish run. `new_buff` (engine/battle/buff.rs) returned the UID.
#[test]
fn a_buff_that_does_not_stay_is_none() {
    let (base, _, rangers) = neighbours();
    let mut over = grouped(Each);
    over.edit().life = LifeType::Immediately;
    let mut b = base.clone();
    let mut new = Some(BuffId {
        target: rangers,
        uid: 0,
    });
    let before = uids(&b, rangers);
    let paid = costs(&mut b, |b| {
        b.put(rangers, None, grouped(Each));
        new = b.bring(rangers, None, over);
    });
    assert_eq!((new, paid), (None, vec![1, 1, 2]));
    assert_eq!(uids(&b, rangers).len(), before.len() + 1);

    for kind in [Unique, Stack, Extend, ExtendTime] {
        let mut b = base.clone();
        let first = b.bring(rangers, None, grouped(kind)).unwrap();
        let mut second = Some(first);
        let paid = costs(&mut b, |b| second = b.bring(rangers, None, grouped(kind)));
        assert_eq!((second, paid), (None, vec![1, 2]), "{kind:?}");
        assert_eq!(uids(&b, rangers).last(), Some(&first.uid));
        // The host can only add one of DEFAULT, for which it goes by the first one too.
        let same = b.add_buff(rangers, None, buff("own", &[]));
        assert_eq!(same, Ok(None), "{kind:?}");
    }
}

/// 274D774: an anonymous inline buff does not compete unless its final override key names a group.
#[test]
fn anonymous_inline_buffs_act_and_finish_by_uid() {
    use crate::parts::buff::{Request, request};
    use crate::read::{Field, Log, Table};
    use std::path::Path;

    let file = Path::new("data/battle/buff_template_data.json");
    let row = Log::load(|log| Table::new(file.into()).get(log, "enemy_dylbhm_summon_enemy"))
        .unwrap()
        .unwrap();
    let raw = &row["eventToActions"]["ON_BUFF_TRIGGER"][0]["_succeedNodes"][1]["_buffToEnemy"];
    let read = |raw: &serde_json::Value| {
        Log::load(|log| {
            let mut fields = Field::root(log, file, raw).object()?;
            let request = request(&mut fields, |_, _| {})?;
            fields.close();
            Ok(request)
        })
    };
    let Request::Own(mut data) = read(raw).unwrap() else {
        panic!()
    };
    assert!(data.key.is_empty() && !data.alone && data.named.is_none());
    let mut db = raw.clone();
    db["loadFromDB"] = true.into();
    assert!(read(&db).err().unwrap().to_string().contains("buffKey"));
    assert_eq!(data.template.as_deref(), Some("empty"));
    let (mut base, _, id) = super::talent_tests::edited_neighbours(|run| {
        run.templates.entry("empty".into()).or_default();
    });
    assert!(base.add_buff(id, None, buff("", &[])).is_err());
    for group in [Some("shared"), None] {
        let mut b = base.clone();
        Arc::make_mut(&mut data).named = group.map(str::to_owned);
        let given = AbilityBuff {
            data: data.clone(),
            board: Arc::default(),
        };
        let [first, second] =
            std::array::from_fn(|_| b.new_buff(id, Some(id), &given, None).unwrap());
        assert_ne!(first.uid, second.uid);
        let buffs = &b.unit(id).buffs;
        assert!(buffs.acts(first.uid));
        assert_eq!(buffs.acts(second.uid), group.is_none());
        assert_eq!(buffs.group(second.uid), group);
        assert!(b.remove_buff(first));
        assert!(!b.remove_buff(first));
        b.finish_buffs(id);
        assert!(b.unit(id).buffs.acts(second.uid));
        assert!(b.remove_buff(second));
        assert!(!b.remove_buff(second));
    }
}

#[test]
fn anonymous_inline_buffs_keep_unprefixed_fields_and_source_suffixes() {
    let (mut b, source, target) = neighbours();
    let mut own = grouped(Unique);
    own.edit().key.clear();
    own.edit().strips = true;
    own.edit().by_card = true;
    Arc::make_mut(&mut own.board).put("value", BlackboardValue::Number(7.));
    let first = b.put(target, None, own.clone());
    assert_eq!(
        b.board(b.unit(target).buffs.board(first)).number("value"),
        Some(7.)
    );
    assert_eq!(b.unit(target).buffs.group(first), Some("^"));
    let group = format!("^{}", b.character(source).card_uid);
    assert_eq!(b.put(target, Some(source), own.clone()), 0);
    assert_eq!(b.unit(target).buffs.queued(&group, 0), Some(first));
    own.edit().named = Some("explicit".into());
    let other = b.put(target, Some(source), own);
    assert_eq!(
        b.unit(target).buffs.group(other),
        Some(format!("explicit{group}").as_str())
    );
}

/// D42, 274C574 and 274C82C: the first buff of a group says how it takes the others and how many. `started`
/// (entity/buff.rs) asked the new one, so that a UNIQUE one was refused behind a DEFAULT one, and a
/// DEFAULT one taken behind a UNIQUE one.
#[test]
fn the_first_buff_of_a_group_decides_how_it_takes_the_others() {
    let (base, _, rangers) = neighbours();
    let mut b = base.clone();
    let first = b.put(rangers, None, grouped(Each));
    let second = b.put(rangers, None, grouped(Unique));
    assert!(second != 0);
    assert_eq!(b.put(rangers, None, grouped(Stack)), second + 1);
    let buffs =
        |b: &BattleController| [0, 1, 2, 3].map(|at| b.unit(rangers).buffs.queued("own", at));
    assert_eq!(
        buffs(&b),
        [Some(first), Some(second), Some(second + 1), None]
    );

    let mut b = base.clone();
    let first = b.put(rangers, None, grouped(Unique));
    assert_eq!(b.put(rangers, None, grouped(Each)), 0);
    // An empty group takes the type of the next one (274E714).
    assert!(b.end_buff(rangers, first));
    let first = b.put(rangers, None, grouped(Each));
    assert_eq!(b.put(rangers, None, grouped(Unique)), first + 1);

    // The limit is that of the first one as well, and its board comes before its data (274C5FC, 274C634).
    let mut b = base.clone();
    let mut two = grouped(Stack);
    let most = ("max_stack_cnt".to_owned(), BlackboardValue::Number(2.));
    two.board = Arc::new([most].into_iter().collect());
    let first = b.put(rangers, None, two);
    for expected in [2, 2, 2] {
        assert_eq!(b.put(rangers, None, grouped(Stack)), 0);
        assert_eq!(state(&b, rangers, first).2, Some(expected));
    }
}

#[test]
fn clearing_a_group_marks_every_entry_without_promoting_one_or_replacing_the_group() {
    let (mut b, _, id) = neighbours();
    let first = b.put(id, None, grouped(Each));
    let mut second = grouped(Each);
    second.edit().template = looks("own", BuffEnable, |_, _| panic!("promoted"))
        .data
        .template
        .clone();
    let second = b.put(id, None, second);
    let group = b.unit(id).buffs.override_group(first).unwrap();
    b.clear_override_group(id, "own");
    for uid in [first, second] {
        assert!(b.unit(id).buffs.is_marked(uid));
    }
    let new = b.put(id, None, grouped(Stack));
    assert_ne!(new, 0);
    assert_eq!(b.unit(id).buffs.override_group(new), Some(group));
    let mut fork = b.clone();
    b.unit_mut(id).buffs.extend_stack_limit(new, 2);
    for (b, expected) in [(&mut b, 5), (&mut fork, 3)] {
        for _ in 0..6 {
            b.put(id, None, grouped(Stack));
        }
        assert_eq!(b.unit(id).buffs.group_stack("own"), expected);
    }
    b.clear_override_group(id, "own");
    let mut unlimited = grouped(Stack);
    unlimited.edit().limits.most = -1;
    let new = b.put(id, None, unlimited);
    b.unit_mut(id).buffs.extend_stack_limit(new, 2);
    b.put(id, None, grouped(Stack));
    assert_eq!(b.unit(id).buffs.group_stack("own"), 2);
}

/// 274C998-CB58, 274A368 and 2742210: a stack multiplies the modifiers of its buff up to the limit that
/// counts, and the longer time stays.
#[test]
fn a_stack_multiplies_the_modifiers_of_the_first() {
    let (base, _, rangers) = neighbours();
    let ten = |count: i32| Fp::from(10 * count);
    let stacks = |most, valid, refills| {
        let mut own = grouped(Stack);
        let limits = &mut own.edit().limits;
        (limits.most, limits.valid) = (most, valid);
        own.edit().refills = refills;
        own
    };
    for (most, valid, expected) in [
        (3, -1, [(1, 1), (2, 2), (3, 3), (3, 3), (3, 3)]),
        (-1, -1, [(1, 1), (2, 2), (3, 3), (4, 4), (5, 5)]),
        (-1, 2, [(1, 1), (2, 2), (3, 2), (4, 2), (5, 2)]),
    ] {
        let mut b = base.clone();
        let first = b.put(rangers, None, stacks(most, valid, false));
        for (at, (count, counts)) in expected.into_iter().enumerate() {
            if at > 0 {
                assert_eq!(b.put(rangers, None, stacks(most, valid, false)), 0);
            }
            let (atk, _, stack) = state(&b, rangers, first);
            assert_eq!((atk, stack), (ten(counts), Some(count)));
            assert_eq!(b.unit(rangers).buffs.stack(first, true), Some(counts));
        }
    }
    for (most, refills, second, expected) in [
        (3, false, 8., 8.),
        (3, false, 2., 5.),
        // Without room for more only `refreshRemainingTimeWhenStackMax` changes the time (274CA10).
        (1, false, 8., 5.),
        (1, true, 8., 8.),
        (1, true, 2., 5.),
    ] {
        let mut b = base.clone();
        let first = b.put(rangers, None, stacks(most, -1, refills).lasts(5.));
        b.put(rangers, None, stacks(most, -1, false).lasts(second));
        let (_, remaining, _) = state(&b, rangers, first);
        assert_eq!(remaining, seconds(expected), "{most} {refills} {second}");
    }
}

/// 274A530 and 274A71C: EXTEND lets the first one last as long as the next one would, and EXTEND_TIME adds
/// the lifetime of that. None of its modifiers comes with it.
#[test]
fn a_group_can_only_extend_its_first() {
    let (base, _, rangers) = neighbours();
    let after = |kind, next: AbilityBuff| {
        let mut b = base.clone();
        let first = b.put(rangers, None, grouped(kind).lasts(5.));
        assert_eq!(b.put(rangers, None, next), 0);
        let (atk, remaining, stack) = state(&b, rangers, first);
        assert_eq!((atk, stack), (Fp::from(10), Some(1)));
        (remaining, object(&b, rangers, first).lifetime)
    };
    let next = |lasts: f32| grouped(Each).lasts(lasts);
    let [two, five, seven] = [2., 5., 7.].map(seconds);
    assert_eq!(after(Extend, next(2.)), (five, five));
    assert_eq!(after(Extend, next(7.)), (seven, five));
    assert_eq!(after(Extend, grouped(Each)), (Fp::from(-1), five));
    assert_eq!(after(ExtendTime, next(2.)), (seven, five + two));
    assert_eq!(after(ExtendTime, grouped(Each)), (five, five));
}

/// D43, 274C1A4: a buff goes behind the last one whose `onEventPriority` is not lower. `list`
/// (entity/buff.rs) had them in the order of their coming, which gave 1, 2, 3, 4, 5.
#[test]
fn the_buffs_hear_of_an_event_by_their_priority() {
    let (mut b, _, rangers) = neighbours();
    let mut bring = |by: i32, template: i32, own: Option<i32>| {
        let mut buff = pays(&format!("by{by}"), &[(TakeDamage, by)]);
        prefer(&buff, template);
        buff.edit().event_priority = own;
        b.put(rangers, None, buff);
    };
    bring(1, 0, None);
    bring(2, 1000, None);
    bring(3, -1000, None);
    // Its own one takes the place of that of the template (2BEE4AC), also a lower one.
    bring(4, 2000, Some(1000));
    bring(5, 0, None);
    let paid = costs(&mut b, |b| {
        struck(b, None, rangers, Fp::from(1), DamageType::Arts);
    });
    assert_eq!(paid, [2, 4, 1, 5, 3]);
}

/// How many buffs the list of the unit has, and how many the map of the UIDs.
fn pay_for_places(b: &mut BattleController, own: BuffId) {
    let buffs = &b.unit(own.target).buffs;
    let all = buffs.clone().begin_walk();
    let mapped = all.iter().filter(|&&uid| buffs.mapped(uid)).count();
    b.modify_cost(None, 100 + 10 * all.len() as i32 + mapped as i32);
}

/// D44, 275A30C: every buff finishes while the list, the map and the groups still have all of them, and
/// only then they go. `clear_but` (engine/battle/buff.rs) took each out before its finish, so that each of
/// them found one less.
#[test]
fn a_clear_finishes_every_buff_before_any_leaves() {
    for keeps in [false, true] {
        let (mut b, _, rangers) = neighbours();
        b.clear_buffs(rangers);
        assert!(uids(&b, rangers).is_empty());
        for key in ["one", "two", "three"] {
            b.put(rangers, None, looks(key, BuffFinish, pay_for_places));
        }
        let paid = costs(&mut b, |b| match keeps {
            false => b.clear_buffs(rangers),
            true => b.clear_buffs_but(rangers, &["three".into()], false),
        });
        let expected = if keeps { vec![133; 2] } else { vec![133; 3] };
        assert_eq!(paid, expected);
        run_for(&mut b, 1);
        assert_eq!(uids(&b, rangers).len(), usize::from(keeps));
    }
}

/// 274D540 and 274DA70: a buff that comes in the finish of one in a clear finds the ended ones in the
/// list and takes them out, after which the next one of their group acts for a moment. Once the list and
/// the group had lost them before.
#[test]
fn a_buff_that_comes_in_a_clear_sweeps_the_ended_ones() {
    let (mut b, _, rangers) = neighbours();
    let look = |b: &mut BattleController, own: BuffId| {
        let next = |b: &BattleController| i32::from(b.unit(own.target).buffs.acts(own.uid + 1));
        let before = next(b);
        b.put(own.target, None, pays("late", &[(BuffFinish, 3)]));
        let after = next(b);
        b.modify_cost(None, 100 + 10 * before + after);
    };
    let mut first = looks("own", BuffFinish, look);
    first.edit().alone = false;
    b.put(rangers, None, first);
    b.put(rangers, None, passive("own", BuffFinish, vec![cost(2)]));
    // The new one is not of the walk, so nothing ends it, and it goes without a finish (275A7EC).
    let paid = costs(&mut b, |b| b.clear_buffs(rangers));
    assert_eq!(paid, [101, 2]);
    assert!(uids(&b, rangers).is_empty());
}

/// Finding 8, 274E808-85C: the map loses a buff before its finish, whereas whoever has a reference keeps
/// it until the next frame recycles the object. One question answered both.
#[test]
fn a_buff_in_its_finish_is_an_object_that_no_uid_finds() {
    let (mut b, _, rangers) = neighbours();
    let look = |b: &mut BattleController, own: BuffId| {
        let mapped = b.unit(own.target).buffs.mapped(own.uid);
        let found = b.remove_buff(own);
        assert_eq!(b.snapshot().buff, Some(own));
        b.modify_cost(None, 1 + i32::from(mapped) * 10 + i32::from(found) * 100);
    };
    let uid = b.put(rangers, None, looks("own", BuffFinish, look));
    let own = BuffId {
        target: rangers,
        uid,
    };
    assert!(b.unit(rangers).buffs.mapped(uid));
    assert!(b.remove_buff(own));
    // It has ended, but its finish has not come.
    assert!(b.unit(rangers).buffs.mapped(uid) && b.has_buff(own));
    assert_eq!(costs(&mut b, |b| b.finish_buffs(rangers)), [1]);
    assert!(!b.unit(rangers).buffs.mapped(uid) && b.has_buff(own));
    run_for(&mut b, 2);
    assert!(!b.has_buff(own));
}

/// Finding 10, 275AD7C-AF74 and 31C003C: with keys to keep, the durable ones stay as well unless the node
/// says otherwise. Without any key everything goes. The field was marked as one that native does not read.
#[test]
fn a_clear_keeps_the_durable_buffs_beside_those_with_a_key() {
    let (base, _, rangers) = neighbours();
    for (kept, also, expected) in [
        (&["kept"][..], false, &["durable", "kept"][..]),
        (&["kept"], true, &["kept"]),
        (&[], false, &[]),
        (&[], true, &[]),
    ] {
        let mut b = base.clone();
        b.clear_buffs(rangers);
        for key in ["gone", "durable", "kept"] {
            let mut own = pays(key, &[]);
            own.edit().durable = key == "durable";
            b.put(rangers, None, own);
        }
        let node = clear_all(kept).but("_alsoRemoveDurableBuff", also.into());
        let mut snapshot = Snapshot {
            target: Some(rangers),
            ..b.snapshot()
        };
        assert!(run_as(&mut b, &[node], BUFF, &mut snapshot));
        b.finish_buffs(rangers);
        let buffs = &b.unit(rangers).buffs;
        let keys = uids(&b, rangers).into_iter();
        let keys: Vec<_> = keys
            .map(|uid| buffs.data(uid).unwrap().key.clone())
            .collect();
        assert_eq!(keys, expected, "{kept:?} {also}");
    }
}

/// 275AB90, as a rebirth calls it (2BCE714): that no key is to stay is no matter of the service, so the durable
/// ones do all the same.
#[test]
fn a_clear_without_a_key_to_keep_still_leaves_the_durable_buffs() {
    let (mut b, _, rangers) = neighbours();
    b.clear_buffs(rangers);
    for key in ["gone", "durable"] {
        let mut own = pays(key, &[]);
        own.edit().durable = key == "durable";
        b.put(rangers, None, own);
    }
    let mut all = b.clone();
    b.clear_buffs_but(rangers, &[], false);
    all.clear_buffs_but(rangers, &[], true);
    for (mut b, left) in [(b, [0, 1]), (all, [0, 0])] {
        b.finish_buffs(rangers);
        let own = ["gone", "durable"].map(|key| keyed(&b, rangers, key).len());
        assert_eq!(own, left);
    }
}

/// 274C0B0-DC and 2759B6C: one that came within the clear is only marked, and goes with the next update.
/// The first one of the list is never asked (274C03C), so an ended one stays there for the next sweep.
#[test]
fn a_clear_with_keys_leaves_what_has_come_since_to_the_next_update() {
    let (mut b, _, rangers) = neighbours();
    b.clear_buffs(rangers);
    let brings = give("BUFF_OWNER", new("late", BuffFinish, vec![cost(3)]));
    b.put(
        rangers,
        None,
        passive("kept", TakeDamage, vec![brings, clear_all(&["kept"])]),
    );
    let strike = |b: &mut BattleController| {
        struck(b, None, rangers, Fp::from(1), DamageType::Arts);
    };
    assert!(costs(&mut b, strike).is_empty());
    let late = *uids(&b, rangers).last().unwrap();
    assert!(b.unit(rangers).buffs.acts(late) && !b.unit(rangers).buffs.mapped(late));
    assert_eq!(costs(&mut b, |b| run_for(b, 1)), [3]);
    assert_eq!(uids(&b, rangers).len(), 1);
}

/// 273FB18-273FE04, 27545BC and 27543E0: with `independentCharacterSource` each operator has a group of its
/// own. Whoever is no operator joins the first of them, and the first operator takes over what it has
/// left. Loading refused all of them but one source.
#[test]
fn each_operator_can_have_a_group_of_its_own() {
    let (base, croissant, rangers) = neighbours();
    let own = || {
        let mut own = grouped(Unique);
        own.edit().by_card = true;
        own
    };
    let card = |b: &BattleController, id: InstanceId| {
        let run = &b.game().unwrap().run;
        run.squad[b.character(id).data].member.card
    };
    let [first, second] = [croissant, rangers].map(|id| format!("own^{}", card(&base, id)));

    let mut b = base.clone();
    let one = b.put(rangers, Some(croissant), own());
    let two = b.put(rangers, Some(rangers), own());
    assert!(two == one + 1 && b.unit(rangers).buffs.acts(one) && b.unit(rangers).buffs.acts(two));
    assert_eq!(b.unit(rangers).buffs.group(one), Some(&*first));
    assert_eq!(b.unit(rangers).buffs.group(two), Some(&*second));
    assert_eq!(b.put(rangers, Some(rangers), own()), 0);
    assert_eq!(b.put(rangers, None, own()), 0);
    // The first of the map is that of Croissant, so without hers nobody's goes there.
    assert!(b.end_buff(rangers, one));
    let nobody = b.put(rangers, None, own());
    assert_eq!(b.unit(rangers).buffs.group(nobody), Some(&*first));

    let mut b = base.clone();
    let nobody = b.put(rangers, None, own());
    assert_eq!(b.unit(rangers).buffs.group(nobody), Some("own^"));
    assert_eq!(b.put(rangers, Some(croissant), own()), 0);
    assert_eq!(b.unit(rangers).buffs.queued(&first, 0), Some(nobody));
    assert_eq!(b.unit(rangers).buffs.queued("own^", 0), None);

    // With `disableOverride` the key alone is missing, and the card still makes a group (273FB5C).
    let mut b = base;
    let mut alone = own();
    alone.edit().alone = true;
    let one = b.put(rangers, Some(croissant), alone.clone());
    let group = first.strip_prefix("own").unwrap();
    assert_eq!(b.unit(rangers).buffs.group(one), Some(group));
    assert_eq!(b.put(rangers, Some(croissant), alone), 0);
}

/// 31B1660 and 2741ABC: a buff derived from another can be on another unit, where it ends with it. Loading
/// refused that.
#[test]
fn a_buff_can_derive_one_on_another_unit() {
    let (mut b, croissant, rangers) = neighbours();
    let node =
        derive(new("child", BuffFinish, vec![cost(1)])).but("_buffOwner", "BUFF_SOURCE".into());
    let parent = b.put(
        rangers,
        Some(croissant),
        passive("parent", TakeDamage, vec![node]),
    );
    struck(&mut b, None, rangers, Fp::from(1), DamageType::Arts);
    assert_eq!(keyed(&b, croissant, "child").len(), 1);
    let paid = costs(&mut b, |b| {
        b.end_buff(rangers, parent);
        b.finish_buffs(croissant);
    });
    assert_eq!(paid, [1]);
}

/// Finding 11, 322C2B4-322C558: a DamageScale that is stackable takes the whole stack of its buff or the
/// valid part, by a formula of its own unless it is one minus, and fails without a buff. Loading refused
/// the flag, and the scale was that of a stack of 1.
#[test]
fn a_damage_scale_can_count_the_stack_of_its_buff() {
    let (base, _, rangers) = neighbours();
    let mut own = grouped(Stack);
    let limits = &mut own.edit().limits;
    (limits.most, limits.valid) = (-1, 2);
    let mut b = base;
    let first = b.put(rangers, None, own.clone());
    for _ in 0..2 {
        b.put(rangers, None, own.clone());
    }
    let scaled = |by: f32, one_minus: bool, valid: Option<bool>, buff: bool| {
        let mut b = b.clone();
        let node = damage_scale(by)
            .with("damage_resistance", by)
            .but("_isOneMinus", one_minus.into())
            .but("_isStackable", valid.is_some().into())
            .but("_isValidStackCnt", valid.unwrap_or(true).into());
        let buff = buff.then_some(BuffId {
            target: rangers,
            uid: first,
        });
        let mut snapshot = Snapshot {
            buff,
            modifier: damage(&b, None, rangers, DamageType::Arts),
            ..b.snapshot()
        };
        let before = snapshot.modifier.value();
        let went = run_as(&mut b, &[node], BUFF, &mut snapshot);
        went.then(|| snapshot.modifier.value() / before)
    };
    let quarter = |count: i32| Some(Fp::from(count) / Fp::from(4));
    assert_eq!(scaled(0.25, false, None, true), quarter(1));
    assert_eq!(scaled(0.25, false, Some(false), true), quarter(4 + 3));
    assert_eq!(scaled(0.25, false, Some(true), true), quarter(4 + 2));
    assert_eq!(scaled(-0.25, false, Some(true), true), quarter(4));
    assert_eq!(scaled(0.25, true, None, true), quarter(3));
    assert_eq!(scaled(0.25, true, Some(false), true), quarter(1));
    assert_eq!(scaled(0.25, true, Some(true), true), quarter(2));
    assert_eq!(scaled(0.5, true, Some(false), true), quarter(0));
    assert_eq!(scaled(0.25, false, Some(false), false), None);
    assert_eq!(scaled(0.25, false, None, false), quarter(1));
}

/// Finding 9, 31AF60C-634 and 27420BC-2210: one of the stack goes, the time starts again, and only the last
/// one ends the buff. The field was marked as one that native does not read, and the buff ended.
#[test]
fn a_finish_can_take_one_of_the_stack() {
    let (mut b, _, rangers) = neighbours();
    let own = || grouped(Stack).lasts(5.);
    let first = b.put(rangers, None, own());
    b.put(rangers, None, own());
    run_for(&mut b, 30);
    let mut snapshot = Snapshot {
        buff: Some(BuffId {
            target: rangers,
            uid: first,
        }),
        ..b.snapshot()
    };
    let node = finish_buff().but("_decCntIfStack", true.into());
    let mut finish = |b: &mut BattleController| {
        assert!(run_as(b, &[node.clone()], BUFF, &mut snapshot));
        b.finish_buffs(rangers);
    };
    assert!(state(&b, rangers, first).1 < seconds(4.1));
    assert!(costs(&mut b, &mut finish).is_empty());
    assert_eq!(
        state(&b, rangers, first),
        (Fp::from(10), seconds(5.), Some(1))
    );
    assert_eq!(costs(&mut b, finish), [2]);
}

/// 2744848 with 27420BC: a stack whose time is over loses one, or all with `clearAllStackCntWhenTimeUp`.
/// Every buff ended with its time.
#[test]
fn a_stack_loses_one_with_its_time() {
    let (base, _, rangers) = neighbours();
    for (empties, expected) in [(false, &[10, 20, 30][..]), (true, &[10])] {
        let mut b = base.clone();
        let own = || {
            let mut own = grouped(Stack);
            own.edit().empties = empties;
            own.lasts(9.5 / 30.)
        };
        let first = b.put(rangers, None, own());
        b.put(rangers, None, own());
        b.put(rangers, None, own());
        let mut ends = Vec::new();
        let mut stack = Some(3);
        for update in 1..=40 {
            run_for(&mut b, 1);
            let next = b.unit(rangers).buffs.stack(first, false);
            if next != stack {
                ends.push(update);
            }
            stack = next.or(stack);
            if keyed(&b, rangers, "own").is_empty() {
                break;
            }
        }
        assert_eq!(ends, expected, "{empties}");
    }
}

/// 274C97C and 274D708: the ones that the start of a buff brings join its group before it does, so the first
/// of two with one priority is the one that comes later. Loading refused this.
#[test]
fn a_group_goes_by_the_uid_among_equal_priorities() {
    let (mut b, _, rangers) = neighbours();
    let mut inner = new("own", TakeDamage, vec![cost(2)]);
    inner.grouped = true;
    let own = with(
        buff("own", &[]),
        &[
            (BuffStart, vec![give("BUFF_OWNER", inner)]),
            (TakeDamage, vec![cost(1)]),
        ],
    );
    let uid = b.put(rangers, None, own);
    let queued = [0, 1].map(|at| b.unit(rangers).buffs.queued("own", at));
    assert_eq!(queued, [Some(uid), Some(uid + 1)]);
    let paid = costs(&mut b, |b| {
        b.raise(TakeDamage, rangers, Layer::default());
    });
    assert_eq!(paid, [1]);
    let rows = b.trace().unwrap().iter().rev();
    let on = rows.filter_map(|row| match row.event {
        Event::BuffOn { buff, .. } => Some(buff),
        _ => None,
    });
    // The rows come as each NewBuff returns.
    assert_eq!(on.take(2).collect::<Vec<_>>(), [uid, uid + 1]);
}

// 2744224 and 2744318 switch the modifiers before either pre-init buff has started.
#[test]
fn talent_competition_enables_and_disables_before_either_start() {
    use super::talent_tests::edited_neighbours;
    use crate::trace::Event;
    let own = |add, start, enable, disable| {
        let effects = [(Attribute::Atk, Operation::Addition, add)];
        let mut own = pays(
            "pair",
            &[
                (BuffStart, start),
                (BuffEnable, enable),
                (BuffDisable, disable),
            ],
        )
        .like(buff("pair", &effects));
        own.edit().alone = false;
        own
    };
    let (b, _, _) = edited_neighbours(|run| {
        let op = &mut run.squad[1];
        let pair = vec![own(10., 11, 12, 13), own(20., 21, 22, 23)];
        op.talents.push(op.combat.passive_talent(None, true, pair));
    });
    let events: Vec<_> = b
        .trace()
        .unwrap()
        .iter()
        .filter_map(|row| match row.event {
            Event::CostMod { delta, .. } if delta >= 11 && row.frame >= 690 => {
                Some((row.frame, delta))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        events,
        [(690, 12), (690, 22), (690, 13), (691, 11), (691, 21)]
    );
}

/// 274CB74, 2744224 and 2744318: the one that is to act is enabled before the other one of its group stops.
/// No event told of either.
#[test]
fn a_group_enables_the_next_before_the_last_one_stops() {
    let (mut b, _, rangers) = neighbours();
    let adds = |add: f32, events: &[(BuffEvent, i32)]| {
        let modifiers = [(Attribute::Atk, Operation::Addition, add)];
        let mut own = pays("own", events).like(buff("own", &modifiers));
        own.edit().alone = false;
        own
    };
    let low = adds(10., &[(BuffEnable, 1), (BuffDisable, 2)]);
    let high = adds(
        20.,
        &[
            (BuffStart, 3),
            (BuffEnable, 4),
            (BuffDisable, 5),
            (BuffFinish, 6),
        ],
    );
    assert_eq!(costs(&mut b, |b| _ = b.put(rangers, None, low)), [1]);
    let mut uid = 0;
    let paid = costs(&mut b, |b| uid = b.put(rangers, None, high));
    assert_eq!(paid, [3, 4, 2]);
    // It is marked, and the next one acts, before it finishes.
    assert_eq!(costs(&mut b, |b| _ = b.end_buff(rangers, uid)), [5, 1]);
    assert_eq!(costs(&mut b, |b| b.finish_buffs(rangers)), [6]);
}

/// 2741A2C-2741AAC: the nodes for ON_BUFF_BEFORE_FINISH find their buff as it was, and an end that they
/// bring goes through at once. No event came before the mark.
#[test]
fn a_buff_hears_of_its_end_while_it_still_acts() {
    let look = |b: &mut BattleController, own: BuffId| {
        let state = |b: &BattleController| {
            let buffs = &b.unit(own.target).buffs;
            10 * i32::from(buffs.acts(own.uid)) + i32::from(buffs.is_marked(own.uid))
        };
        let before = state(b);
        assert!(b.mark_finish(own, true));
        let after = state(b);
        b.modify_cost(None, 100 * before + after);
    };
    let (mut b, _, rangers) = neighbours();
    let uid = b.put(rangers, None, looks("own", BuffBeforeFinish, look));
    let from = b.trace().unwrap().len();
    assert_eq!(costs(&mut b, |b| _ = b.end_buff(rangers, uid)), [1001]);
    let rows = b.trace().unwrap()[from..].iter();
    let off = rows.filter(|r| matches!(r.event, Event::BuffOff { buff, .. } if buff == uid));
    assert_eq!(off.count(), 1);
    assert!(costs(&mut b, |b| assert!(!b.end_buff(rangers, uid))).is_empty());
}

/// 2BFC260-280: the BuffData that a component has itself is found by its template, so that its key can have
/// a blank, which belongs to the group (27511DC), or nothing.
#[test]
fn the_keys_of_shipped_buffs_can_have_a_blank_or_be_empty() {
    use super::ability_tests::input;
    use super::side_tests::{DATA, start};
    use super::skill_tests::{fill, only, run_to};
    use crate::stage::{Operation, Run};

    let battle = |key: &str, phase, skill| {
        let at = if phase == 0 { (3, 2) } else { (3, 5) };
        let mut party = input(&[(key, 1, at, 1)]);
        let first = party.operations[0];
        party.operations.push(Operation {
            stamp: (45_f32 / 30.).to_bits(),
            op: 2,
            ..first
        });
        let m = &mut party.squad[0];
        (m.phase, m.skill) = (phase, skill);
        m.skill_level = u8::from(skill >= 0).into();
        m.potential = if phase == 0 { 5 } else { 0 };
        let mut run = Run::load(&DATA.0, "main_00-01", &DATA.1, &party).unwrap();
        run.initial = run.cap;
        let mut b = start(run);
        run_to(&mut b, 40);
        let id = only(&b);
        fill(&mut b, id);
        (b, id)
    };
    for (key, skill, buff, frames) in [
        ("char_369_bena", 0, "bena_s_1[switch mode]", 100),
        ("char_369_bena", 1, "bena_s_2[switch mode]", 100),
        ("char_478_kirara", 1, "kirara_s_2[enermy effect]", 1800),
        ("char_421_crow", 0, "crow_trait[heal fake]", 1800),
        ("char_421_crow", 1, "crow_trait[heal fake]", 1800),
    ] {
        let (mut b, _) = battle(key, 2, skill);
        let given = |b: &BattleController| {
            let rows = b.trace().unwrap().iter();
            rows.filter(|r| matches!(&r.event, Event::BuffNew { key, .. } if key == buff))
                .count()
        };
        while given(&b) == 0 && b.fixed_frame_cnt() < frames {
            b.on_tick(|_, _| {});
        }
        assert!(given(&b) > 0, "{key} {skill}");
        assert!(b.game().unwrap().error.get().is_none());
    }
    let (b, _) = battle("char_4136_phonor", 0, -1);
    assert!(b.game().unwrap().error.get().is_none());
}
