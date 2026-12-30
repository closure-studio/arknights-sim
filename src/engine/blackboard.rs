use crate::read::Rule::Data;
use crate::read::{Field, Result, every};
use crate::trace::log_string;

/// Key prefix of the entries a skill or talent addresses to the attack ability
/// (`ATTACK_BLACKBOARD_PREFIX`).
const ATTACK: &str = "attack@";

#[derive(Clone, Debug, PartialEq)]
pub enum BlackboardValue {
    Number(f32),
    String(String),
}

/// Torappu.Blackboard (cs 279976): ordered entries, each a number or a string. Keys compare without
/// case. Data can bring one key twice, and then a lookup takes the first entry of its type.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blackboard(Vec<(String, BlackboardValue)>, Vec<(usize, f32)>);

impl Blackboard {
    /// _TryGetNumber 4351BA0, which passes over a string (4351CA0). `None` is a missing key; an explicit
    /// zero is `0.`.
    pub fn number(&self, key: &str) -> Option<f32> {
        self.keyed(key).find_map(|value| match value {
            BlackboardValue::Number(number) => Some(*number),
            BlackboardValue::String(_) => None,
        })
    }

    /// TryGetInt 4352404 rounds down.
    pub fn int(&self, key: &str) -> Option<i32> {
        self.number(key).map(|number| number.floor() as i32)
    }

    /// TryGetBool 43524E4.
    pub fn truth(&self, key: &str) -> Option<bool> {
        self.number(key).map(|number| number.abs() > 1e-5)
    }

    /// TryGetString, which passes over a number (4352154).
    pub fn text(&self, key: &str) -> Option<&str> {
        self.keyed(key).find_map(|value| match value {
            BlackboardValue::Number(_) => None,
            BlackboardValue::String(text) => Some(&**text),
        })
    }

    /// Whether any entry has the key, whatever its type.
    pub(crate) fn has(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// TryGetInternalData 435253C: the first entry that has the key, whatever its type.
    pub(crate) fn get(&self, key: &str) -> Option<&BlackboardValue> {
        self.keyed(key).next()
    }

    fn keyed(&self, key: &str) -> impl Iterator<Item = &BlackboardValue> {
        let keyed = self.0.iter().filter(move |(k, _)| same(k, key));
        keyed.map(|(_, value)| value)
    }

    pub fn entries(&self) -> &[(String, BlackboardValue)] {
        &self.0
    }

    /// What a node took from the board (`-key=value`) and put there (`+key=value`), as `node` rows show it.
    pub(crate) fn changes(&self, after: &Self) -> String {
        if self == after {
            return "-".into();
        }
        let text = |text: &str| match text {
            "" => String::new(),
            text => log_string(Some(text)).replace(',', "%002C"),
        };
        let show = |(key, value): &(String, BlackboardValue)| match value {
            BlackboardValue::Number(n) => format!("{}={:08x}", text(key), n.to_bits()),
            BlackboardValue::String(s) => format!("{}=\"{}\"", text(key), text(s)),
        };
        let [old, now] = [self, after].map(|board| board.0.iter().map(show).collect::<Vec<_>>());
        let dropped = old
            .iter()
            .filter(|e| !now.contains(e))
            .map(|e| format!("-{e}"));
        let added = now
            .iter()
            .filter(|e| !old.contains(e))
            .map(|e| format!("+{e}"));
        let changes = dropped.chain(added).collect::<Vec<_>>().join(",");
        if changes.is_empty() {
            "-".into()
        } else {
            changes
        }
    }

    /// Assign(key, value) (4350E5C, 435129C): the key goes to lower case, and the first entry that has
    /// it is replaced, whatever its type.
    pub fn put(&mut self, key: &str, value: BlackboardValue) {
        self.replace((key.to_ascii_lowercase(), value));
    }

    /// Assign(IList) 4350A1C: an empty board takes the entries as they are, also those that share a key.
    /// Any other takes one after another, and each keeps the case of its key.
    pub fn assign(&mut self, other: &Self) {
        if self.0.is_empty() {
            self.clone_from(other);
        } else {
            self.merge(other);
        }
    }

    /// MergeTo(ref List, List) 4351760, one after another like [`Self::assign`], but an empty board gets no
    /// key twice either.
    pub(crate) fn merge(&mut self, other: &Self) {
        for (i, entry) in other.0.iter().enumerate() {
            let at = self.replace(entry.clone());
            if let Some(value) = other.string_number(i) {
                self.1.push((at, value));
            }
        }
    }

    /// RemoveKey 43510D0: the last entry that has the key.
    pub fn remove(&mut self, key: &str) {
        if let Some(last) = self.0.iter().rposition(|(k, _)| same(k, key)) {
            self.remove_at(last);
        }
    }

    fn remove_at(&mut self, at: usize) {
        self.0.remove(at);
        self.1.retain_mut(|(i, _)| {
            let keep = *i != at;
            if *i > at {
                *i -= 1;
            }
            keep
        });
    }

    // Only prefix writes see a string entry's numeric slot (43532E4); ordinary lookups skip it.
    fn string_number(&self, index: usize) -> Option<f32> {
        self.1.iter().find(|(i, _)| *i == index).map(|&(_, v)| v)
    }

    /// _AssignInternal 4350C4C.
    fn replace(&mut self, entry: (String, BlackboardValue)) -> usize {
        if let Some(i) = self.0.iter().position(|(key, _)| same(key, &entry.0)) {
            self.1.retain(|&(n, _)| n != i);
            self.0[i] = entry;
            i
        } else {
            self.0.push(entry);
            self.0.len() - 1
        }
    }

    /// The entries addressed to the attack ability, without their prefix.
    pub(crate) fn attack(&self) -> Self {
        self.project(ATTACK)
    }

    /// GenerateBlackboardWithPrefix (4352CAC, 4352F00), whose prefix is case-sensitive.
    pub(crate) fn project(&self, prefix: &str) -> Self {
        let mut subset = Self::default();
        for (key, value) in &self.0 {
            if let Some(key) = key.strip_prefix(prefix) {
                subset.put(key, value.clone());
            }
        }
        subset
    }

    /// AssignByPrefix 43530B8 precedes AssignValueStrByPrefix 4353410 (2A78138).
    pub(crate) fn import(&mut self, other: &Self, prefix: &str, numbers: bool, strings: bool) {
        for text in [false, true] {
            if !(if text { strings } else { numbers }) {
                continue;
            }
            for (i, (name, value)) in other.0.iter().enumerate() {
                let Some((head, key)) = name.split_at_checked(prefix.len()) else {
                    continue;
                };
                if !same(head, prefix) {
                    continue;
                }
                match (text, value) {
                    (true, BlackboardValue::Number(_)) => (),
                    (false, BlackboardValue::String(_)) => self.put(
                        key,
                        BlackboardValue::Number(other.string_number(i).unwrap_or(0.)),
                    ),
                    _ => self.put(key, value.clone()),
                }
            }
        }
    }

    pub(crate) fn talent(&self, talent: &str) -> Self {
        if talent.is_empty() {
            return self.clone();
        }
        let mut subset = Self::default();
        subset.import(self, &format!("{talent}."), true, true);
        subset
    }

    /// 2A78C5C/43503F8: each operation rounds to binary32.
    pub(crate) fn scale_talent(&mut self, skill: &Self, keys: Option<&[String]>) {
        let delta = skill.number("scale_delta_to_one");
        let scale = skill.number("talent_scale").unwrap_or(1.);
        for (key, value) in &mut self.0 {
            let apply = keys.map_or_else(
                || !matches!(key.as_str(), "duration" | "stun"),
                |list| list.contains(key),
            );
            if let (true, BlackboardValue::Number(n)) = (apply, value) {
                *n = delta.map_or_else(|| *n * scale, |k| (*n - 1.) * k + 1.);
            }
        }
    }

    /// The client copies a table's list verbatim (4350038).
    pub(crate) fn read(field: &Field<'_>) -> Result<Self> {
        entries(field)
    }

    /// EnemyDatabase._ApplyBlackboardData (4430784) removes the exact key, then appends.
    pub(crate) fn overlay(&mut self, delta: &Field<'_>) -> Result<()> {
        let data = entries(delta)?;
        for (i, (key, value)) in data.0.iter().enumerate() {
            while let Some(at) = self.0.iter().position(|(k, _)| k == key) {
                self.remove_at(at);
            }
            if let Some(n) = data.string_number(i) {
                self.1.push((self.0.len(), n));
            }
            self.0.push((key.clone(), value.clone()));
        }
        Ok(())
    }
}

/// The constructor that takes a list 4350038: the entries as they are, also those that share a key.
impl FromIterator<(String, BlackboardValue)> for Blackboard {
    fn from_iter<T: IntoIterator<Item = (String, BlackboardValue)>>(entries: T) -> Self {
        Self(entries.into_iter().collect(), Vec::new())
    }
}

/// String.Compare(a, b, ignoreCase): by culture, which for the keys that loading admits is by letter.
fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

fn entries(field: &Field<'_>) -> Result<Blackboard> {
    let mut hidden = Vec::new();
    let mut skipped = 0;
    let entries = every(field.indexed()?.enumerate().map(|(i, entry)| {
        let mut pair = entry.object()?;
        let key = pair.get("key").and_then(|key| {
            // _TryGetNumber (4351BA0) cannot match a null key (crgun's biu).
            let Some(name) = key.nullable_string()? else {
                return Ok(None);
            };
            key.require(!name.is_empty(), Data("require a nonempty key"))?;
            Ok(Some(name))
        });
        if matches!(key, Ok(None)) {
            skipped += 1;
        }
        let text = pair.optional("valueStr");
        let text = text.map_or(Ok(None), |text| text.nullable_string());
        let value = text.and_then(|text| match text.filter(|s| !s.is_empty()) {
            Some(text) => {
                if let Some(number) = pair.optional("value") {
                    let n = number.float()?;
                    if n != 0. && matches!(key, Ok(Some(_))) {
                        hidden.push((i - skipped, n));
                    }
                }
                Ok(BlackboardValue::String(text.into()))
            }
            None => Ok(BlackboardValue::Number(
                pair.optional("value").map_or(Ok(0.), |v| v.float())?,
            )),
        });
        pair.close();
        let value = value?;
        Ok(key?.map(|k| (k.into(), value)))
    }))?;
    Ok(Blackboard(entries.into_iter().flatten().collect(), hidden))
}

#[cfg(test)]
mod tests {
    use super::{Blackboard, BlackboardValue};

    fn number(value: f32) -> BlackboardValue {
        BlackboardValue::Number(value)
    }

    fn text(value: &str) -> BlackboardValue {
        BlackboardValue::String(value.into())
    }

    fn board(entries: &[(&str, BlackboardValue)]) -> Blackboard {
        let entry = |(key, value): &(&str, BlackboardValue)| ((*key).to_owned(), value.clone());
        entries.iter().map(entry).collect()
    }

    #[test]
    fn a_lookup_takes_the_first_entry_of_its_name_and_type() {
        let board = board(&[
            ("Key", text("one")),
            ("KEY", number(2.)),
            ("key", number(3.)),
            ("key", text("four")),
        ]);
        assert_eq!(
            (board.number("key"), board.text("kEy")),
            (Some(2.), Some("one"))
        );
        assert_eq!((board.number("ke"), board.text("")), (None, None));
    }

    #[test]
    fn a_whole_number_is_rounded_down_and_a_truth_is_not_zero() {
        for (value, whole, truth) in [
            (-0.5, -1, true),
            (1.9, 1, true),
            (0., 0, false),
            (1e-5, 0, false),
            (-2e-5, -1, true),
        ] {
            let board = board(&[("key", number(value))]);
            assert_eq!(
                (board.int("key"), board.truth("key")),
                (Some(whole), Some(truth))
            );
        }
    }

    #[test]
    fn a_write_replaces_the_first_of_the_name_with_its_key_in_lower_case() {
        let mut own = board(&[("A", text("x")), ("a", number(1.)), ("B", number(2.))]);
        own.put("A", number(5.));
        own.put("New", text("y"));
        let expected = [
            ("a", number(5.)),
            ("a", number(1.)),
            ("B", number(2.)),
            ("new", text("y")),
        ];
        assert_eq!(own, board(&expected));
        own.remove("A");
        assert_eq!(own.entries()[0].1, number(5.));
        assert_eq!(own.entries().len(), 3);
    }

    #[test]
    fn a_whole_table_keeps_its_keys_and_an_empty_one_takes_it_as_it_is() {
        let data = board(&[
            ("Dup", number(1.)),
            ("dup", number(2.)),
            ("Other", number(3.)),
        ]);
        let mut own = Blackboard::default();
        own.assign(&data);
        assert_eq!(own, data);
        let mut own = board(&[("DUP", text("own"))]);
        own.assign(&data);
        assert_eq!(own, board(&[("dup", number(2.)), ("Other", number(3.))]));
    }

    /// The same boards and the same row as in the test of ArkHook.
    #[test]
    fn changes_are_what_went_and_then_what_came() {
        let before = board(&[
            ("atk", number(1.5)),
            ("cur", number(-1.)),
            ("id", text("a")),
        ]);
        let after = board(&[
            ("atk", number(1.5)),
            ("cur", number(1.)),
            ("id", text("b,干 %")),
        ]);
        let row = r#"-cur=bf800000,-id="a",+cur=3f800000,+id="b%002C%5E72%0020%0025""#;
        assert_eq!(before.changes(&after), row);
        assert_eq!(before.changes(&before), "-");
        assert_eq!(
            after.changes(&Blackboard::default()).matches(",-").count(),
            2
        );
    }

    #[test]
    fn only_the_prefix_of_a_talent_ignores_case() {
        let data = board(&[
            ("Attack@Scale", number(1.)),
            ("attack@Scale", number(2.)),
            ("T.key", text("name")),
            ("t.KEY", number(4.)),
            ("t.Rest", number(5.)),
        ]);
        assert_eq!(data.attack(), board(&[("scale", number(2.))]));
        // The strings come after all numbers.
        let own = board(&[("key", text("name")), ("rest", number(5.))]);
        assert_eq!(data.talent("T"), own);
    }
}
