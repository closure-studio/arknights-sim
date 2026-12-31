use super::common::short;
use super::modes::{is_ability, lone_talent};
use super::*;
use crate::engine::RangeData;
use crate::entity::BuffData;
use crate::parts::buff::Place;
use crate::read::Rule::Skills;

pub(in crate::stage) struct TalentPrefab {
    pub dummy: bool,
    pub trigger: Option<search::TriggerPrefab>,
    pub grants: Vec<Vec<Request>>,
    pub class: Arc<dyn crate::entity::TalentClass>,
    /// `_range` of a ComposedRangeTalent, which no selector and no ability of its unit has to have.
    pub range: Option<(i64, RangeData)>,
}

pub(in crate::stage) struct ModulePart {
    pub has_trait: bool,
    pub talent: Option<(Talent, TalentPrefab)>,
}

impl ModulePart {
    pub(super) fn read(h: &Hierarchy<'_>) -> Result<Judged<Self>> {
        // 29FDF30–FC4 looks up the root Ability even when the object also carries a Talent.
        let has_trait = h.components.values().any(|c| c.owner == 0 && is_ability(c));
        let talent = lone_talent(h)?;
        Ok(Faults::read(|f| {
            let talent = match talent {
                Some(t) => {
                    let prefab = TalentPrefab::read(f, h, &t)?;
                    Some((t, prefab))
                }
                None if has_trait => None,
                None => return Err(f.reject("root", Data("require an ability or talent"))),
            };
            Ok(Self { has_trait, talent })
        }))
    }
}

pub(super) fn buffs(
    f: &Faults<'_>,
    ability: &Component<'_>,
    field: &'static str,
    place: Place,
) -> Checked<Vec<Request>> {
    let f = &f.below(&format!("{}.", short(ability.name)));
    let list = || f.reject(field, Data("require a list"));
    let buffs = ability.data.get(field).map_err(|_| list())?;
    let buffs = buffs.elements().map_err(|_| list())?.enumerate();
    every(buffs.map(|(i, d)| {
        let at = f.below(&format!("{field}[{i}]."));
        if field == "_deckBuffs" {
            request(
                &at.below("buff."),
                &d.get("buff").map_err(|_| list())?,
                place,
            )
        } else if matches!(field, "_buffs" | "_activeBuffs")
            && is_ability(ability)
            && d.value("buffKey").is_some_and(|key| key == "")
        {
            // 2BFC260–280: only an inline component resolves by templateKey alone.
            let own = crate::parts::buff::component_request(&mut Raw(&at, &d))?;
            if let Request::Own(data) = &own {
                place(&at, data);
            }
            Ok(own)
        } else {
            request(&at, &d, place)
        }
    }))
}

impl TalentPrefab {
    pub(super) fn read(f: &Faults<'_>, h: &Hierarchy<'_>, talent: &Talent) -> Checked<Self> {
        let component = &h.components[&h.ids[&talent.path_id]];
        let d = &component.data;
        let read = crate::parts::find(crate::parts::TALENTS, short(&talent.class))
            .ok_or_else(|| f.reject(&talent.class, Skills("no registered talent component")))?;
        let own = f.below(&format!("{}.", short(component.name)));
        let mut grants = Vec::new();
        let class = read(&mut Raw(&own, d), &mut grants)?;
        // Only a Talent attaches buffs, and has the switch.
        let dummy = d.declares("_attachInDummy") && Raw(&own, d).truth("_attachInDummy")?;
        let trigger = if d.declares("_trigger") {
            let t = d
                .get("_trigger")
                .and_then(|v| v.trigger(h))
                .map_err(|_| own.reject("_trigger", Data("require local talent trigger")))?;
            t.map(|t| search::any_trigger(&own, h, t.path_id))
                .transpose()?
        } else {
            None
        };
        if d.declares("_deckBuffs") {
            grants.push(buffs(f, component, "_deckBuffs", anywhere)?);
        }
        let range = if d.declares("_attachedAbilityNames") {
            let found = ability::reference(&own, h, d, "_range")?;
            let found = found.and_then(|k| h.components.get(&k));
            let found = found.filter(|c| super::modes::is_range(c.name));
            let found = found.ok_or_else(|| own.reject("_range", Data("require a local range")))?;
            Some(search::range(&own, h, found.owner)?)
        } else {
            None
        };
        d.close(&own);
        Ok(Self {
            range,
            dummy,
            class,
            trigger,
            grants,
        })
    }
}

pub(super) fn anywhere(_: &Faults<'_>, _: &BuffData) {}

#[cfg(test)]
mod tests {
    use super::super::shipped::Shipped;
    use super::*;
    use crate::engine::{Blackboard, Flag, Fp};
    use crate::stage::GameData;
    use serde_json::json;

    #[test]
    fn inline_buff_keys_keep_the_real_template_and_skill_board() {
        let shipped = Shipped::open();
        let data = GameData::open(Path::new("data")).unwrap();
        for (stage, id, skill) in [
            ("main_01-08", "enemy_1502_crowns", "Blink"),
            ("main_04-10", "enemy_1505_frstar", "ArcticBlast"),
        ] {
            let enemy = Log::load(|log| data.stage_enemy_parameters(log, stage, id)).unwrap();
            let own = skill == "Blink";
            let field = if own { "_buffs" } else { "_activeBuffs" };
            let row = &enemy.parameters.skills[0];
            assert!(row.prefab_key.eq_ignore_ascii_case(skill));
            let board = &row.board.as_ref().unwrap().blackboard;
            let list = Shipped::sample(&format!("enemy/{id}"), &[], |_, record, h| {
                let c = h
                    .components
                    .values()
                    .find(|c| is_ability(c) && h.nodes[c.owner].name == skill)
                    .unwrap();
                shipped
                    .reads(&[record], board, |f, user, t| {
                        let rows = buffs(f, c, field, anywhere)?;
                        ability::resolved(f, field, &rows, board, user, Some(t), own)
                    })
                    .unwrap()
            });
            let last = list.last().unwrap();
            assert_eq!(last.key, "");
            assert_eq!(last.template.as_deref(), Some("empty"));
            let buff = last.with(board);
            if own {
                assert_eq!(buff.flags, [Flag::BlockFree]);
                assert_eq!(buff.lifetime, Some(Fp::from(1)));
            } else {
                assert_eq!(list.len(), 2);
                assert_eq!(list[0].key, "arctic_blast");
                let slow = list[0].with(board);
                assert_eq!(slow.modifiers[0].value, Fp::from(-50));
                assert_eq!(slow.lifetime, buff.lifetime);
                assert_eq!(buff.lifetime, Some(Fp::from(8)));
                assert_eq!(
                    last.with(&Blackboard::default()).lifetime,
                    Some(Fp::from(0))
                );
            }
        }
        shipped
            .ability(AssetKind::Token, "trap_002_emp", "PassiveBuffAbility")
            .unwrap();
    }

    #[test]
    fn inline_buff_keys_do_not_replace_database_keys_or_templates() {
        let mut shipped = Shipped::open();
        let id = "enemy_1502_crowns";
        let class = "ActiveBuffAbility";
        let list = Shipped::sample("enemy/enemy_1502_crowns", &[], |_, _, h| {
            let c = h
                .components
                .values()
                .find(|c| short(c.name) == class)
                .unwrap();
            c.data.get("_buffs").unwrap().field.value.clone()
        });
        let mut load = |key: Value, db: i32, template: &str| {
            let mut list = list.clone();
            list[0][1] = key;
            list[0][2] = json!(db);
            list[0][11] = json!(template);
            shipped.set(AssetKind::Enemy, id, (class, "_buffs"), list);
            shipped.ability(AssetKind::Enemy, id, class)
        };
        load(json!(""), 0, "empty").unwrap();
        load(json!("sluggish[inf]"), 1, "").unwrap();
        let malformed = "buffKey: require a field of its type";
        let missing = "require an entry with this key";
        let unknown = "require a template of this name";
        for (key, db, template, reason) in [
            (json!(""), 1, "empty", "buffKey: require one word"),
            (Value::Null, 1, "empty", malformed),
            (json!("not_a_buff"), 1, "empty", missing),
            (json!("two words"), 0, "empty", "buffKey: require one word"),
            (Value::Null, 0, "empty", malformed),
            (json!(""), 0, "", "templateKey: require a key"),
            (json!(""), 0, "not_a_template", unknown),
        ] {
            let error = load(key, db, template).err().unwrap();
            assert!(error.to_string().contains(reason), "{error}");
        }
    }
}
