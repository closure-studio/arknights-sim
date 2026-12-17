# 战斗固定步长

Android **2.8.01**（220）实测每帧 0.03333330154418945 秒。`src/engine/battle.rs` 的 `FIXED_DELTA_TIME_FP` 与实测一致。

## 构建与方法

Android 12 ARM64，Unity 2021.3.39f1，Frida 17.23.3，ArkHook `921fb54`。`libil2cpp.so` 的 SHA-256 为 `5fc9093352c4d1aa83c8183a374360cdad7a38270ec4ab8455e4abbf72789c34`。

登录前，探针从 IL2CPP 运行时元数据解析字段和方法，挂钩步长写入、初始化和战斗时钟相关函数。以 `ResetAll` 返回时的零帧、零时间为起点，每次 `OnTick` 返回都核对步长与常量是否一致、帧号是否加一、FP 原始值是否加上当前步长，以及浮点时间是否按 float32 逐帧相加并舍入。

## 实测结论

| 问题 | 结果与依据 |
|---|---|
| Q1. 固定步长是否为 `0x3D088880`？ | 是。首次进入主页时 `Time.fixedDeltaTime` 为 `0x3D088880`。静态构造后 `GlobalConsts.FIXED_DELTA_TIME_FP` 为 143165440，各进程首次 `ResetAll` 将 `s_deltaPlayTimeFP` 从 0 设为 143165440。8 局开局和结束时均保持该值。 |
| Q2. 登录或战斗是否通过所监测的入口改写步长？ | 未观察到。Unity 的 `Time.set_fixedDeltaTime`、对应 icall、Lua setter、`ReqChangeDeltaTimeFPInStepMode` 和 `RestoreDeltaTimeScale` 的调用次数均为 0。 |
| Q3. 帧号和两种累计时间是否逐帧吻合？ | 是。5 局回放和 3 局预热共 39,200 次 `OnTick` 返回，偏差 0 次。每局 `Final` 均为 `ticks=frame`、`mismatches=0`、`changed=0`。 |
| Q4. 倍速是否改变步长？ | 本次 2× 和 32× 的步长相同。32× 组在第 16 帧从 2× 切到 32×。同一回放的终帧相差 77 帧，原因未明。 |

## 逐局终值

各进程先用 FastLoad/manual 预热一局。正式回放中，FastLoad 用手动推进，StandardLoad 用 FixedUpdate。日志链接指向各局的 `Final`。

| 日志 | 关卡 | 终帧 | FP 原始值 | float32 位模式 |
|---|---|---:|---:|---|
| [FastLoad](evidence/clock/fast.log#L24) | `main_01-07` 预热 | 3978 | 569512120320 | `0x43049961` |
| [FastLoad](evidence/clock/fast.log#L42) | `pro_b_2` | 6843 | 979681105920 | `0x43641E9A` |
| [FastLoad](evidence/clock/fast.log#L60) | `wk_kc_6` | 5834 | 835227176960 | `0x43427AA1` |
| [FastLoad](evidence/clock/fast.log#L78) | `wk_fly_5` | 6060 | 867582566400 | `0x434A0393` |
| [StandardLoad 32×](evidence/clock/standard32.log#L24) | `main_01-07` 预热 | 3978 | 569512120320 | `0x43049961` |
| [StandardLoad 32×](evidence/clock/standard32.log#L47) | `sub_03-3-1` | 4303 | 616040888320 | `0x430F6F4E` |
| [StandardLoad 2×](evidence/clock/standard2.log#L24) | `main_01-07` 预热 | 3978 | 569512120320 | `0x43049961` |
| [StandardLoad 2×](evidence/clock/standard2.log#L45) | `sub_03-3-1` | 4226 | 605017149440 | `0x430CDE19` |

## 共同检查点

8 局在以下各帧的实测值均与逐帧累加结果一致。

| 帧号 | FP 原始值 | float32 位模式 |
|---:|---:|---|
| 1 | 143165440 | `0x3D088880` |
| 2 | 286330880 | `0x3D888880` |
| 30 | 4294963200 | `0x3F7FFFF0` |
| 31 | 4438128640 | `0x3F84443C` |
| 300 | 42949632000 | `0x411FFFD8` |

## 观测边界

- 静态 dump 与运行时实测均来自 **2.8.01**。dump 是进程内存映像，探针解析到的方法地址与静态 RVA 一致。
- 未观测到 IL2CPP 初始化时的 `Time.fixedDeltaTime`，无法排除挂钩前的调用或所挂函数之外的直接写入。
- 最长一局到第 6843 帧，未测到第 7447 帧。
- 三批回放均完成，失败记录为 0。采集命令均因回放结束后 ADB 截图超时而退出，退出码为 1。
