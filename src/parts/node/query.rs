//! Nodes that query units and buffs, and those that write what they find.
use super::{BUFF_KEY, BuffKey, Site, one_of, optional_key, target};
use crate::engine::action::{ALL, ActionNode, BUFF, BoardRef, NodeRef, SourceType};
use crate::engine::context::{ActionTargetType, Snapshot};
use crate::engine::{BattleController, BlackboardValue, BuffId, By, Fp, ability::Channel};
use crate::parts::target::Comparison;
use crate::read::Rule::{Data, Projectiles};
use crate::read::{Fields, Object, Result, Unused};

#[derive(Debug)]
enum Root {
    Characters {
        keys: Vec<String>,
        all: bool,
    },
    Other {
        enemies: Vec<String>,
        tiles: Vec<String>,
        top: bool,
    },
}

#[derive(Debug)]
struct OnRoot(ActionTargetType, Root);

pub(in crate::parts) fn root(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let who = target(o, "_targetType")?;
    let test = if o.bool("_hasCharacter")? {
        o.ignore(
            Unused::Native,
            &[
                "_hasCertainEnemy",
                "_enemyKeys",
                "_checkTileKey",
                "_tileKeys",
                "_checkTargetTopBuiltInTile",
            ],
        );
        Root::Characters {
            keys: o.words("_characterKeys")?,
            all: o.bool("_checkAllCharactersOnTile")?,
        }
    } else {
        o.ignore(
            Unused::Native,
            &["_characterKeys", "_checkAllCharactersOnTile"],
        );
        let mut keys = |check, name| {
            if o.bool(check)? {
                let list = o.words(name)?;
                if list.is_empty() {
                    return Err(o.reject(name, Data("require keys for the enabled tile check")));
                }
                Ok(list)
            } else {
                o.ignore(Unused::Native, &[name]);
                Ok(Vec::new())
            }
        };
        Root::Other {
            enemies: keys("_hasCertainEnemy", "_enemyKeys")?,
            tiles: keys("_checkTileKey", "_tileKeys")?,
            top: o.bool("_checkTargetTopBuiltInTile")?,
        }
    };
    Ok(Box::new(OnRoot(who, test)))
}

impl ActionNode for OnRoot {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32F8B2C / 29897F0: GetCharacter takes the first valid slot. No alive check.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.0) else {
            return false;
        };
        let Some(at) = b.root_tile(id) else {
            return false;
        };
        match &self.1 {
            Root::Characters { keys, all } => {
                let matches = |c| keys.is_empty() || keys.iter().any(|k| k == b.unit_key(c));
                if *all {
                    b.occupants(at).any(matches)
                } else {
                    b.bottom(at).is_some_and(matches)
                }
            }
            Root::Other {
                enemies,
                tiles,
                top,
            } => {
                !enemies.is_empty()
                    && b.enemies_on(at)
                        .iter()
                        .any(|&e| enemies.iter().any(|k| k == b.unit_key(e)))
                    || tiles.iter().any(|k| k == &*b.tile(at).key)
                    || *top && b.bottom(at) == Some(id)
            }
        }
    }
}

#[derive(Debug)]
enum Area {
    Circle(f32),
    Attack,
    Tiles(String),
}

#[derive(Debug)]
struct InRange {
    source: ActionTargetType,
    area: Area,
    exclude_source: bool,
    check_id: bool,
    included: Vec<String>,
    excluded: Vec<String>,
    compare: Option<(Comparison, String)>,
    output: Option<String>,
}

pub(in crate::parts) fn in_range(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let area = if o.bool("_checkRadius")? {
        o.ignore(Unused::Native, &["_useAttackRange", "_rangeId"]);
        Area::Circle(o.float("_rangeRadius")?)
    } else {
        o.ignore(Unused::Native, &["_rangeRadius"]);
        if o.bool("_useAttackRange")? {
            o.ignore(Unused::Native, &["_rangeId"]);
            Area::Attack
        } else {
            Area::Tiles(o.word("_rangeId")?.unwrap_or_default())
        }
    };
    let compare = if o.bool("_needCheckCount")? {
        Some((
            Comparison::read(o, "_condType")?,
            o.word("_countKey")?.unwrap_or_default(),
        ))
    } else {
        o.ignore(Unused::Native, &["_condType", "_countKey"]);
        None
    };
    let output = if o.bool("_assignToBB")? {
        o.word("_assignBBKey")?
    } else {
        o.ignore(Unused::Native, &["_assignBBKey"]);
        None
    };
    Ok(Box::new(InRange {
        source: target(o, "_soureceType")?,
        area,
        compare,
        output,
        exclude_source: o.bool("_excludeSource")?,
        check_id: o.bool("_checkId")?,
        included: o.words("_includedBuffIds")?,
        excluded: o.words("_excludedBuffIds")?,
    }))
}

impl ActionNode for InRange {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 32E8B5C: the enemy table, without selector visibility, side or motion filters.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(source) = b.action_target(s, self.source) else {
            return false;
        };
        let bb = b.board(board);
        let threshold = self
            .compare
            .as_ref()
            .map(|(cmp, key)| (cmp, b.fp(board, key, 0.)));
        let enemy = bb.text("enemy_key").unwrap_or_default();
        let [x, y, _] = b.root_position(source);
        let (radius, tiles) = match &self.area {
            Area::Circle(r) => (Some(b.fp(board, "range_radius", *r)), Vec::new()),
            mode => {
                let key = match mode {
                    Area::Tiles(k) => bb.text("range_id").unwrap_or(k),
                    _ => {
                        let Some(attack) = b.channel(source, Channel::Attack) else {
                            return false;
                        };
                        b.ability(&attack).range.id.as_deref().unwrap_or_default()
                    }
                };
                let tiles = if b.game().unwrap().run.ranges.contains_key(key) {
                    b.footprint(key, b.grid(source), b.unit(source).direction)
                } else {
                    Vec::new()
                };
                (None, tiles)
            }
        };
        let mut count = 0;
        for &id in b.tables().of_type(true) {
            if self.exclude_source && id == source
                || self.check_id && b.unit_key(id) != enemy
                || !b.alive(id)
            {
                continue;
            }
            let has = |key: &String| b.enabled_buffs(id, key, By::Anyone).next().is_some();
            if !self.included.iter().all(has) || self.excluded.iter().any(has) {
                continue;
            }
            // MathUtil.CheckDistance 99EBEC8 / LitePhysicsUtil.CheckContainsPosition 2AABC50.
            let hit = if let Some(r) = radius {
                let (a, c) = b.enemy(id).map_position();
                Fp::from_float((a - x) * (a - x) + (c - y) * (c - y)) <= r * r
            } else {
                tiles.contains(&b.grid(id))
                    || b.is_giant_boss(id)
                        && b.enemy(id).sub_tiles.iter().any(|t| tiles.contains(t))
            };
            if hit {
                if threshold.is_none() {
                    return true;
                }
                count += 1;
            }
        }
        if let Some(key) = &self.output {
            b.write(board, key, BlackboardValue::Number(count as f32));
        }
        threshold.is_some_and(|(cmp, n)| cmp.test(Fp::from(count), n))
    }
}

/// The source that the buffs must have with the flag `asks`.
fn source(node: &mut Object<'_>, asks: &str, name: &str) -> Result<Option<ActionTargetType>> {
    if node.bool(asks)? {
        return target(node, name).map(Some);
    }
    node.ignore(Unused::Native, &[name]);
    Ok(None)
}

/// Those of `source`, or of anyone without such a condition. There are none if it is gone.
fn known(
    battle: &BattleController,
    snapshot: &Snapshot,
    source: Option<ActionTargetType>,
) -> Option<By> {
    let Some(source) = source else {
        return Some(By::Anyone);
    };
    let source = battle.action_target(snapshot, source)?;
    Some(By::Only(Some(source)))
}

/// CheckContainsBuff 32D6680.
#[derive(Debug)]
struct CheckContainsBuff {
    host: bool,
    target: ActionTargetType,
    /// None for the one that the board names, which is all that counts then (32D67B4).
    keys: Option<Vec<String>>,
    /// `isAND`: it asks for all of them.
    all: bool,
    source: Option<ActionTargetType>,
}

pub(in crate::parts) fn check_contains(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let aim = target(node, "_targetType");
    let source = source(node, "_checkBuffSource", "_buffSourceType");
    let host = if let Ok(Some(_)) = source {
        node.bool("_checkSourceHost")?
    } else {
        node.ignore(Unused::Native, &["_checkSourceHost"]);
        false
    };
    let (keys, all) = if let Ok(true) = node.bool("_loadFromBlackboard") {
        node.ignore(Unused::Native, &["_buffKeys", "isAND"]);
        (Ok(None), Ok(true))
    } else {
        let keys = node.words("_buffKeys");
        (keys.map(Some), node.bool("isAND"))
    };
    Ok(Box::new(CheckContainsBuff {
        host,
        target: aim?,
        keys: keys?,
        all: all?,
        source: source?,
    }))
}

impl ActionNode for CheckContainsBuff {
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
        // A source that is gone finds the buffs without one (2754DDC).
        let source = self.source.map(|own| battle.action_target(snapshot, own));
        let by = if self.host {
            let Some(host) = source.flatten().and_then(|id| battle.fetch_host(id)) else {
                return false;
            };
            By::Only(Some(host))
        } else {
            source.map_or(By::Anyone, By::Only)
        };
        let has = |key: &str| battle.enabled_buffs(target, key, by).next().is_some();
        match &self.keys {
            None => battle.board(board).text(BUFF_KEY).is_some_and(has),
            // 32D6790.
            Some(keys) if keys.is_empty() => false,
            Some(keys) if self.all => keys.iter().all(|key| has(key)),
            Some(keys) => keys.iter().any(|key| has(key)),
        }
    }
}

/// CompareType (cs 382031), as whether it holds for less, equal and greater (99EA598).
pub(crate) const COMPARE: [(&str, [bool; 3]); 5] = [
    ("LT", [true, false, false]),
    ("LE", [true, true, false]),
    ("GT", [false, false, true]),
    ("GE", [false, true, true]),
    ("EQUALS", [false, true, false]),
];

/// What a FilterByBuffStackCount counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Counts {
    /// The stack of the first buff with the key.
    Stack,
    /// `_checkFromUnoverridableBuffCount`: the buffs with the key.
    Buffs,
    /// `_checkSnapshotBuff`: the stack of the buff that runs the node.
    Own,
}

/// FilterByBuffStackCount 32D8668.
#[derive(Debug)]
struct FilterByBuffStackCount {
    host: bool,
    target: ActionTargetType,
    key: Option<String>,
    counts: Counts,
    /// `_checkSnapshotBuff`, with which it needs a buff that runs it instead of a key (32D8888-938).
    within: bool,
    source: Option<ActionTargetType>,
    /// `_condType`.
    holds: [bool; 3],
    count: i32,
    /// `_stackCountKey`: the entry that takes the place of `count`, and is zero if it is not there.
    count_key: Option<String>,
    /// `_stackCountPeeling`.
    offset: i32,
}

pub(in crate::parts) fn filter_by_stack(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let host = node.bool("_checkTargetHost")?;
    let (target, key) = (target(node, "_targetType"), optional_key(node, "_buffKey"));
    let source = source(node, "_checkBuffSource", "_sourceType");
    let (count, count_key) = (
        node.int("_stackCount"),
        optional_key(node, "_stackCountKey"),
    );
    let offset = node.int("_stackCountPeeling");
    let rule = Data("require a member of CompareType");
    let holds = one_of(node, "_condType", &COMPARE, rule);
    let buffs = node.bool("_checkFromUnoverridableBuffCount");
    let within = node.bool("_checkSnapshotBuff")?;
    let counts = match (buffs?, within) {
        (true, _) => Counts::Buffs,
        (false, true) => Counts::Own,
        (false, false) => Counts::Stack,
    };
    Ok(Box::new(FilterByBuffStackCount {
        host,
        target: target?,
        key: key?,
        counts,
        within,
        source: source?,
        holds: holds?,
        count: count?,
        count_key: count_key?,
        offset: offset?,
    }))
}

impl ActionNode for FilterByBuffStackCount {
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
        let target = battle.action_target(snapshot, self.target);
        let target = if self.host {
            target.and_then(|id| battle.fetch_host(id))
        } else {
            target
        };
        let Some((target, by)) = target.zip(known(battle, snapshot, self.source)) else {
            return false;
        };
        let own = snapshot.buff.filter(|_| self.within);
        if self.within && own.is_none() || !self.within && self.key.is_none() {
            return false;
        }
        let limit = match &self.count_key {
            Some(key) => battle.board(board).int(key).unwrap_or(0),
            None => self.count,
        };
        let key = self.key.as_deref().unwrap_or_default();
        let count = match (self.counts, own) {
            (Counts::Own, Some(own)) => {
                let buffs = &battle.unit(own.target).buffs;
                buffs.stack(own.uid, false).unwrap_or(0)
            }
            (Counts::Buffs, _) => battle.enabled_buffs(target, key, by).count() as i32,
            _ => battle.stack_of(target, key, by, false),
        };
        self.holds[(count.cmp(&limit.wrapping_add(self.offset)) as i8 + 1) as usize]
    }
}

/// AssignBuffCountIntoBlackboard 31985B4.
#[derive(Debug)]
struct AssignBuffCountIntoBlackboard {
    target: ActionTargetType,
    key: Option<String>,
    source: Option<ActionTargetType>,
    /// `_useValidStackCount` of one with `_getStackCountFromFirstBuff`, which takes the stack of the first
    /// buff. Any other counts the buffs.
    stack: Option<bool>,
    /// `_stackCountKey`.
    to: String,
    /// `_stackCountPeeling`.
    offset: i32,
}

pub(in crate::parts) fn assign_count(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let (target, own) = (target(node, "_targetType"), optional_key(node, "_buffKey"));
    let source = source(node, "_checkBuffSource", "_sourceType");
    let to = optional_key(node, "_stackCountKey").and_then(|to| {
        let missing = || node.reject("_stackCountKey", Data("require a key"));
        to.ok_or_else(missing)
    });
    let offset = node.int("_stackCountPeeling");
    // A message (31986F0).
    node.ignore(Unused::Battle, &["_showOverrideWarning"]);
    let valid = "_useValidStackCount";
    let stack = if let Ok(false) = node.bool("_getStackCountFromFirstBuff") {
        node.ignore(Unused::Native, &[valid]);
        Ok(None)
    } else {
        node.bool(valid).map(Some)
    };
    Ok(Box::new(AssignBuffCountIntoBlackboard {
        target: target?,
        key: own?,
        source: source?,
        stack: stack?,
        to: to?,
        offset: offset?,
    }))
}

impl ActionNode for AssignBuffCountIntoBlackboard {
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
        let target = battle.action_target(snapshot, self.target);
        let (Some(target), Some(key)) = (target, &self.key) else {
            return false;
        };
        let Some(by) = known(battle, snapshot, self.source) else {
            return false;
        };
        let count = match self.stack {
            Some(valid) => battle.stack_of(target, key, by, valid),
            None => battle.enabled_buffs(target, key, by).count() as i32,
        };
        let sum = count.wrapping_add(self.offset) as f32;
        battle.write(board, &self.to, BlackboardValue::Number(sum));
        true
    }
}

/// What an AssignBuffBlackboard writes, and in place of what.
#[derive(Clone, Copy, Debug)]
enum Entry {
    /// `_assignString`.
    Text,
    /// With `_defaultValue`, and what makes one of the new and the old number.
    Number(f32, Mode),
}

/// AssignMode (cs 711961): what it keeps of the number that is there.
type Mode = fn(f32, f32) -> f32;
const MODES: [(&str, Mode); 3] = [
    ("OVERRIDE", |new, _| new),
    ("MIN", f32::min),
    ("MAX", f32::max),
];

/// Whose boards an AssignBuffBlackboard writes to.
#[derive(Clone, Copy, Debug)]
enum Boards {
    /// `_useCurBuffBB`: that of the list.
    List,
    /// `_assignFirstBuff`.
    First,
    All,
    /// `_includeDisableBuffs`: also of those that do not act.
    Unfinished,
}

/// AssignBuffBlackboard 319B154.
#[derive(Debug)]
struct AssignBuffBlackboard {
    target: ActionTargetType,
    /// `_blackboardKey`, without which it fails (319B2A8).
    to: Option<String>,
    /// `_valueKey`.
    value: Option<String>,
    entry: Entry,
    /// `_buffKeyAssignFrom`: the board of the first buff with this key has the value, not that of the list.
    from: Option<String>,
    key: BuffKey,
    /// `_checkAssignToBuffSource`.
    source: Option<ActionTargetType>,
    boards: Boards,
    /// `_assignToMainBuff`: it writes to that of the main buff first.
    main: bool,
}

pub(in crate::parts) fn assign_board(
    node: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    let target = target(node, "_targetType");
    let source = source(node, "_checkAssignToBuffSource", "_assignToBuffSourceType");
    let (to, value) = (
        optional_key(node, "_blackboardKey"),
        optional_key(node, "_valueKey"),
    );
    let from = optional_key(node, "_buffKeyAssignFrom");
    let key = BuffKey::read(node, "_buffKey", "_useBlackboardBuffKey");
    let main = node.bool("_assignToMainBuff");
    let (first, all) = ("_assignFirstBuff", "_includeDisableBuffs");
    let boards = if let Ok(true) = node.bool("_useCurBuffBB") {
        node.ignore(Unused::Native, &[first, all]);
        Ok(Boards::List)
    } else if let Ok(true) = node.bool(first) {
        node.ignore(Unused::Native, &[all]);
        Ok(Boards::First)
    } else {
        node.bool(all).map(|all| match all {
            true => Boards::Unfinished,
            false => Boards::All,
        })
    };
    let (absent, mode) = ("_defaultValue", "_assignMode");
    let entry = if let Ok(true) = node.bool("_assignString") {
        node.ignore(Unused::Native, &[absent, mode]);
        let rule = Projectiles("require another entry: a projectile is read by its first key");
        match &to {
            Ok(Some(to)) if to == super::projectile::KEY => {
                Err(node.reject("_blackboardKey", rule))
            }
            _ => Ok(Entry::Text),
        }
    } else {
        let rule = Data("require a member of AssignMode");
        let mode = one_of(node, mode, &MODES, rule);
        let absent = node.float(absent);
        absent.and_then(|absent| Ok(Entry::Number(absent, mode?)))
    };
    Ok(Box::new(AssignBuffBlackboard {
        target: target?,
        to: to?,
        value: value?,
        entry: entry?,
        from: from?,
        key: key?,
        source: source?,
        boards: boards?,
        main: main?,
    }))
}

impl AssignBuffBlackboard {
    /// _AssignBlackboard 319B784. A string that is not there is an empty one, and thus the number zero
    /// (4351CA0).
    fn assign(&self, battle: &mut BattleController, from: Option<&BoardRef>, to: &BoardRef) {
        let own = battle.board(from);
        let written = self.value.as_deref();
        let key = self.to.as_deref().expect("it has failed without one");
        let value = match self.entry {
            Entry::Text => {
                let text = written.and_then(|key| own.text(key)).map(str::to_owned);
                text.map_or(BlackboardValue::Number(0.), BlackboardValue::String)
            }
            Entry::Number(absent, mode) => {
                let new = written.and_then(|key| own.number(key)).unwrap_or(absent);
                let old = battle.board(Some(to)).number(key);
                BlackboardValue::Number(old.map_or(new, |old| mode(new, old)))
            }
        };
        battle.write(Some(to), key, value);
    }
}

fn board_of(battle: &BattleController, own: BuffId) -> Option<BoardRef> {
    battle.unit(own.target).buffs.board(own.uid).cloned()
}

#[derive(Debug)]
struct FromOthers {
    target: ActionTargetType,
    source: Option<ActionTargetType>,
    buff: String,
    key: String,
    to: String,
}

pub(in crate::parts) fn from_others(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(FromOthers {
        target: target(o, "_targetType")?,
        source: source(o, "_filterBuffSource", "_sourceType")?,
        buff: o.word("_buffKey")?.unwrap_or_default(),
        key: o.word("_valueKey")?.unwrap_or_default(),
        to: o.word("_blackboardKey")?.unwrap_or_default(),
    }))
}

impl ActionNode for FromOthers {
    fn allowed_source(&self) -> SourceType {
        ALL
    }
    // 319BAE0 / 435253C: the first pair of either type, not the first numeric value.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        _: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        if self.buff.is_empty() || self.key.is_empty() || self.to.is_empty() {
            return false;
        }
        let Some((id, by)) = b
            .action_target(s, self.target)
            .zip(known(b, s, self.source))
        else {
            return false;
        };
        let Some(from) = b
            .enabled_buffs(id, &self.buff, by)
            .next()
            .and_then(|own| board_of(b, own))
        else {
            return false;
        };
        if let Some(to) = s.buff.and_then(|own| board_of(b, own)) {
            let value = b
                .board(Some(&from))
                .entries()
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&self.key))
                .map_or(BlackboardValue::Number(0.), |(_, v)| v.clone());
            b.write(Some(&to), &self.to, value);
        }
        true
    }
}

#[derive(Debug)]
struct AddBoard {
    target: ActionTargetType,
    buff: String,
    key: String,
    addition: f32,
    delta: Option<String>,
    max: Option<String>,
    current_delta: bool,
    current_max: bool,
    minus: bool,
    same_source: bool,
}

pub(in crate::parts) fn add_board(
    o: &mut Object<'_>,
    _: &mut Site<'_, '_>,
) -> Result<Box<dyn ActionNode>> {
    Ok(Box::new(AddBoard {
        target: target(o, "_targetType")?,
        buff: o.word("_buffKey")?.unwrap_or_default(),
        key: o.word("_blackboardKey")?.unwrap_or_default(),
        addition: o.float("_addition")?,
        delta: o.word("_additionKey")?,
        max: o.word("_maxValueKey")?,
        current_delta: o.bool("_useCurBuffBBWhenDoAddition")?,
        current_max: o.bool("_useCurBuffBBWhenCheckMaxValue")?,
        minus: o.bool("_isMinus")?,
        same_source: o.bool("_checkBuffSource")?,
    }))
}

impl ActionNode for AddBoard {
    fn allowed_source(&self) -> SourceType {
        if self.same_source { BUFF } else { ALL }
    }
    // 3199ED0: unlike FromOthers a missing giver falls back to the unfiltered first buff.
    fn execute(
        &self,
        b: &mut BattleController,
        _: NodeRef<'_>,
        board: Option<&BoardRef>,
        _: SourceType,
        s: &mut Snapshot,
    ) -> bool {
        let Some(id) = b.action_target(s, self.target) else {
            return false;
        };
        if self.buff.is_empty() || self.key.is_empty() {
            return false;
        }
        let by = if self.same_source {
            b.action_target(s, ActionTargetType::BuffSource)
                .map_or(By::Anyone, |id| By::Only(Some(id)))
        } else {
            By::Anyone
        };
        let Some(to) = b
            .enabled_buffs(id, &self.buff, by)
            .next()
            .and_then(|own| board_of(b, own))
        else {
            return false;
        };
        let read =
            |current: bool, key: &str| b.board(if current { board } else { Some(&to) }).number(key);
        let old = read(false, &self.key).unwrap_or(0.);
        let delta = self
            .delta
            .as_ref()
            .and_then(|k| read(self.current_delta, k))
            .unwrap_or(self.addition);
        let mut sum = old + if self.minus { -delta } else { delta };
        if let Some(k) = &self.max {
            sum = sum.min(read(self.current_max, k).unwrap_or(0.));
        }
        b.write(Some(&to), &self.key, BlackboardValue::Number(sum));
        true
    }
}

impl ActionNode for AssignBuffBlackboard {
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
        let target = battle.action_target(snapshot, self.target);
        let target = target.filter(|_| self.to.is_some());
        let Some((target, by)) = target.zip(known(battle, snapshot, self.source)) else {
            return false;
        };
        let key = self.key.get(battle, board);
        let lists = matches!(self.boards, Boards::List);
        if key.is_none() && !lists && !self.main {
            return false;
        }
        let mut from = board.cloned();
        if let Some(own) = &self.from {
            let first = battle.enabled_buffs(target, own, By::Anyone).next();
            from = first.and_then(|first| board_of(battle, first));
            if from.is_none() {
                return false;
            }
        }
        let from = from.as_ref();
        if self.main {
            let Some(main) = snapshot.main_buff.and_then(|main| board_of(battle, main)) else {
                return false;
            };
            self.assign(battle, from, &main);
        }
        if lists {
            self.assign(battle, from, board.expect("a node that writes has a board"));
            return true;
        }
        let key = key.unwrap_or_default();
        let buffs: Vec<_> = match self.boards {
            Boards::First => battle.enabled_buffs(target, &key, by).take(1).collect(),
            Boards::Unfinished => battle.unfinished_buffs(target, &key, by).collect(),
            Boards::All | Boards::List => battle.enabled_buffs(target, &key, by).collect(),
        };
        let boards = buffs.iter().filter_map(|&own| board_of(battle, own));
        for to in boards.collect::<Vec<_>>() {
            self.assign(battle, from, &to);
        }
        !buffs.is_empty()
    }
}
