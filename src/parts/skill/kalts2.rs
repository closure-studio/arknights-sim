//! Kalts2StatesRecorder: the cards that a third skill withdrew, and what they hold until it ends.
use super::*;
use crate::engine::{BlackboardValue as Value, CardRef, ObjectPtr, PlayerSide as Side, Reason};
use crate::entity::card::{CardBuff, Lifetime};
use crate::stage::GridPosition;
use std::collections::BTreeMap;

/// DynamicBuildConditionMask that _CheckKalts2ExtraBuildable 2A5E3A8 answers for (2A5DF34).
const CARD_CHECK: f32 = 2.;

#[derive(Debug)]
struct Keys {
    buffs: Vec<String>,
    grant: String,
    checker: String,
    mask: String,
    inherit: String,
    count: String,
    uids: [String; 2],
}
#[derive(Clone, Debug)]
pub(in crate::parts) struct Recorder(Arc<Keys>);

#[derive(Clone, Default)]
struct Record {
    count: i32,
    uids: [u32; 2],
}
/// By the card of the owner. Character.OnRecycle 2B686B0 gives the skill back to its pool before a
/// move like a respawn takes one, and GameObjectPool.Allocate 49FC444 takes the last returned: the same
/// recorder with the same record.
#[derive(Clone, Default)]
struct Records(BTreeMap<(Side, u32), Record>);

pub(in crate::parts) fn read(d: &mut dyn Fields) -> Result<Behaviour> {
    let buffs = d.words("_cardBuffKeyList")?;
    let mut key = |k| d.word(k).map(Option::unwrap_or_default);
    Ok(Arc::new(Recorder(Arc::new(Keys {
        buffs,
        grant: key("_deckEffectBuffKey")?,
        checker: key("_cardBuildableCheckerBuffKey")?,
        mask: key("_dynamicBuildConditionMaskBBKey")?,
        inherit: key("_inherateProgressFromSharedBlackboardBBKey")?,
        count: key("_affectedCardCntKey")?,
        uids: [key("_affectedCardUIDKey_1")?, key("_affectedCardUIDKey_2")?],
    }))))
}

/// That of the skill of the character `id`.
pub(in crate::parts) fn recorder(b: &Battle, id: Id) -> Option<Recorder> {
    if !b.is_character(id) || !b.has_skill(id) {
        return None;
    }
    let mut parts = b.skill(id).behaviours.iter();
    parts
        .find_map(|part| part.1.own.find::<Recorder>())
        .cloned()
}

/// _CheckKalts2ExtraBuildable 2A5E3A8. The native closure holds the recorder; `uid` finds its owner of now.
fn in_range(b: &Battle, c: CardRef, at: GridPosition) -> bool {
    let mut own = b.card(c).buffs.iter().filter(|buff| buff.checker.is_some());
    own.all(|buff| {
        let owner = buff.uid.and_then(|uid| b.first_character(uid));
        owner.is_some_and(|id| {
            recorder(b, id).is_some() && b.alive(id) && b.attack_contains(id, at.center(), false)
        })
    })
}

impl Recorder {
    fn record<'b>(&self, b: &'b mut Battle, id: Id) -> &'b mut Record {
        let key = (b.unit(id).player_side, b.character(id).card_uid);
        if b.mode_state.find::<Records>().is_none() {
            b.mode_state.add(Records::default());
        }
        let all = &mut b.mode_state.get_mut::<Records>().0;
        all.entry(key).or_default()
    }
    /// The recorded cards of the deck of the owner: the second one only after exactly two (2A5DB54).
    fn cards(&self, b: &mut Battle, id: Id) -> Vec<CardRef> {
        let Record { count, uids } = self.record(b, id).clone();
        let known = match count {
            ..=0 => 0,
            2 => 2,
            _ => 1,
        };
        let side = b.unit(id).player_side;
        let uids = uids[..known].iter().filter(|&&uid| uid != 0);
        uids.filter_map(|&uid| b.find_card(side, uid)).collect()
    }
    /// OnInit 2A5D6A8 and _ResetSharedData 2A5D934.
    fn restore(&self, b: &mut Battle, id: Id) {
        self.record(b, id).uids[0] = 0;
        let keys = &*self.0;
        let shared = b.shared_data(id);
        if shared.truth(&keys.inherit) != Some(true) {
            return;
        }
        let count = shared.int(&keys.count).unwrap_or(0);
        let uids = keys.uids.each_ref().map(|key| {
            let uid = shared.text(key).and_then(|text| text.parse().ok());
            uid.unwrap_or(0)
        });
        shared.put(&keys.count, Value::Number(0.));
        for key in &keys.uids {
            shared.put(key, Value::String("0".into()));
        }
        let own = self.record(b, id);
        own.count += count;
        own.uids = uids;
    }
    /// AssignAffectedCardInfo 2A5E110: only the first and the second one have a place.
    pub(in crate::parts) fn affect(&self, b: &mut Battle, id: Id, uid: u32) {
        let own = self.record(b, id);
        let place = own.count;
        own.count += 1;
        match place {
            0 => own.uids[0] = uid,
            1 => own.uids[1] = uid,
            _ => {}
        }
    }
    /// Kalts2S3RegisterExtraBuildableChecker 2A5DE78.
    pub(in crate::parts) fn register(&self, b: &mut Battle, id: Id, uid: u32) {
        let Some(c) = b.find_card(b.unit(id).player_side, uid) else {
            return;
        };
        let mut board = Blackboard::default();
        board.put(&self.0.mask, Value::Number(CARD_CHECK));
        let buff = CardBuff {
            checker: Some(in_range),
            key: self.0.checker.clone(),
            board,
            ratio: false,
            owner: ObjectPtr::new(b, id),
            stack_key: String::new(),
            advance: 0,
            uid: Some(b.character(id).card_uid),
            source: None,
            life: Lifetime::Next,
        };
        b.add_card_buff(c, buff);
    }
    /// RecordCardInfoToSharedBlackboard 2A5E1AC.
    pub(in crate::parts) fn save(&self, b: &mut Battle, id: Id) {
        let own = self.record(b, id).clone();
        let shared = b.shared_data(id);
        shared.put(&self.0.count, Value::Number(own.count as f32));
        for (key, uid) in self.0.uids.iter().zip(own.uids) {
            shared.put(key, Value::String(uid.to_string()));
        }
    }
    /// Kalts2S3ApplyPunishBuff 2A5DB8C and 2A5DDC4.
    pub(in crate::parts) fn punish(&self, b: &mut Battle, id: Id) {
        for c in self.cards(b, id) {
            for key in self.0.buffs.iter().filter(|key| !key.is_empty()) {
                forget(b, c, key);
            }
            b.finish_grants(c, &self.0.grant);
        }
    }
    /// Kalts2S3ClearExtraBuildableChecker 2A5DABC.
    pub(in crate::parts) fn clear(&self, b: &mut Battle, id: Id) {
        for c in self.cards(b, id) {
            forget(b, c, &self.0.checker);
        }
    }
    /// ResetAffectedCardInfo 2A5DC40.
    pub(in crate::parts) fn reset(&self, b: &mut Battle, id: Id) {
        *self.record(b, id) = Record::default();
    }
}
/// RemoveCardBuffByKey 27907A8 / FinishCardBuffByKey 2790D98.
fn forget(b: &mut Battle, c: CardRef, key: &str) {
    if b.card(c).buffs.iter().any(|buff| buff.key == key) {
        b.card_mut(c).buffs.retain(|buff| buff.key != key);
        b.recompute_card(c);
    }
}

impl SkillBehaviour for Recorder {
    fn event(&self, b: &mut Battle, id: Id, i: usize, event: SkillEvent) {
        match event {
            SkillEvent::OnInit => {
                if recorder(b, id).is_none() {
                    b.skill_mut(id).behaviours[i].1.own.add(self.clone());
                }
                self.restore(b, id);
            }
            // OnOwnerFinish 2A5DA1C.
            SkillEvent::Leave if b.unit(id).finish_reason != Some(Reason::MoveLikeRespawnSelf) => {
                self.clear(b, id);
                self.punish(b, id);
                self.reset(b, id);
            }
            _ => {}
        }
    }
}
