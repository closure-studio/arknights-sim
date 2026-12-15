use arknights_sim::{
    combat::{blocking::Blocking, buff::Modifier, skill::SkillCost},
    content::{
        operators::PROFILES,
        registry::{self, Kind},
    },
};
use serde_json::Value;
fn table(path: &str) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}
#[test]
fn registered_content_matches_linked_data() {
    let chars = table("data/excel/character_table.json");
    let skills = table("data/excel/skill_table.json");
    for p in PROFILES {
        assert_eq!(registry::kind(p.id), Some(Kind::Operator));
        assert_eq!(registry::operator(p.id).unwrap().skills, p.skills);
        let row = &chars[p.id];
        let list = row["skills"].as_array().unwrap();
        assert_eq!(list.len(), p.skills.len());
        let base: Blocking =
            serde_json::from_value(row["phases"][0]["attributesKeyFrames"][0]["data"].clone())
                .unwrap();
        assert!(base.block_cnt >= 0);
        for (slot, id) in list.iter().zip(p.skills) {
            assert_eq!(slot["skillId"], *id);
            let cost: SkillCost =
                serde_json::from_value(skills[*id]["levels"][0]["spData"].clone()).unwrap();
            assert!(cost.sp_cost >= 0);
        }
    }
    assert_eq!(registry::kind("trap_627_xb2amy"), Some(Kind::Device));
    assert!(registry::operator("trap_627_xb2amy").is_none());
    assert_eq!(
        chars["trap_627_xb2amy"]["name"],
        chars["char_002_amiya"]["name"]
    );
    let buffs = table("data/buff_table.json");
    let m: Modifier = serde_json::from_value(
        buffs["sluggish[inf]"]["attributes"]["attributeModifiers"][0].clone(),
    )
    .unwrap();
    assert!(m.value < 0.0);
}
