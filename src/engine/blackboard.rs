use crate::read::Rule::Data;
use crate::read::{Field, Result, Unused, every};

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
pub struct Blackboard(Vec<(String, BlackboardValue)>);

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
        self.keyed(key).next().is_some()
    }

    fn keyed(&self, key: &str) -> impl Iterator<Item = &BlackboardValue> {
        let keyed = self.0.iter().filter(move |(k, _)| same(k, key));
        keyed.map(|(_, value)| value)
    }

    pub fn entries(&self) -> &[(String, BlackboardValue)] {
        &self.0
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
            self.0.clone_from(&other.0);
        } else {
            for entry in &other.0 {
                self.replace(entry.clone());
            }
        }
    }

    /// MergeTo(ref List, List) 4351760, one after another like [`Self::assign`], but an empty board gets no
    /// key twice either.
    pub(crate) fn merge(&mut self, other: &Self) {
        for entry in &other.0 {
            self.replace(entry.clone());
        }
    }

    /// RemoveKey 43510D0: the last entry that has the key.
    pub fn remove(&mut self, key: &str) {
        if let Some(last) = self.0.iter().rposition(|(k, _)| same(k, key)) {
            self.0.remove(last);
        }
    }

    /// _AssignInternal 4350C4C.
    fn replace(&mut self, entry: (String, BlackboardValue)) {
        match self.0.iter_mut().find(|(key, _)| same(key, &entry.0)) {
            Some(first) => *first = entry,
            None => self.0.push(entry),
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

    /// The entries of one enemy talent, whatever the case of its prefix. AssignByPrefix 43530B8 takes the
    /// number of every entry, which of a string is zero, and AssignValueStrByPrefix 4353410 comes after
    /// it.
    pub(crate) fn talent(&self, talent: &str) -> Self {
        let mut subset = Self::default();
        let own = || {
            let own = |(key, value)| Some((addressed(key, talent)?, value));
            self.0
                .iter()
                .map(|(key, value)| (&**key, value))
                .filter_map(own)
        };
        for (key, value) in own() {
            let number = match value {
                BlackboardValue::Number(number) => *number,
                BlackboardValue::String(_) => 0.,
            };
            subset.put(key, BlackboardValue::Number(number));
        }
        for (key, value) in own() {
            if let BlackboardValue::String(_) = value {
                subset.put(key, value.clone());
            }
        }
        subset
    }

    /// The board that a skill scales a talent with (435053C, 43503F8): every number is multiplied as
    /// a float, before the rule of any key reads it.
    pub(crate) fn scaled(&self, scale: f32) -> Self {
        let mut scaled = self.clone();
        for (_, value) in &mut scaled.0 {
            if let BlackboardValue::Number(n) = value {
                *n *= scale;
            }
        }
        scaled
    }

    /// The client copies a table's list verbatim (4350038).
    pub(crate) fn read(field: &Field<'_>) -> Result<Self> {
        Ok(Self(entries(field)?))
    }

    /// EnemyDatabase._ApplyBlackboardData (4430784) removes the exact key, then appends.
    pub(crate) fn overlay(&mut self, delta: &Field<'_>) -> Result<()> {
        for (key, value) in entries(delta)? {
            self.0.retain(|(k, _)| *k != key);
            self.0.push((key, value));
        }
        Ok(())
    }
}

/// The constructor that takes a list 4350038: the entries as they are, also those that share a key.
impl FromIterator<(String, BlackboardValue)> for Blackboard {
    fn from_iter<T: IntoIterator<Item = (String, BlackboardValue)>>(entries: T) -> Self {
        Self(entries.into_iter().collect())
    }
}

/// String.Compare(a, b, ignoreCase): by culture, which for the keys that loading admits is by letter.
fn same(one: &str, other: &str) -> bool {
    one.eq_ignore_ascii_case(other)
}

/// The key an entry has for `talent`, or `None` if it is not addressed to it.
pub(crate) fn addressed<'a>(key: &'a str, talent: &str) -> Option<&'a str> {
    let (head, rest) = key.split_at_checked(talent.len())?;
    let rest = rest.strip_prefix('.')?;
    head.eq_ignore_ascii_case(talent).then_some(rest)
}

fn entries(field: &Field<'_>) -> Result<Vec<(String, BlackboardValue)>> {
    every(field.indexed()?.map(|entry| {
        let mut pair = entry.object()?;
        let key = pair.get("key").and_then(|key| {
            let name = key.string()?;
            // The client compares keys by culture, which only agrees with bytes for these.
            key.require(
                !name.is_empty() && name.bytes().all(|b| matches!(b, b' '..=b'~')),
                Data("require a nonempty printable ASCII key"),
            )?;
            Ok(name)
        });
        let text = pair.optional("valueStr");
        let text = text.map_or(Ok(None), |text| text.nullable_string());
        let value = text.and_then(|text| match text.filter(|s| !s.is_empty()) {
            Some(text) => {
                // No lookup finds the number of a string (4351CA0).
                pair.ignore(Unused::Native, &["value"]);
                Ok(BlackboardValue::String(text.into()))
            }
            None => Ok(BlackboardValue::Number(pair.float("value")?)),
        });
        pair.close();
        Ok((key?.into(), value?))
    }))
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
        Blackboard(entries.iter().map(entry).collect())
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
