//! Act55SideBossManager 28D0E24: two bosses with one skill clock, the anchors of the kingdom, burning cards and bats.
use super::*;
use crate::engine::{Arg, PlayerSide, RangeOptions, Reason};
use crate::entity::{AbilityBuff, AbilitySpec, Assignment, Family, card::Grant};
use crate::parts::ability::listener::kingdom::{cast_zone, remove_all, remove_tiles};
use crate::sort::list_sort;

#[cfg(test)]
mod tests;

pub(crate) const BOSSES: &str = "env_050_act55side_boss";
const OPERATORS: i32 = 0x27f; // 28D57B8

/// `_blksnkEnemyKey` and `_hlystpEnemyKey`.
const BLKSNK: usize = 0;
const HLYSTP: usize = 1;

struct Rules {
    keys: [String; 2],
    anchors: Vec<String>,
    finished: Arc<BuffData>,
    shared: Arc<BuffData>,
    /// `_sharedSkillInterval` and `_sharedSkillFirstInterval`, each with its key.
    intervals: [(String, f32); 2],
    ignite: Grant,
    refresh: f32,
    bats: Vec<String>,
    protection: Arc<BuffData>,
    cols: Vec<(i32, i32)>,
    cols_key: String,
    ability: AbilitySpec,
}
struct Bosses(Arc<Rules>);

pub(in crate::parts) fn read(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Arc<dyn Manager>> {
    let user = User {
        log: o.field.log,
        file: o.field.file,
        path: load.key,
    };
    let field = "_fireballAbility";
    let (index, ability) = load
        .p
        .environment_ability(load.key, user, load.bb, o, field)?;
    load.ability = Some(index);
    let mut interval = |key, value| Ok((o.string(key)?.to_owned(), o.real(value)?));
    let intervals = [
        interval("_sharedSkillIntervalKey", "_sharedSkillInterval")?,
        interval("_sharedSkillFirstIntervalKey", "_sharedSkillFirstInterval")?,
    ];
    let mut cols = vec![];
    o.each("_fireballColRanges", &mut |f| {
        cols.push((f.whole("startCol")?, f.whole("endCol")?));
        Ok(())
    })?;
    Ok(Arc::new(Bosses(Arc::new(Rules {
        keys: [
            o.string("_blksnkEnemyKey")?.into(),
            o.string("_hlystpEnemyKey")?.into(),
        ],
        anchors: o.words("_kingdomAnchorTileBlackboardKeys")?,
        finished: load.buff(o, "_buffWhenPartnerFinished")?,
        shared: load.buff(o, "_buffToCastSharedSkill")?,
        intervals,
        ignite: ignite(o, load)?,
        refresh: o.real("_permanentIgniteRefreshInterval")?,
        bats: o.words("_batEnemyKeys")?,
        protection: load.buff(o, "_buffWhileBatsOnField")?,
        cols,
        cols_key: o.string("_fireballColRangesKey")?.into(),
        ability,
    }))))
}
/// `_igniteDeckBuff`, which every card gets without a board (28D5848).
fn ignite(o: &mut Object<'_>, load: &mut Load<'_>) -> Result<Grant> {
    let mut row = None;
    o.below("_igniteDeckBuff", &mut |f| {
        let mut request = None;
        f.below("buff", &mut |f| {
            request = Some(buff::request(f, |_, _| {})?);
            Ok(())
        })?;
        f.ignore(
            Unused::Battle,
            &[
                "cardEffectType",
                "cardAnimWhenDeckbuffAdd",
                "showToastWhenAffect",
            ],
        );
        let names = &[("ALL_THE_TIME", 0), ("UNTIL_NEXT_SPAWN", 1)];
        let next = f.member("lifeType", names, Data("require a deck lifetime"))? == 1;
        row = Some((
            request.expect("it has been read"),
            next,
            f.truth("affectInHand")?,
            f.truth("affectOutOfHand")?,
            f.truth("ignoreSpecialBuild")?,
            !f.truth("wontSpawnWhenRallyPointSwitch")?,
        ));
        Ok(())
    })?;
    let (request, next, in_hand, off_hand, ignore_special, on_switch) =
        row.expect("it has been read");
    let data = load.compile(o, &[request])?.remove(0);
    Ok(Grant {
        key: data.key.clone(),
        given: AbilityBuff {
            data,
            board: Arc::default(),
        },
        in_hand,
        off_hand,
        next,
        ignore_special,
        on_switch,
    })
}

/// Tiles in the order of the value under their key, and which of them comes next.
#[derive(Clone)]
struct Anchors {
    key: String,
    tiles: Vec<Grid>,
    next: usize,
}
#[derive(Clone)]
struct State {
    rules: Arc<Rules>,
    /// m_blksnk and m_hlystp
    bosses: [ObjectPtr; 2],
    bats: Vec<ObjectPtr>,
    last_phase: bool,
    interval: Fp,
    first: Fp,
    left: Fp,
    /// m_isHandPermanentlyIgnited with m_permanentIgniteTimer
    ignited: Option<Fp>,
    /// m_permanentlyIgnitedCards
    cards: Vec<crate::engine::CardRef>,
    cols: Vec<(i32, i32)>,
    anchors: Vec<Anchors>,
    /// m_kingdomAbilities
    kingdoms: Vec<AbilityRef>,
    ability: Option<AbilityRef>,
}
impl State {
    fn is(&self, b: &B, boss: usize, id: Id) -> bool {
        // 28D33CC
        let key = &self.rules.keys[boss];
        !key.is_empty() && b.unit_key(id).contains(key.as_str())
    }
}
fn state(b: &mut B) -> Option<&mut State> {
    b.manager_state(BOSSES)
}
fn boss(b: &B, which: usize) -> Option<Id> {
    b.env(BOSSES)?.find::<State>()?.bosses[which].lock(b)
}
/// _ParseColRanges 28D214C, which leaves out what it cannot read.
fn col_ranges(text: &str) -> Vec<(i32, i32)> {
    let range = |part: &str| {
        let (start, end) = part.split_once('-')?;
        Some((start.trim().parse().ok()?, end.trim().parse().ok()?))
    };
    text.split('|').filter_map(range).collect()
}
/// _CollectKingdomAnchors 28D1044 with the comparison 28D5A5C.
fn anchors(b: &B, key: &str) -> Option<Anchors> {
    let mut tiles: Vec<_> = b
        .all_tiles()
        .filter(|&at| !key.is_empty() && b.tile(at).board.has(key))
        .collect();
    let order = |at: Grid| Fp::from_float(b.tile(at).board.number(key).unwrap_or(0.));
    list_sort(&mut tiles, |&l, &r| order(l).cmp(&order(r)));
    (!tiles.is_empty()).then(|| Anchors {
        key: key.to_ascii_lowercase(),
        tiles,
        next: 0,
    })
}
fn grant(b: &mut B, id: Id, buff: &Arc<BuffData>) {
    let board = buff.join(&Blackboard::default());
    b.create_buff((id, None), buff, board, None, None);
}

impl Manager for Bosses {}
impl Component for Bosses {
    fn init(&self, b: &mut B, me: Part) {
        let rules = &self.0;
        let board = b.environment(me.uid).unwrap().board.clone();
        let [interval, first] = [0, 1].map(|i| {
            let (key, value) = &rules.intervals[i];
            b.fp(Some(&board), key, *value)
        });
        let own = b.board(Some(&board));
        let mut cols = own
            .text(&rules.cols_key)
            .map(col_ranges)
            .unwrap_or_default();
        if cols.is_empty() {
            cols.clone_from(&rules.cols);
        }
        let anchors = rules.anchors.iter().filter_map(|key| anchors(b, key));
        let own = State {
            rules: rules.clone(),
            bosses: [ObjectPtr::NULL; 2],
            bats: vec![],
            last_phase: false,
            interval,
            first,
            left: first,
            ignited: None,
            cards: vec![],
            cols,
            anchors: anchors.collect(),
            kingdoms: vec![],
            ability: None,
        };
        b.env_state(me).add(own);
        type On = fn(&mut B, Id);
        let heard: [(BattleEvent, On); 2] = [
            (BattleEvent::UnitBorn, born),
            (BattleEvent::UnitFinish, finished),
        ];
        for (event, act) in heard {
            let listener = move |b: &mut B, (id, _): (Option<Id>, Arg)| {
                if let Some(id) = id.filter(|&id| b.is_enemy(id)) {
                    act(b, id);
                }
            };
            b.env_listen(me.uid, event, Arc::new(listener));
        }
    }
    /// 28D1628
    fn tick(&self, b: &mut B, _: Part, dt: Fp) {
        share_skill(b, dt);
        let refresh = Fp::from_float(self.0.refresh);
        let Some(left) = state(b).and_then(|own| own.ignited.as_mut()) else {
            return;
        };
        *left = *left - dt;
        if *left <= Fp::default() {
            *left = refresh;
            ignite_hand(b);
        }
    }
}
/// _TickSharedSkill 28D1760: one that still affects holds back both.
fn share_skill(b: &mut B, dt: Fp) {
    let casters = [BLKSNK, HLYSTP].map(|which| boss(b, which).filter(|&id| b.alive(id)));
    let own = state(b).expect("it ticks");
    if own.interval <= Fp::default() || casters == [None; 2] {
        return;
    }
    own.left = own.left - dt;
    if own.left > Fp::default() {
        return;
    }
    let busy = casters.into_iter().flatten().any(|id| {
        let mut skills = b.enemy(id).skills.iter();
        skills.any(|skill| b.affecting(&skill.ability))
    });
    if busy {
        return;
    }
    let own = state(b).expect("it ticks");
    own.left = own.interval;
    let shared = own.rules.shared.clone();
    for id in casters.into_iter().flatten() {
        grant(b, id, &shared);
    }
}
/// _IgniteCardsInHand 28D193C and 28D56C8.
fn ignite_hand(b: &mut B) {
    let Some(rules) = state(b).map(|own| own.rules.clone()) else {
        return;
    };
    let key = &rules.ignite.key;
    for card in b.hand(PlayerSide::Default).collect::<Vec<_>>() {
        if !b.in_hand(card) || b.card_data(card).profession & OPERATORS == 0 {
            continue;
        }
        let known = state(b).is_some_and(|own| own.cards.contains(&card));
        if known && b.card(card).grants.iter().any(|grant| grant.key == *key) {
            continue;
        }
        if !known {
            b.finish_grants(card, key);
            state(b).expect("it is there").cards.push(card);
        }
        b.card_mut(card).grants.push(rules.ignite.clone());
        b.refresh_card_snapshot(card);
    }
}
/// _ClearIgniteFromAllCards 28D47F0
fn clear_hand(b: &mut B) {
    let Some(own) = state(b) else { return };
    own.cards.clear();
    let rules = own.rules.clone();
    for card in b.hand(PlayerSide::Default).collect::<Vec<_>>() {
        b.finish_grants(card, &rules.ignite.key);
    }
}
/// _OnUnitBorn 28D499C
fn born(b: &mut B, id: Id) {
    let first = [BLKSNK, HLYSTP].iter().all(|&at| boss(b, at).is_none());
    let ptr = ObjectPtr::new(b, id);
    let own = b.env(BOSSES).and_then(|env| env.find::<State>());
    let own = own.expect("it listens");
    let which = [BLKSNK, HLYSTP].into_iter().find(|&at| own.is(b, at, id));
    let bat = own.rules.bats.iter().any(|key| *key == *b.unit_key(id));
    let own = state(b).expect("it listens");
    if let Some(which) = which {
        own.bosses[which] = ptr;
        if first {
            own.left = own.first;
        }
        // 28D4C10
        let both = [BLKSNK, HLYSTP].iter().all(|&at| boss(b, at).is_some());
        state(b).expect("it listens").last_phase |= both;
    } else if bat {
        own.bats.push(ptr);
    } else {
        return;
    }
    protect(b);
}
/// _OnUnitFinish 28D4CB0
fn finished(b: &mut B, id: Id) {
    let own = b.env(BOSSES).and_then(|env| env.find::<State>());
    let own = own.expect("it listens");
    let which = [BLKSNK, HLYSTP].into_iter().find(|&at| own.is(b, at, id));
    let Some(which) = which else {
        // 28D4E20
        if own.rules.bats.iter().any(|key| *key == *b.unit_key(id)) {
            let ptr = ObjectPtr::new(b, id);
            state(b).expect("it listens").bats.retain(|&bat| bat != ptr);
            protect(b);
        }
        return;
    };
    let killed = matches!(
        b.unit(id).finish_reason,
        Some(Reason::HpZero | Reason::HpZeroWithNoSource)
    );
    // 28D36D8: only one of the two has a partner.
    let place = [BLKSNK, HLYSTP]
        .into_iter()
        .find(|&at| boss(b, at) == Some(id));
    let partner = place.and_then(|at| boss(b, BLKSNK + HLYSTP - at));
    if let Some(partner) = partner.filter(|&id| killed && b.alive_or_dying(id)) {
        let buff = own.rules.finished.clone();
        grant(b, partner, &buff);
    }
    if boss(b, which).is_none_or(|own| own == id) {
        state(b).expect("it listens").bosses[which] = ObjectPtr::NULL;
    }
    if which == BLKSNK && boss(b, BLKSNK).is_none() {
        state(b).expect("it listens").ignited = None;
        clear_hand(b);
    }
}
/// _RefreshBatProtection 28D4308 and _ApplyBatProtection 28D44BC.
fn protect(b: &mut B) {
    let mut bats = std::mem::take(&mut state(b).expect("it listens").bats);
    bats.retain(|bat| bat.lock(b).is_some());
    let any = !bats.is_empty();
    let own = state(b).expect("it listens");
    own.bats = bats;
    let buff = own.rules.protection.clone();
    for which in [BLKSNK, HLYSTP] {
        let Some(id) = boss(b, which) else { continue };
        let has = b.enabled_buffs(id, &buff.key, crate::engine::By::Anyone);
        if (has.count() > 0) == any {
            continue;
        }
        if any {
            grant(b, id, &buff);
        } else {
            b.remove_one_buff(id, &buff.key, false);
        }
    }
}

/// Where a projectile that burns a line starts, and whether both bosses have been there.
pub(in crate::parts) struct Fire {
    pub source: Id,
    pub last_phase: bool,
}
impl B {
    /// None without the manager. TryGetBlksnk 28D3520.
    pub(in crate::parts) fn kingdom_fire(&self) -> Option<Option<Fire>> {
        let own = self.env(BOSSES)?.find::<State>()?;
        Some(own.bosses[BLKSNK].lock(self).map(|source| Fire {
            source,
            last_phase: own.last_phase,
        }))
    }
    /// PrepareFireballAbility 28D1ED4: the one ability of the environment changes its owner with every shot.
    pub(in crate::parts) fn kingdom_ability(&mut self, owner: Id) -> Option<AbilityRef> {
        let own = state(self)?;
        let (made, rules) = (own.ability.clone(), own.rules.clone());
        let ability = made.unwrap_or_else(|| {
            let specs = std::slice::from_ref(&rules.ability);
            let made = self.make_abilities(owner, specs).remove(0);
            state(self).expect("it is there").ability = Some(made.clone());
            made
        });
        let mut board = Blackboard::default();
        // 28D1020
        board.put("projectile_range", BlackboardValue::Number(0.2));
        let data = Assignment {
            family: Family::Attack,
            signal: None,
            board: Arc::new(board),
            range: RangeOptions {
                id: None,
                radius: 0.,
            },
        };
        self.give_ability(&ability, owner, &data);
        Some(ability)
    }
    /// TryGetFireballExplodeCol 28D200C
    pub(in crate::parts) fn explode_col(&self, from: i32, step: i32) -> Option<i32> {
        let own = self.env(BOSSES)?.find::<State>()?;
        let mut cols = own.cols.iter();
        let &(start, end) = cols.find(|&&(start, end)| (start..=end).contains(&from))?;
        Some(if step < 1 { start - 1 } else { end + 1 })
    }
    /// SetHandPermanentlyIgnited 28D4708. Turned off, the cards keep what they have. False without the manager.
    pub(in crate::parts) fn ignite_hand(&mut self, on: bool) -> bool {
        let Some(own) = state(self) else { return false };
        own.ignited = on.then(|| Fp::from_float(own.rules.refresh));
        if on {
            clear_hand(self);
            ignite_hand(self);
        }
        true
    }
    /// 28D38E4, and 28D3A6C if not `on`.
    pub(in crate::parts) fn register_kingdom(&mut self, a: &AbilityRef, on: bool) {
        let Some(own) = state(self) else { return };
        let at = own.kingdoms.iter().position(|other| other == a);
        match at {
            Some(at) if !on => drop(own.kingdoms.remove(at)),
            None if on => own.kingdoms.push(a.clone()),
            _ => {}
        }
    }
    /// CastKingdomZonesAtAnchors 28D3D6C: the anchors take turns, and none comes twice in one request.
    pub(in crate::parts) fn cast_kingdom(&mut self, a: &AbilityRef, count: i32, key: &str) {
        let key = key.to_ascii_lowercase();
        let find = |own: &mut State| own.anchors.iter().position(|group| group.key == key);
        let Some(group) = state(self).and_then(find) else {
            return;
        };
        let most = state(self).expect("it is there").anchors[group].tiles.len();
        for _ in 0..most.min(count.max(0) as usize) {
            let own = &mut state(self).expect("it is there").anchors[group];
            let at = own.tiles[own.next];
            own.next = (own.next + 1) % most;
            cast_zone(self, a, at);
        }
    }
    /// RemoveKingdomTiles 28D3B0C, and RemoveAllKingdomZones 28D3C8C without tiles. False without the manager.
    pub(in crate::parts) fn remove_kingdom(&mut self, tiles: Option<&[Grid]>) -> bool {
        let Some(own) = state(self) else { return false };
        for a in own.kingdoms.clone() {
            match tiles {
                Some(tiles) => remove_tiles(self, &a, tiles),
                None => remove_all(self, &a),
            }
        }
        true
    }
}
