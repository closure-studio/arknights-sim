# 明日方舟离线战斗引擎

`arknights-sim` 是用 Rust 编写的明日方舟离线战斗引擎。本次提交已移除旧原型的关卡加载、回放、命令行工具和战斗逻辑。当前库仅保留文档注释。

引擎将依据原生客户端的逆向分析证据从零重写。P0 从定点数、时钟、随机数和帧调度开始，详见 `BATTLE_ENGINE_OVERVIEW.md` 第十一节。

原生结算时序的实测记录见 [docs/BATTLE_FINISH.md](docs/BATTLE_FINISH.md)，SO 静态分析资料位于 `/root/closure-hook/dump`。

## 离线验证

```sh
cargo fmt --check && cargo clippy --locked --offline --lib -- -D warnings && cargo build --locked --offline --lib
```
