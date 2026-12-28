# 明日方舟离线战斗引擎

## 离线验证

```sh
cargo fmt --check && cargo clippy --locked --offline --all-targets -- -D warnings && cargo test --locked --offline
```

`cargo test` 只回放 `tests/references/` 中的几份录像。全部录像在仓库外，给出目录（可以是符号链接）和份数即可回放，任何一份失败时退出码为 1：

```sh
cargo run --release --locked --offline --example stage_replay -- data prefab_data <目录> <份数>
```
