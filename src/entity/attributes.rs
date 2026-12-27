use super::buff::{Buffs, Operation};
use super::flags::{Flags, Masks};
use crate::engine::Fp;
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// One row of appendix C.1 of P5_BATTLE_FRAMEWORK.md.
#[derive(Debug)]
pub(crate) struct AttributeRow {
    pub attribute: Attribute,
    /// Its name in AttributeType, which is also the entry of a board that has a value for it, in any case
    /// (2740418).
    pub name: &'static str,
    /// Its field in AttributesData.
    pub field: &'static str,
    /// Whether that field is an int.
    pub whole: bool,
    /// The AttributeMeta of the field.
    range: (Option<f32>, Option<f32>),
}

macro_rules! attributes {
    ($($(#[$doc:meta])* $number:literal $attribute:ident $name:literal $field:literal $whole:literal
       $min:expr, $max:expr;)+) => {
        /// AttributeType (cs 219211). Its numbers 9 to 12 are reserved.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Attribute {
            $($(#[$doc])* $attribute = $number,)+
        }

        /// By number, but for the reserved ones.
        pub(crate) static ATTRIBUTES: &[AttributeRow] = &[$(AttributeRow {
            attribute: Attribute::$attribute,
            name: $name,
            field: $field,
            whole: $whole,
            range: ($min, $max),
        },)+];
    };
}

attributes! {
    /// A change keeps the share of HP that the unit has. A unit dies if that rounds to no HP.
    0 MaxHp "max_hp" "maxHp" true Some(1.), None;
    1 Atk "atk" "atk" true Some(0.), None;
    2 Def "def" "def" true Some(0.), None;
    /// Magic resistance, 0 to 100.
    3 Res "magic_resistance" "magicResistance" false Some(0.), Some(100.);
    /// What an operator gives back a share of as it withdraws.
    4 Cost "cost" "cost" true Some(0.), None;
    /// How much volume of enemies an operator can block. If it falls below what the operator blocks, the
    /// last enemies go at once until the rest fits. None comes back before the operator next searches.
    /// It does nothing on an enemy.
    5 BlockCnt "block_cnt" "blockCnt" true Some(0.), None;
    6 MoveSpeed "move_speed" "moveSpeed" false Some(0.1), None;
    /// 100 is the normal speed. A change also rescales what is left of a cooldown.
    7 AttackSpeed "attack_speed" "attackSpeed" false Some(20.), None;
    /// Seconds per attack at speed 100. A change also rescales what is left of a cooldown.
    8 BaseAttackTime "base_attack_time" "baseAttackTime" false Some(0.), None;
    /// HP per second. A change keeps the time that has passed since the last point.
    13 HpRecovery "hp_recovery_per_sec" "hpRecoveryPerSec" false Some(0.), None;
    /// SP per second, before [`Self::SpRecoverRatio`]. A change keeps the time that has passed since the
    /// last point.
    14 SpRecovery "sp_recovery_per_sec" "spRecoveryPerSec" false Some(0.), None;
    15 RangeForwardExtend "ability_range_forward_extend" "abilityRangeForwardExtend" false
        None, None;
    16 MaxDeployCount "max_deploy_count" "maxDeployCount" true Some(0.), None;
    17 DefPenetrate "def_penetrate" "defPenetrate" false Some(0.), Some(1.);
    18 ResPenetrate "magic_resist_penetrate" "magicResistPenetrate" false
        Some(0.), Some(1.);
    /// The share of the maximum HP that is added to [`Self::HpRecovery`].
    19 HpRecoveryByMaxHp "hp_recovery_per_sec_by_max_hp_ratio" "hpRecoveryPerSecByMaxHpRatio" false
        Some(0.), Some(1.);
    /// The taunt level, -2 to 2. Whoever chooses by hatred prefers the higher whole level.
    20 TauntLevel "taunt_level" "tauntLevel" true Some(-2.), Some(2.);
    21 RespawnTime "respawn_time" "respawnTime" true Some(0.), None;
    22 MaxDeckStackCnt "max_deck_stack_cnt" "maxDeckStackCnt" true Some(0.), None;
    /// How much of the force of a push it withstands.
    23 MassLevel "mass_level" "massLevel" true None, None;
    /// What it adds to the force of its pushes.
    24 BaseForceLevel "base_force_level" "baseForceLevel" true None, None;
    25 DefPenetrateFixed "def_penetrate_fixed" "defPenetrateFixed" false Some(0.), None;
    /// What the time that a resistable buff has left is multiplied by.
    26 OneMinusStatusResistance "one_minus_status_resistance" "oneMinusStatusResistance" false
        Some(0.001), Some(1000.);
    27 ResPenetrateFixed "magic_resist_penetrate_fixed" "magicResistPenetrateFixed" false
        Some(0.), None;
    28 MaxEp "max_ep" "maxEp" true Some(0.), Some(1000.);
    /// How many points of each element come back in a second.
    29 EpRecovery "ep_recovery_per_sec" "epRecoveryPerSec" false Some(0.), None;
    /// What [`Self::SpRecovery`] is multiplied by.
    30 SpRecoverRatio "sp_recover_ratio" "spRecoverRatio" false Some(0.), None;
    31 EpDamageResistance "ep_damage_resistance" "epDamageResistance" false
        Some(0.), Some(100.);
    32 EpResistance "ep_resistance" "epResistance" false Some(0.), Some(100.);
    33 HitratePhysical "damage_hitrate_physical" "damageHitratePhysical" false
        Some(0.), Some(1.);
    34 HitrateMagical "damage_hitrate_magical" "damageHitrateMagical" false
        Some(0.), Some(1.);
    /// How fast the unit recovers from the break of an element, and the buffs of that pass.
    35 EpBreakRecoverSpeed "ep_break_recover_speed" "epBreakRecoverSpeed" false
        Some(0.), None;
    36 SlowDown "slow_down" "slowDown" false Some(0.), Some(1.);
    37 BlockRadiusScale "block_radius_scale" "blockRadiusScale" false Some(0.), None;
}

/// The lower and the upper end that a value is kept between.
pub(crate) type Range = (Option<Fp>, Option<Fp>);

/// The upper end counts before the lower one (FP.Clamp).
fn keep((min, max): Range, value: Fp) -> Fp {
    let value = max.map_or(value, |max| value.min(max));
    min.map_or(value, |min| value.max(min))
}

impl Attribute {
    pub(crate) fn row(self) -> &'static AttributeRow {
        let row = ATTRIBUTES.binary_search_by_key(&self, |row| row.attribute);
        &ATTRIBUTES[row.expect("the table has every attribute")]
    }
    fn range(self) -> Range {
        let (min, max) = self.row().range;
        (min.map(Fp::from_float), max.map(Fp::from_float))
    }
    /// `value` in the range of its data, as Attributes.Reset 26FC2E8 takes it.
    pub(crate) fn clamp(self, value: Fp) -> Fp {
        keep(self.range(), value)
    }
}

/// A number for each attribute, by that of its AttributeType.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Panel(pub [i64; Panel::LEN]);

impl Panel {
    pub const LEN: usize = 38;

    pub(crate) fn get(&self, attribute: Attribute) -> Fp {
        Fp::from_raw(self.0[attribute as usize])
    }
    pub(crate) fn set(&mut self, attribute: Attribute, value: Fp) {
        self.0[attribute as usize] = value.raw_value();
    }
    pub(crate) fn int(&self, attribute: Attribute) -> i32 {
        self.get(attribute).round().as_int()
    }
}

/// What one modifier adds to one attribute (274015C). The scaler is a factor already.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Terms {
    pub addition: Fp,
    pub multiplier: Fp,
    pub final_addition: Fp,
    pub final_scaler: Fp,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AttributeSnapshot([Fp; 9]);

impl AttributeSnapshot {
    const FIELDS: [Attribute; 9] = [
        Attribute::MaxHp,
        Attribute::Atk,
        Attribute::Def,
        Attribute::Res,
        Attribute::Cost,
        Attribute::BlockCnt,
        Attribute::AttackSpeed,
        Attribute::BaseAttackTime,
        Attribute::RespawnTime,
    ];
    pub fn get(&self, attr: Attribute) -> Option<Fp> {
        Self::FIELDS
            .iter()
            .position(|&a| a == attr)
            .map(|i| self.0[i])
    }
}

impl Terms {
    pub fn of(&mut self, operation: Operation) -> &mut Fp {
        match operation {
            Operation::Addition => &mut self.addition,
            Operation::Multiplier => &mut self.multiplier,
            Operation::FinalAddition => &mut self.final_addition,
            Operation::FinalScaler => &mut self.final_scaler,
        }
    }
}

impl Default for Terms {
    fn default() -> Self {
        let zero = Fp::from(0);
        Self {
            addition: zero,
            multiplier: zero,
            final_addition: zero,
            final_scaler: Fp::from(1),
        }
    }
}

/// The buffs that modify one attribute, which has a HashSet of them (cs 219337), by their places in it.
#[derive(Clone, Default)]
struct Modifying {
    places: Vec<Option<u32>>,
    /// The empty places, the one that was freed last at the end.
    free: Vec<usize>,
}

impl Modifying {
    /// 6EE5338-6EE53E8.
    fn add(&mut self, uid: u32) {
        if self.places.contains(&Some(uid)) {
            return;
        }
        match self.free.pop() {
            Some(place) => self.places[place] = Some(uid),
            None => self.places.push(Some(uid)),
        }
    }
    /// 6EE2C7C-CB0: without its last buff it forgets the free places.
    fn remove(&mut self, uid: u32) {
        let Some(place) = self.places.iter().position(|&own| own == Some(uid)) else {
            return;
        };
        self.places[place] = None;
        self.free.push(place);
        if self.free.len() == self.places.len() {
            *self = Self::default();
        }
    }
}

/// Attributes (cs 219327): what a unit has of each attribute and flag, and who modifies it.
#[derive(Clone)]
pub(crate) struct Attributes {
    /// m_rawData.
    pub raw: Panel,
    /// m_cachedData of those that m_dirtyMask has.
    last: Panel,
    /// m_cachedData of the others. One that is dirty has none, until someone reads it.
    now: [OnceLock<Fp>; Panel::LEN],
    /// m_overrideDataRange.
    ranges: BTreeMap<Attribute, Range>,
    /// m_attributeModifiers.
    modifying: BTreeMap<Attribute, Modifying>,
    pub flags: Flags,
}

impl Attributes {
    /// Attributes.Reset 26FC2E8 with data that are in their ranges.
    pub fn new(raw: Panel) -> Self {
        Self {
            flags: Flags::new(&Masks::default()),
            raw,
            last: raw,
            now: raw.0.map(|value| OnceLock::from(Fp::from_raw(value))),
            ranges: BTreeMap::new(),
            modifying: BTreeMap::new(),
        }
    }
    /// Attributes.GetValue 26F537C. One that is dirty asks each of the `buffs` of the unit now.
    pub fn get(&self, attribute: Attribute, buffs: &Buffs) -> Fp {
        *self.now[attribute as usize].get_or_init(|| self.calculate(attribute, buffs))
    }
    pub fn take_snapshot(&self, buffs: &Buffs) -> AttributeSnapshot {
        AttributeSnapshot(AttributeSnapshot::FIELDS.map(|attribute| {
            let value = self.get(attribute, buffs);
            match attribute {
                Attribute::Cost | Attribute::BlockCnt | Attribute::RespawnTime => value.round(),
                _ => value,
            }
        }))
    }
    /// The value that was read last, whether it is dirty or not.
    pub fn cached(&self, attribute: Attribute) -> Fp {
        let now = self.now[attribute as usize].get();
        now.copied().unwrap_or_else(|| self.last.get(attribute))
    }
    /// Sets the bit of `attribute` in m_dirtyMask. Whoever does so has to tell the unit.
    pub fn mark(&mut self, attribute: Attribute) {
        if let Some(value) = self.now[attribute as usize].take() {
            self.last.set(attribute, value);
        }
    }
    /// The buff `uid` modifies `attribute` from now on.
    pub fn add(&mut self, attribute: Attribute, uid: u32) {
        self.modifying.entry(attribute).or_default().add(uid);
    }
    pub fn remove(&mut self, attribute: Attribute, uid: u32) {
        self.modifying.entry(attribute).or_default().remove(uid);
    }
    /// OverrideDataRange 26FCC70: the end that is not given is that of the data, whatever has replaced it
    /// before. ClearDataRangeOverride 26FCE20 gives neither.
    pub fn set_range(&mut self, attribute: Attribute, (min, max): Range) {
        if min.is_none() && max.is_none() {
            self.ranges.remove(&attribute);
        } else {
            let (own_min, own_max) = attribute.range();
            let range = (min.or(own_min), max.or(own_max));
            self.ranges.insert(attribute, range);
        }
    }
    /// _CalculateAttributeValue 26FFE48. The set enumerates its places in ascending order (8DB4E54-EB8),
    /// which shows where scalers are multiplied and truncated.
    fn calculate(&self, attribute: Attribute, buffs: &Buffs) -> Fp {
        let places = self.modifying.get(&attribute).into_iter();
        let modifying = places.flat_map(|own| own.places.iter().flatten());
        let value = modified(
            self.raw.get(attribute),
            modifying.filter_map(|&uid| buffs.terms(uid, attribute)),
        );
        let range = self.ranges.get(&attribute).copied();
        keep(range.unwrap_or_else(|| attribute.range()), value)
    }
}

fn modified<'a>(raw: Fp, modifiers: impl Iterator<Item = &'a Terms>) -> Fp {
    let (zero, one) = (Fp::from(0), Fp::from(1));
    let (mut addition, mut multiplier, mut last, mut scale) = (zero, one, zero, one);
    for terms in modifiers {
        addition = addition + terms.addition;
        multiplier = multiplier + terms.multiplier;
        last = last + terms.final_addition;
        scale = scale * terms.final_scaler;
    }
    ((raw + addition) * multiplier.max(zero) + last) * scale
}

impl Panel {
    /// DeckBuffContainer 2795910, CheckAffectInDeckAndDummy 2797524: no unit or buff instance.
    pub(crate) fn with_grants(mut self, grants: &[super::card::Grant]) -> Self {
        use super::OverrideType;
        // 27957DC, 2797BCC: a wrapper reads the first entry per attribute from its own board,
        // even for a modifier whose ordinary Buff would use a literal or fetch from the source.
        struct Wrapper<'a> {
            key: &'a str,
            priority: i32,
            count: i32,
            cap: i32,
            values: BTreeMap<Attribute, (Operation, Fp)>,
        }
        let mut active: Vec<Wrapper<'_>> = Vec::new();
        for g in grants
            .iter()
            .filter(|g| g.given.data.template.as_deref() == Some("empty"))
        {
            let data = &g.given.data;
            let mut board = (*g.given.board).clone();
            board.assign(&data.board);
            let mut values = BTreeMap::new();
            let mut sum = Fp::default();
            for change in &data.changes {
                let a = change.attribute;
                let value = Fp::from_float(board.number(a.row().name).unwrap_or_default());
                sum = sum + value;
                values.entry(a).or_insert((change.operation, value));
            }
            // 2798014 sums the named attributes including scalers, unless priorityBBKeys wins.
            let priority = if data.priority.is_none() && data.priority_keys.is_empty() {
                (sum * Fp::from(1000)).round().as_int()
            } else {
                data.priority(&board, &BTreeMap::new())
            };
            let key = if g.key.is_empty() { &data.key } else { &g.key };
            let kind = data.limits.kind;
            if kind != OverrideType::Unique {
                if let Some(old) = active.iter_mut().find(|old| old.key == key) {
                    if kind == OverrideType::Stack {
                        old.count = (old.count + 1).min(old.cap);
                    } else if priority > old.priority {
                        old.priority = priority;
                        old.values = values;
                    }
                    continue;
                }
            }
            active.push(Wrapper {
                key,
                priority,
                count: 1,
                cap: board.int("max_stack_cnt").unwrap_or(1),
                values,
            });
        }
        if !active.is_empty() {
            for row in ATTRIBUTES {
                let a = row.attribute;
                let values: Vec<_> = active
                    .iter()
                    .filter_map(|w| {
                        let &(op, value) = w.values.get(&a)?;
                        let mut t = Terms::default();
                        *t.of(op) = value * Fp::from(w.count);
                        Some(t)
                    })
                    .collect();
                if !values.is_empty() {
                    self.set(a, a.clamp(modified(self.get(a), values.iter())));
                }
            }
        }
        self
    }
}

/// Unit.attackTime 2735CE4 of what `get` gives.
pub(crate) fn attack_time(get: impl Fn(Attribute) -> Fp) -> Fp {
    let speed = get(Attribute::AttackSpeed).clamp(Fp::from(10), Fp::from(600));
    get(Attribute::BaseAttackTime) / (speed / Fp::from(100))
}

/// How long a point of HP takes, by Entity.sumUpHpRecoveryPerSec 27B0EA0.
pub(crate) fn hp_period(get: impl Fn(Attribute) -> Fp) -> Fp {
    let share = get(Attribute::MaxHp) * get(Attribute::HpRecoveryByMaxHp);
    period(get(Attribute::HpRecovery) + share)
}

/// How long one SP takes (27B1114-58).
pub(crate) fn sp_period(get: impl Fn(Attribute) -> Fp) -> Fp {
    period(get(Attribute::SpRecovery) * get(Attribute::SpRecoverRatio))
}

/// How long one point of each element takes (27BD05C, 27B1218).
pub(crate) fn ep_period(get: impl Fn(Attribute) -> Fp) -> Fp {
    period(get(Attribute::EpRecovery))
}

/// How long one point takes at this `rate`. Without a positive one no timer accepts it (27BCFC0-D028,
/// 27B0FA0).
fn period(rate: Fp) -> Fp {
    if rate.above(Fp::from(0)) {
        Fp::from(1) / rate
    } else {
        Fp::from(-1)
    }
}

/// Appendix C.1 of P5_BATTLE_FRAMEWORK.md is the source of every column but the last.
#[test]
fn the_table_is_that_of_the_document() {
    let document = include_str!("../../P5_BATTLE_FRAMEWORK.md");
    let (_, table) = document.split_once("## C.1 属性和取值范围").unwrap();
    let (table, _) = table.split_once("## C.2").unwrap();
    let mut rows = ATTRIBUTES.iter();
    let mut reserved = Vec::new();
    for line in table.lines().filter(|line| line.starts_with("| ")) {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let Ok(number) = cells[1].parse::<usize>() else {
            continue;
        };
        if cells[3] == "—" {
            reserved.push(number);
            continue;
        }
        let row = rows.next().unwrap();
        assert_eq!(row.attribute as usize, number, "{line}");
        assert_eq!(row.attribute.row().attribute, row.attribute);
        assert_eq!(row.name.to_uppercase(), cells[2]);
        assert_eq!(format!("`{}`", row.field), cells[3]);
        assert_eq!(row.whole, cells[4] == "int", "{line}");
        let range = (cells[5].parse().ok(), cells[6].parse().ok());
        assert_eq!(row.range, range, "{line}");
    }
    assert_eq!((rows.count(), reserved), (0, vec![9, 10, 11, 12]));
}
