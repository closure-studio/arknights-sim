//! PredefinedInstance and PredefinedCard share the converter, not the placement or uid rules.
use super::{
    Blackboard, Member, Module, PrefabData, effects::board, level::grid, rune::Rules, squad::Placed,
};
use crate::read::{Field, Object, Result, Rule::Data, Unused, every};

#[derive(Clone, Default)]
pub(super) struct Presets {
    pub characters: Vec<Preset>,
    pub tokens: Vec<Preset>,
    pub placed: Vec<Preset>,
}
#[derive(Clone)]
pub(super) struct Preset {
    pub member: Member,
    pub token: bool,
    pub placed: Option<Placed>,
    pub alias: String,
    pub hidden: bool,
    pub initial: Option<i32>,
    pub skill: Option<Blackboard>,
    pub talents: Vec<(String, Blackboard)>,
    pub masters: Vec<(String, i32)>,
}
fn levels(o: &mut Object<'_>, field: &str) -> Result<Vec<(String, i32)>> {
    let Some(f) = o.optional(field).filter(|f| !f.value.is_null()) else {
        return Ok(vec![]);
    };
    every(f.indexed()?.map(|f| {
        let mut o = f.object()?;
        let pair = (o.string("key")?.to_owned(), o.int("level")?);
        o.close();
        Ok(pair)
    }))
}
impl Preset {
    fn read(
        f: Field<'_>,
        rules: &Rules,
        instance: bool,
        token: bool,
        members: &super::parameters::MemberTables,
    ) -> Result<Self> {
        let mut o = f.clone().object()?;
        let mut row = o.get("inst")?.object()?;
        let character = row.string("characterKey")?.to_owned();
        let mut skill = o.int("skillIndex")?;
        let rank = o.int("mainSkillLvl")?;
        let mut hidden = o.bool("hidden")?;
        let alias = o
            .get("alias")?
            .nullable_string()?
            .filter(|k| !k.is_empty())
            .unwrap_or(&character)
            .to_owned();
        rules.preset(
            &alias,
            &character,
            instance,
            token.then(|| members.skill_count(&character)),
            &mut hidden,
            &mut skill,
        );
        let modules = levels(&mut o, "uniEquipIds")?;
        f.require(
            modules.len() <= 1,
            Data("require one selected equipment module"),
        )?;
        let member = Member {
            card: 0,
            character,
            phase: usize::try_from(row.int("phase")?)
                .map_err(|_| row.reject("phase", Data("require a nonnegative phase")))?,
            level: row.int("level")?,
            // The JSON name of CharacterInst.Metadata.favorBattlePhase (3B36A78).
            favor: row.int("favorPoint")?,
            potential: u32::try_from(row.int("potentialRank")?).map_err(|_| {
                row.reject("potentialRank", Data("require a nonnegative potential"))
            })?,
            skill,
            skill_level: if skill < 0 { 0 } else { rank },
            skin: o
                .optional("skinId")
                .map(|v| v.nullable_string())
                .transpose()?
                .flatten()
                .filter(|id| !id.is_empty())
                .map(str::to_owned),
            module: modules
                .into_iter()
                .next()
                .map(|(id, level)| Module { id, level }),
        };
        row.close();
        let placed = if instance {
            let direction = o.int("direction")?;
            f.require((0..4).contains(&direction), Data("require direction 0..3"))?;
            Some(Placed {
                tile: grid(o.get("position")?)?,
                direction: direction as u8,
                hidden,
                alias: alias.clone(),
            })
        } else {
            None
        };
        let initial = o.optional("initialCnt").map(|v| v.int()).transpose()?;
        let skill = o
            .optional("overrideSkillBlackboard")
            .filter(|v| !v.value.is_null())
            .map(board)
            .transpose()?;
        let talents = if let Some(v) = o.optional("overrideTalents").filter(|v| !v.value.is_null())
        {
            every(v.indexed()?.map(|v| {
                let mut t = v.object()?;
                let pair = (t.string("prefabKey")?.into(), board(t.get("blackboard")?)?);
                t.close();
                Ok(pair)
            }))?
        } else {
            vec![]
        };
        let masters = levels(&mut o, "masterInfos")?;
        if let Some(t) = o.optional("tmplId") {
            t.require(
                t.nullable_string()?.is_none_or(str::is_empty),
                Data("require the selected character template"),
            )?;
        }
        o.ignore(Unused::Battle, &["showSpIllust"]);
        o.close();
        Ok(Self {
            member,
            token,
            placed,
            alias,
            hidden,
            initial,
            skill,
            talents,
            masters,
        })
    }
}
impl Presets {
    pub fn all(&self) -> impl Iterator<Item = &Preset> {
        self.characters
            .iter()
            .chain(&self.tokens)
            .chain(&self.placed)
    }
    pub fn read(
        level: &mut Object<'_>,
        rules: &Rules,
        prefabs: &PrefabData,
        members: &super::parameters::MemberTables,
    ) -> Result<Self> {
        let mut normal = level
            .optional("predefines")
            .filter(|v| !v.value.is_null())
            .map(Field::object)
            .transpose()?;
        // 4725BA4: only character cards are taken from the hard table.
        let mut hard = level
            .optional("hardPredefines")
            .filter(|v| !v.value.is_null() && rules.difficulty == 2 && rules.hard)
            .map(Field::object)
            .transpose()?;
        let list = |src: Option<&mut Object<'_>>,
                    name: &str,
                    instance: bool,
                    token: bool|
         -> Result<Vec<Preset>> {
            let Some(o) = src else { return Ok(vec![]) };
            every(
                o.get(name)?
                    .indexed()?
                    .map(|f| Preset::read(f, rules, instance, token, members)),
            )
        };
        let characters = list(
            hard.as_mut().or(normal.as_mut()),
            "characterCards",
            false,
            false,
        );
        let tokens = list(normal.as_mut(), "tokenCards", false, true);
        let placed = list(normal.as_mut(), "characterInsts", true, false);
        let devices = list(normal.as_mut(), "tokenInsts", true, true);
        if let Some(mut hard) = hard {
            hard.ignore(
                Unused::Native,
                &["characterInsts", "tokenInsts", "tokenCards"],
            );
            hard.close();
            if let Some(o) = &mut normal {
                o.ignore(Unused::Native, &["characterCards"]);
            }
        }
        if let Some(o) = normal {
            o.close();
        }
        let mut all = Self {
            characters: characters?,
            tokens: tokens?,
            placed: placed?,
        };
        all.placed.extend(devices?);
        for (key, board) in rules.extra_tokens() {
            let n = board.int("cnt").unwrap_or(1);
            if let Some(t) = all.tokens.iter_mut().find(|t| t.member.character == key) {
                t.initial = Some(t.initial.unwrap_or(0).wrapping_add(n));
                continue;
            }
            all.tokens.push(Preset {
                token: true,
                member: Member {
                    character: key.into(),
                    card: 0,
                    phase: 0,
                    level: board.int("level").unwrap_or(1),
                    favor: 0,
                    potential: 0,
                    skill: board.int("skill").unwrap_or(-1),
                    skill_level: board.int("skill_level").unwrap_or(1),
                    skin: None,
                    module: None,
                },
                alias: key.into(),
                placed: None,
                hidden: false,
                initial: Some(n),
                skill: None,
                talents: vec![],
                masters: vec![],
            });
        }
        for preset in all.all() {
            let _ = prefabs.graph(level.field.log, &preset.member.character);
        }
        Ok(all)
    }
}
