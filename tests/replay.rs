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
    // D1 serializes fragments, including spawn yields and completion polls.
    assert_eq!(frames.len(), 2626);
    // Zero wave pre-wait and first fragment poll each take one frame.
    assert_eq!(frames[151]["spawned"], 0);
    assert_eq!(
        frames[152]["enemies"]["1"]["pos"],
        serde_json::json!([2.0, 8.0])
    );
    assert_eq!(frames[2625]["leaked"], 11);
    assert_eq!(frames[2625]["life"], 9);
}
#[test]
fn main_00_02_empty_replay() {
    let rows = replay(&["--level", "data/levels/obt/main/level_main_00-02.json"]);
    let [state] = rows.as_slice() else {
        panic!("expected one terminal state")
    };
    // Frame 4256 follows simulator wait and gate rules. Client timing remains uncalibrated.
    assert_eq!(state["frame"], 4256);
    assert_eq!(state["result"], "win");
    assert_eq!(state["life"], 1);
    assert_eq!(state["spawned"], 14);
    assert_eq!(state["leaked"], 14);
}

#[test]
fn two_towers() {
    let args = ["orders.json", "--trace"];
    let frames = replay(&args);
    // D1 shifts the last kill, then the wave post-wait and final gate run.
    assert_eq!(frames.len(), 2090);
    assert!(frames == replay(&args));
    assert_eq!(frames[299]["cost"], 9);
    assert_eq!(frames[300]["cost"], 0);
    assert_eq!(frames[2089]["killed"], 11);
    assert_eq!(frames[2089]["life"], 20);
    assert_eq!(replay(&["orders.json"]), frames[2089..]);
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
