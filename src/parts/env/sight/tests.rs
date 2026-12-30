use super::*;
use crate::read::Log;
use crate::stage::{AssetKind, prefab::shipped::LEVEL_INPUTS};
use serde_json::json;
use std::path::Path;

#[test]
fn invalid_mask_and_status_identify_the_shipped_field() {
    let data = GameData::open(Path::new("data")).unwrap();
    let p = &*LEVEL_INPUTS;
    let effects = &mut Effects::default();
    let bb = &Blackboard::default();
    let mut load = Load {
        key: "env_005_mainline12_sightSystem",
        ability: None,
        data: &data,
        p,
        effects,
        bb,
    };
    for (class, field) in [
        ("EnvTileInfoMaker", "tileInfoMask"),
        ("Mainline12SightManager", "_notViewed"),
    ] {
        let err = Log::load(|log| {
            let (file, scripts) =
                p.scripts(log, AssetKind::EnvSystem, "env_005_mainline12_sightSystem")?;
            let mut fields = scripts
                .iter()
                .find(|s| s.name == class)
                .unwrap()
                .fields
                .clone();
            if class == "EnvTileInfoMaker" {
                fields["_maskSettings"][0][field] = json!([16]);
            } else {
                fields[field] = json!(false);
            }
            let mut o = Field::root(log, file, &fields).object()?;
            if class == "EnvTileInfoMaker" {
                maker(&mut o, &mut load)?;
            } else {
                sight_manager(&mut o, &mut load)?;
            }
            Ok(())
        })
        .unwrap_err()
        .to_string();
        assert!(err.contains(field) && err.contains("env_005"), "{err}");
    }
}
