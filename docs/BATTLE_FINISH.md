# 普通单波结算

依据本地 dump/libil2cpp.so 的 ARM64 指令及 dump.cs 类型布局。文件 SHA-256 为 3df85c36080ba2456bdfb68cd9d1c8dcb998cbcf7f96618d5e925bde1fa92337。下列地址均为该版本 RVA。

| 入口 | 静态观察 |
|---|---|
| BattleController.SetLifePoint 0x2598874 | 0x25989F8 比较生命与零。非正时写入零，默认模式调用 OnPlayerLifeToZero。 |
| DefaultGameMode.OnPlayerLifeToZero 0x2BBF0AC | 0x2BBF13C 设置结果 2，跳转至 FinishGame。 |
| Scheduler._DoSpawn.MoveNext 0x28CE478 | 0x28CE6E8 检查 managedByScheduler，随后检查 _NotCountInTotal 和敌人虚方法。通过检查后，普通主波动作按 dontBlockWave 决定是否加入波次列表 +0xC0，均加入最终列表 +0xC8。 |
| Scheduler._NotCountInTotal 0x28965DC | 有效敌人键下，合并敌人数据 +0x40 与动作 +0x5F 的 notCountInTotal。 |
| Scheduler._CheckWaveNotFinish 0x289DDD0 | 检查波次列表大小和模式钩子。_DealWave 在 0x28CCF94 检查是否有下一波，末波走无超时等待。 |
| DefaultWaveHandler.WaitForPostDelay.MoveNext 0x28CB3E4 | 读取波次 +0x14 的 postDelay 并调用 WaitForFixedSeconds。 |
| Scheduler._CheckFinalNotFinish 0x289E034 | 检查最终列表、模式条件和 m_dictGameFinishBlocker。 |
| SchedulerDriver.OnSchedulerFinish 0x28CC61C | _IsAllFinished 成立后在 0x28CC718 设置结果 1，调用 FinishGame。 |
| BattleController.FinishGame 0x259D970 | 检查 isPlaying 和 alwaysWinWhenFinish。默认结果 1 表示胜利，2 表示失败。 |

## 模拟器边界

仅覆盖普通单波、单调度器、无额外阻塞器的场景。缺少 managedByScheduler 的旧输入默认受管理。未模拟敌人虚方法的特殊拒绝条件、额外分支、特殊模式或强制胜利。动作 2 和 5 仅计入计划时刻，不执行脚本。等待按模拟器 30 FPS 换算。敌人从状态移除即视为离场，不额外计入回收动画或协程切换。致命漏怪后停止当帧剩余战斗处理。实际客户端的同帧顺序和帧差尚未用运行记录校准。
