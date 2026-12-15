use serde_json::Value;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_arknights-sim"))
        .args(args)
        .output()
        .unwrap()
}
fn replay(args: &[&str]) -> Vec<Value> {
    let output = run(args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .map(|v| v.unwrap())
        .collect()
}
#[test]
fn offline_batch() {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new(env!("CARGO_BIN_EXE_arknights-sim"))
        .args(["--batch", "/dev/stdin"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(
            br#"[
        {"seed":0,"squad":[],"timeline":[]},
        {"seed":1,"squad":[],"timeline":[{"frame":0,"deploy":{"slot":0,"row":1,"col":5}}]}
    ]"#,
        )
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let rows: Vec<Value> = serde_json::Deserializer::from_slice(&output.stdout)
        .into_iter()
        .map(|v| v.unwrap())
        .collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["state"]["leaked"], 11);
    assert_eq!(rows[1]["error"], "unknown squad slot");
}
#[test]
fn empty() {
    let frames = replay(&["--trace"]);
    // Five preview pairs, two info items and a story shift the last leak to 2635, then retention adds 30.
    assert_eq!(frames.len(), 2666);
    // Story, two previews and info each yield before the first spawn.
    assert_eq!(frames[155]["spawned"], 0);
    assert_eq!(
        frames[156]["enemies"]["1"]["pos"],
        serde_json::json!([2.0, 8.0])
    );
    assert_eq!(frames[2665]["leaked"], 11);
    assert_eq!(frames[2665]["life"], 9);
}
#[test]
fn main_00_02_empty_replay() {
    let rows = replay(&["--level", "data/levels/obt/main/level_main_00-02.json"]);
    let [state] = rows.as_slice() else {
        panic!("expected one terminal state")
    };
    // Six preview pairs and a story shift the last leak to 4266, visible to the final gate at +30.
    assert_eq!(state["frame"], 4296);
    assert_eq!(state["result"], "win");
    assert_eq!(state["life"], 1);
    assert_eq!(state["spawned"], 14);
    assert_eq!(state["leaked"], 14);
}

#[test]
fn unsupported_checkpoint_reports_only_the_level_error() {
    let output = run(&["--level", "data/levels/obt/main/level_main_00-03.json"]);
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert_eq!(stderr, "Error: \"unsupported checkpoint\"\n");
}

#[test]
fn malformed_stage_table_reports_the_filename() {
    use std::fs;

    let root = std::env::temp_dir().join(format!("arknights-sim-stage-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    fs::create_dir(root.join("levels")).unwrap();
    fs::create_dir(root.join("excel")).unwrap();
    let level = root.join("levels/x.json");
    fs::copy("data/levels/obt/main/level_main_00-02.json", &level).unwrap();
    fs::write(root.join("excel/stage_table.json"), "{").unwrap();

    let output = run(&["--level", level.to_str().unwrap()]);
    fs::remove_dir_all(root).unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("stage_table.json"), "{stderr}");
}

#[test]
fn two_towers() {
    let args = ["orders.json", "--trace"];
    let frames = replay(&args);
    // The expanded queue shifts the last kill to 2099, visible to the final gate at +30.
    assert_eq!(frames.len(), 2130);
    assert!(frames == replay(&args));
    assert_eq!(frames[299]["cost"], 9);
    assert_eq!(frames[300]["cost"], 0);
    assert_eq!(frames[2129]["killed"], 11);
    assert_eq!(frames[2129]["life"], 20);
    assert_eq!(replay(&["orders.json"]), frames[2129..]);
    for (i, f) in frames.iter().enumerate() {
        assert_eq!(f["frame"], i);
        assert_eq!(
            f["spawned"],
            f["leaked"].as_u64().unwrap()
                + f["killed"].as_u64().unwrap()
                + f["enemies"].as_object().unwrap().len() as u64
        );
    }
}
