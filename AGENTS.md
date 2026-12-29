当前repo是arknights的战斗模拟器。
游戏数据文件:/root/closure-hook/ArkHost/ArknightsGamedataPure
so静态文件分析目录:/root/closure-hook/dump
交叉验证arkhook目录: /root/closure-hook/ArkHook
使用ArkHook的feat/battle-recording分支进行作战录像录制
环境变量，例如测试redroid ip地址:/root/closure-hook/.env

## 验证

- 迭代时只跑相关检查或测试。检查编译用 `cargo check --all-targets`，需要构建产物时才用 `cargo build`。
- 关卡测试按模块筛选，例如验证回放：`cargo test --locked --offline --test stage_cases stage_replay::`。
- 交付前执行 [README.md 的离线验证](README.md#离线验证)（格式、Clippy、全量测试）。仅改文档可跳过。
