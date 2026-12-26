//! AbnormalFlag and AbnormalCombo: the states that a unit is in, and what keeps them away (chapter 12 and
//! appendix C.2 of P5_BATTLE_FRAMEWORK.md).
use crate::read::Rule;
use std::collections::BTreeSet;

/// The rule that data break if they need what comes with this task.
macro_rules! waits {
    ($topic:ident $task:literal) => {
        Some(Rule::$topic(concat!(
            "require another flag, as nothing reads this one before ",
            $task
        )))
    };
}

macro_rules! flags {
    ($($(#[$doc:meta])* $number:literal $flag:ident $name:literal $missing:expr;)+) => {
        /// AbnormalFlag (cs 20923): a state that a unit is in while any of its buffs has the flag, and it is
        /// not immune to that, or while it is in a combination that brings it.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum Flag {
            $($(#[$doc])* $flag = $number,)+
        }

        /// By number.
        pub(crate) static FLAGS: [FlagRow; COUNT] = [$(FlagRow {
            flag: Flag::$flag,
            name: $name,
            missing: $missing,
        },)+];
    };
}

const COUNT: usize = 46;

/// One row of appendix C.2.
#[derive(Debug)]
pub(crate) struct FlagRow {
    pub flag: Flag,
    /// Its name in AbnormalFlag.
    pub name: &'static str,
    /// Why no buff can have it yet: whatever reads it comes with a later task of P5_BATTLE_FRAMEWORK.md.
    /// Immunities and antis only count, so none of them waits.
    pub missing: Option<Rule>,
}

flags! {
    /// It is read in three places:
    /// - The state poll of the unit's update ends its cast and enters STUN. A unit in BORN is not
    ///   polled: an enemy goes to MOVE first and is stunned one tick later, an operator goes from
    ///   BORN straight to STUN. The first poll without the flag only returns to MOVE or IDLE;
    ///   moving and attacking start with the next one.
    /// - Blocking, later in an operator's update, asks for the flag and not the state. With it the
    ///   operator releases every enemy it holds and blocks none; the update that finds it gone can
    ///   block again. A stunned enemy stays blocked and can be blocked.
    /// - The end of a cast, mostly in `Phase::CoroutineSimulateTick`, does not start another one
    ///   with the flag. A flag that comes after the state poll leaves the hit of that tick alone.
    0 Stunned "STUNNED" None;
    /// An operator with it gets no SP by time, by its attacks or by damage that it takes
    /// (27C684C, 27C6484). The time that has passed towards the next point stays, and what a cast
    /// without a target gives back comes all the same (27C270C).
    1 SpRecoverStopped "SP_RECOVER_STOPPED" None;
    /// No search of another side selects it (2B2565C), nor does one of its own that only makes an exception for
    /// something else.
    2 TargetFree "TARGET_FREE" None;
    /// An enemy with it is not blocked. The first update that finds it blocked releases it, after
    /// its state and the end of its buffs; it stops where it is and moves on once its cast has
    /// ended. An operator with it releases every enemy it holds and blocks none, as with
    /// [`Self::Stunned`].
    3 BlockFree "BLOCK_FREE" None;
    4 Hidden "HIDDEN" None;
    /// No search selects it, neither for an attack nor for a heal of its own side, not even an
    /// operator that holds it. Whoever has it as a target already goes on: a cast takes effect, and
    /// a held enemy keeps striking its blocker. All damage is then cancelled, while a heal counts.
    5 Invincible "INVINCIBLE" None;
    /// Whatever sets its HP leaves at least 1: a hit, a point of recovery or a change of the
    /// maximum. The flag itself sets nothing, so less than 1 stays until then. A hit still counts and
    /// is not cancelled. The flag comes before the modifiers of its own buff and goes before them.
    6 Undeadable "UNDEADABLE" None;
    /// Heals leave it alone: none selects it, and one that reaches it all the same is cancelled. Its
    /// own HP recovery goes on.
    7 HealFree "HEAL_FREE" None;
    8 UnbalanceImmune "UNBALANCE_IMMUNE" waits!(Enemies "T12");
    /// As [`Self::TargetFree`] (27B529C).
    9 Invisible "INVISIBLE" None;
    /// Native has no use for it either.
    10 UnusedPlaceholder1 "UNUSED_PLACEHOLDER_1" None;
    /// As [`Self::ForceDisarmed`], but not while it is [`Self::Invincible`] (27B1714).
    11 Disarmed "DISARMED" None;
    12 Silenced "SILENCED" waits!(Skills "T10");
    13 Unmovable "UNMOVABLE" waits!(Enemies "T12");
    /// Native has no use for it either.
    14 UnusedPlaceholder2 "UNUSED_PLACEHOLDER_2" None;
    /// No search of its own side selects it (2B2573C), and no aura enters it: one that meets it so stays
    /// away also when the flag has gone. An aura that has entered before stays.
    15 AllyTargetFree "ALLY_TARGET_FREE" None;
    /// As [`Self::Stunned`], with the state FROZEN, in which nothing of the unit moves. An operator with it
    /// keeps the enemies that it holds and can block more.
    16 Frozen "FROZEN" None;
    17 Camouflage "CAMOUFLAGE" None;
    /// It starts no attack and no heal of its own (27B167C), while a skill can be used. An operator that
    /// attacks stops in its next update, which cuts the cast (2B738C8, 100-p57-k #87732-87736); the cast
    /// of an enemy goes on.
    18 ForceDisarmed "FORCE_DISARMED" None;
    /// It counts as [`Self::Stunned`] wherever that is read (27B1394), with an immunity of its own.
    19 StunnedNoAmplifyDamage "STUNNED_NO_AMPLIFY_DAMAGE" None;
    20 DisableCombat "DISABLE_COMBAT" waits!(Abilities "T8");
    21 ElementFreeAll "ELEMENT_FREE_ALL" None;
    22 UnmovablePrivate "UNMOVABLE_PRIVATE" waits!(Enemies "T12");
    /// It does nothing by itself: the data slow the unit down with an attribute.
    23 Cold "COLD" None;
    24 SkillNotActivatable "SKILL_NOT_ACTIVATABLE" waits!(Skills "T10");
    25 Levitate "LEVITATE" waits!(Enemies "T12");
    26 Durance "DURANCE" waits!(Cards "T11");
    27 NotWithdrawable "NOT_WITHDRAWABLE" waits!(Cards "T11");
    28 OutOfGround "OUT_OF_GROUND" None;
    /// No modifier changes its SP but one that is forced (27C27A8), so a skill can not be paid for. What
    /// comes by itself, from attacks or from hits, is none.
    29 SpModifyStopped "SP_MODIFY_STOPPED" None;
    /// It takes no buff that a status resistance shortens (274E274).
    30 AntiStatusResistable "ANTI_STATUS_RESISTABLE" None;
    31 DisarmedCombat "DISARMED_COMBAT" waits!(Enemies "T12");
    /// As [`Self::TargetFree`] (27B52E0).
    32 TowerTargetFree "TOWER_TARGET_FREE" None;
    33 Feared "FEARED" waits!(Enemies "T12");
    34 SkillActivableInAbnormal "SKILL_ACTIVABLE_IN_ABNORMAL" waits!(Skills "T10");
    /// As [`Self::TargetFree`], but only for a unit that moves in the other way (27B55F0).
    35 MotionTargetFree "MOTION_TARGET_FREE" None;
    36 ForceLevitate "FORCE_LEVITATE" waits!(Enemies "T12");
    /// No unit with [`Self::DefenseBuffAddIfCancelableBuff`] takes a buff from it (274D5BC).
    37 BuffAddCanBeCanceledIfDefense "BUFF_ADD_CAN_BE_CANCELED_IF_DEFENSE" None;
    38 DefenseBuffAddIfCancelableBuff "DEFENSE_BUFF_ADD_IF_CANCELABLE_BUFF" None;
    39 Palsy "PALSY" waits!(Enemies "T12");
    40 Palsying "PALSYING" waits!(Enemies "T12");
    41 Attracted "ATTRACTED" waits!(Enemies "T12");
    42 FearedPrivate "FEARED_PRIVATE" waits!(Enemies "T12");
    /// An operator with it sleeps: the state DOZE comes before STUN and FROZEN, blocks no one and is
    /// [`Self::Invincible`]. An enemy has no such state. It only uses no ability (27B12D8).
    43 Doze "DOZE" None;
    44 Teleported "TELEPORTED" waits!(Enemies "T12");
    45 GroundBound "GROUND_BOUND" waits!(Enemies "T12");
}

impl Flag {
    pub(crate) const fn bit(self) -> u64 {
        1 << self as u64
    }
}

/// AbnormalCombo (cs 20903), by number, with ABNORMAL_COMBO_TO_FLAG_MASK (2701774): states that bring several
/// flags, whatever the unit is immune to of those.
pub(crate) static COMBOS: [(&str, u64); 4] = [
    ("SLEEPING", STUNS | HIDES),
    ("SHELTERING", Flag::ForceDisarmed.bit() | HIDES),
    ("ISOLATE", STUNS | HIDES),
    ("NIGHTMARE", STUNS),
];
const STUNS: u64 = Flag::StunnedNoAmplifyDamage.bit();
const SLEEPING: u64 = 1;
const ISOLATE: u64 = 1 << 2;
const HIDES: u64 = Flag::BlockFree.bit() | Flag::Invincible.bit();

/// The five masks of an IAttributesModifier (cs 219357): one bit for each flag or combination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Masks {
    pub flags: u64,
    pub immunes: u64,
    pub antis: u64,
    pub combos: u64,
    pub combo_immunes: u64,
}

impl Masks {
    const NONE: Self = Self {
        flags: 0,
        immunes: 0,
        antis: 0,
        combos: 0,
        combo_immunes: 0,
    };
    const fn against(flag: Flag) -> Self {
        Self {
            immunes: flag.bit(),
            ..Self::NONE
        }
    }
    const fn against_combo(combo: u64) -> Self {
        Self {
            combo_immunes: combo,
            ..Self::NONE
        }
    }
    pub fn has(&self, flag: Flag) -> bool {
        self.flags & flag.bit() != 0
    }
}

/// What a check takes a unit to be immune to, beside what it is: `_abnormalFlag` and `_abnormalCombo` of a
/// selector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Spared {
    pub flag: Option<Flag>,
    /// One bit for each combination.
    pub combos: u64,
}

impl Spared {
    pub const NONE: Self = Self {
        flag: None,
        combos: 0,
    };
    pub const SLEEP: Self = Self {
        flag: None,
        combos: SLEEPING,
    };
}

/// The fields of AttributesData that make a unit immune for good (cs 219632-219655).
pub(crate) const IMMUNITIES: [(&str, Masks); 12] = [
    ("stunImmune", Masks::against(Flag::Stunned)),
    ("silenceImmune", Masks::against(Flag::Silenced)),
    ("sleepImmune", Masks::against_combo(SLEEPING)),
    ("frozenImmune", Masks::against(Flag::Frozen)),
    ("levitateImmune", Masks::against(Flag::Levitate)),
    ("disarmedCombatImmune", Masks::against(Flag::DisarmedCombat)),
    ("fearedImmune", Masks::against(Flag::Feared)),
    ("palsyImmune", Masks::against(Flag::Palsy)),
    ("attractImmune", Masks::against(Flag::Attracted)),
    ("teleportImmune", Masks::against(Flag::Teleported)),
    ("groundBoundImmune", Masks::against(Flag::GroundBound)),
    ("isolateImmune", Masks::against_combo(ISOLATE)),
];

/// The flags of a mask, in ascending order.
pub(crate) fn flags_in(mask: u64) -> impl Iterator<Item = Flag> {
    let rows = FLAGS.iter().map(|row| row.flag);
    rows.filter(move |flag| mask & flag.bit() != 0)
}

/// How many modifiers there are for each flag or combination.
#[derive(Clone)]
struct Counts<const N: usize>([i16; N]);

impl<const N: usize> Counts<N> {
    fn add(&mut self, mask: u64, by: i16) {
        let counts = self.0.iter_mut().enumerate();
        for (_, count) in counts.filter(|(number, _)| mask & (1 << number) != 0) {
            *count += by;
        }
    }
    fn any(&self, mask: u64) -> bool {
        let mut counts = self.0.iter().enumerate();
        counts.any(|(number, &count)| mask & (1 << number) != 0 && count > 0)
    }
}

/// An IAttributesModifier that has flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Provider {
    /// By its UID.
    Buff(u32),
    /// BasicSkill.registeredAsModifier: the skill of the operator.
    Skill,
    /// The state that it is in, if that has an abnormalFlagMask.
    State,
    /// EPController, as the unit recovers from the break of an element.
    EpBreak,
}

/// The part of Attributes (cs 219327) that is about flags and combinations.
#[derive(Clone)]
pub(crate) struct Flags {
    /// m_abnormalFlagModifiers. A HashSet, but nothing depends on its order.
    members: BTreeSet<Provider>,
    flags: Counts<COUNT>,
    immunes: Counts<COUNT>,
    antis: Counts<COUNT>,
    combos: Counts<{ COMBOS.len() }>,
    combo_immunes: Counts<{ COMBOS.len() }>,
    /// m_nextAbnormalPresentSeq.
    present: u32,
    /// m_levitatePresentSeq and m_groundBoundPresentSeq: when each has begun to hold, or zero.
    levitate: u32,
    ground_bound: u32,
}

impl Flags {
    /// Attributes.Reset 26FC2E8 with what the data keep away.
    pub fn new(own: &Masks) -> Self {
        let mut new = Self {
            members: BTreeSet::new(),
            flags: Counts([0; COUNT]),
            immunes: Counts([0; COUNT]),
            antis: Counts([0; COUNT]),
            combos: Counts([0; COMBOS.len()]),
            combo_immunes: Counts([0; COMBOS.len()]),
            present: 0,
            levitate: 0,
            ground_bound: 0,
        };
        new.count(own, 1);
        new
    }
    pub fn holds(&self, by: Provider) -> bool {
        self.members.contains(&by)
    }
    /// The first part of AddModifier 26FD140 for `by`, which counts once.
    pub fn add(&mut self, by: Provider, own: &Masks) {
        if self.members.insert(by) {
            self.count(own, 1);
        }
    }
    /// That of RemoveModifier 26FEAF8.
    pub fn remove(&mut self, by: Provider, own: &Masks) {
        if self.members.remove(&by) {
            self.count(own, -1);
        }
    }
    fn count(&mut self, own: &Masks, by: i16) {
        self.flags.add(own.flags, by);
        self.immunes.add(own.immunes, by);
        self.antis.add(own.antis, by);
        self.combos.add(own.combos, by);
        self.combo_immunes.add(own.combo_immunes, by);
    }
    /// GetAbnormalFlag 2700480: an immunity to a flag does not hide one that a combination brings.
    pub fn has(&self, flag: Flag) -> bool {
        self.has_beside(flag, Spared::NONE)
    }
    /// GetAbnormalFlagWithImmune 2700D20: it must hold without the flag, and again without the combinations.
    pub fn has_beside(&self, flag: Flag, spared: Spared) -> bool {
        let own = flag.bit();
        let combos = |spared: u64| {
            let mut combos = COMBOS.iter().enumerate();
            combos.any(|(number, (_, brings))| {
                let combo = 1 << number;
                brings & own != 0
                    && spared & combo == 0
                    && self.combos.any(combo)
                    && !self.combo_immunes.any(combo)
            })
        };
        let alone = self.flags.any(own) && !self.immunes.any(own);
        (alone && spared.flag != Some(flag) || combos(0)) && (alone || combos(spared.combos))
    }
    /// GetAbnormalImmune.
    pub fn immune(&self, flag: Flag) -> bool {
        self.immunes.any(flag.bit())
    }
    /// GetAbnormalAnti 2700760 for any of these flags.
    pub fn wards_off(&self, flags: u64) -> bool {
        self.antis.any(flags)
    }
    /// _UpdateAbnormalPresentSeq 27C3E2C: whatever begins to hold is behind the other. More of the same
    /// leaves it where it is.
    pub fn rank(&mut self, flag: Flag) {
        let holds = self.has(flag);
        let own = match flag {
            Flag::Levitate => &mut self.levitate,
            Flag::GroundBound => &mut self.ground_bound,
            _ => return,
        };
        if !holds {
            *own = 0;
        } else if *own == 0 {
            self.present += 1;
            *own = self.present;
        }
    }
    /// Entity.isActuallyLevitate 27AFF34: of the two only the one that has come last has an effect.
    pub fn levitates(&self) -> bool {
        let last = !self.has(Flag::GroundBound) || self.levitate > self.ground_bound;
        self.has(Flag::Levitate) && last
    }
    /// Entity.isActuallyGroundBound 27AFE8C.
    pub fn is_ground_bound(&self) -> bool {
        let last = !self.has(Flag::Levitate) || self.ground_bound > self.levitate;
        self.has(Flag::GroundBound) && last
    }
}

/// Appendix C.2 of P5_BATTLE_FRAMEWORK.md is the source of the numbers and the names.
#[test]
fn the_tables_are_those_of_the_document() {
    let document = include_str!("../../P5_BATTLE_FRAMEWORK.md");
    let (_, table) = document.split_once("## C.2 异常标志").unwrap();
    let (table, _) = table.split_once("## C.3").unwrap();
    let mut rows = FLAGS.iter().enumerate();
    for line in table.lines().filter(|line| line.starts_with("| ")) {
        let cells: Vec<_> = line.split('|').map(str::trim).collect();
        let Ok(number) = cells[1].parse::<usize>() else {
            continue;
        };
        let (at, row) = rows.next().unwrap();
        assert_eq!((at, row.flag as usize), (number, number), "{line}");
        assert_eq!(row.name, cells[2]);
    }
    assert!(rows.next().is_none());
    for (number, (name, _)) in COMBOS.iter().enumerate() {
        assert!(table.contains(&format!("{name} {number}")));
    }
    for (field, masks) in IMMUNITIES {
        let flag = flags_in(masks.immunes).map(|flag| FLAGS[flag as usize].name);
        let combos = COMBOS.iter().enumerate();
        let combos = combos.filter(|(number, _)| masks.combo_immunes & (1 << number) != 0);
        let combos = combos.map(|(_, (name, _))| format!("组合 {name}"));
        let own: Vec<_> = flag.map(str::to_owned).chain(combos).collect();
        let entry = format!("`{field}`（{}）", own.join(""));
        assert!(document.contains(&entry), "{entry}");
    }
    let brings = COMBOS.map(|(_, brings)| brings);
    assert_eq!(brings, [0x80028, 0x40028, 0x80028, 0x80000]);
}
