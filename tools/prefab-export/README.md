# 预制体导出器

从明日方舟的资源包导出模拟器读取的 `prefab_data/`：预制体、动画烘焙和 Spine 时间轴。格式见 [docs/STAGE.md](../../docs/STAGE.md)「预制体数据」。

## 输入

| 输入 | 说明 |
|---|---|
| 安装包 | 官方 APK。优先从 `assets/AB/Android/` 读资源包；脚本类名取自其中的 MonoScript。 |
| 拉取目录 | 设备 `Bundles/` 下的文件，保持相对路径。必须有 `hot_update_list.json`；它的 `manifestName` 所指的 `.idx` 是资源索引，APK 中没有时也要拉取。 |
| `operators.txt`、`enemies.txt` | 要导出的干员 id 和需要动画的敌人 id，每行一个，排序且不重复。全部敌人和地块的预制体总会导出。 |
| 仓库的 `data` | 干员、技能、模组和敌人表，决定技能、模组部件和烘焙的键。 |

资源包列表由索引推出，不需要手工维护。每个包都按 `hot_update_list.json` 核对字节数和 MD5；`anon/*.bin` 的 MD5 是占位值，只核对字节数。

## 用法

在仓库根目录执行。依赖版本固定在 `requirements.lock.txt`，不符时拒绝运行。

```sh
python3 -m venv /tmp/prefab-venv
/tmp/prefab-venv/bin/pip install -r tools/prefab-export/requirements.lock.txt
/tmp/prefab-venv/bin/python tools/prefab-export/export.py <安装包> <拉取目录> <新目录>
python3 tools/prefab-export/check.py <新目录>/prefab_data
```

输出 `<新目录>/prefab_data` 和 `<新目录>/bundles.txt`（所读每个包的字节数和 SHA-256）。核对后替换仓库的 `prefab_data/` 和 `docs/evidence/stage/bundles.txt`，两者同一次提交。

只要几条记录时加 `--records <文件>`，文件每行一个 `类别/键`。`token/` 取自 `[uc]tokens`，包括召唤物和装置；不能把它们按 `character/` 搜包。测试用的 [tests/prefab_data](../../tests/prefab_data) 就是这样由 [tests/prefab_records.txt](../../tests/prefab_records.txt) 导出的，只供测试装配，不参加回放和普查：

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/export.py <安装包> <拉取目录> <新目录> --records tests/prefab_records.txt
```

要全部战斗资源时加 `--all`：所有敌人、干员、召唤物和装置、技能、模组、弹道、地块、全局 Buff、环境系统、动态能力，以及它们的皮肤、烘焙和骨架，不看两份名单。包括名字带 `#` 的资源；皮肤可能改变事件和挂点。缺包时照常导出其余记录，缺的包列为 `to pull`。

`globalbuff`、`envsystem`、`dynamicability` 三类目前只有导出和检查，`src/stage/prefab.rs` 还不能读取。

## 补导皮肤

已有不含 `#` 的全量导出及 `spine_mix.json` 时，在同版副本上追加。末尾可列单位 ID（召唤物需单列），不列就补齐其余包；同时补导 `#` 弹道。按原 `bundles.txt` 复核索引和共用包；新增包的字节数和 SHA-256 写入 `prefab_data/skin_bundles.txt`，摘要写入 `manifest.source`。不替换已有记录。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/skins.py <安装包> <拉取目录> docs/evidence/stage/bundles.txt <新目录>/prefab_data
python3 tools/prefab-export/check.py <新目录>/prefab_data
```

`skins/character/<单位>/<皮肤>.prefab` 与对应烘焙都以 `<单位>_<皮肤>` 为键，保留重复的单位 ID。干员取 `tmplId` 或 `charId`，皮肤取小写 `battleSkin.skinOrPrefabId`；召唤物取 `tokenSkinMap` 的 `tokenId` 和小写 `tokenSkinId`。无动画的 `EmptyAnimator` 没有烘焙或骨架。装置主题仍用 `skins/trap/` 下的文件名，不加单位前缀。动作索引只证明原键，不证明可选皮肤的 `_replaceEffectPairs` 目标；读取皮肤时必须另行核对替换。

## 单位动作特效

`actions.py` 只读同版的安装包、资源清单、索引和已有的全量导出。只生成 `actions/effect_index.json` 和来源摘要 `actions/sources.json`，不启用弹道等使用的全局索引。首次导出时 `actions/` 不存在；已有这两个文件时，同一命令只需列出要补的键。

默认增量。`--keys-file` 可和命令行混用（UTF-8，每行一键，保留空格和 `#`，忽略空行和重复键）。有拒收就列出原因，整批不写。进度发到标准错误，规则 SHA-256 只打印到标准输出。Linux 下用 `renameat2` 原子交换整个 `actions/`，请保持它是只含这两个文件的独立目录。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data --keys-file keys.txt 'common_ resistance_01'
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data --verify
```

增量核对来源，不证明当前 `inspect()` 仍会导出相同旧行。`--verify` 可带键或单独用，和 `--all`、`--skins` 一样重新解析本地所有已收录的包。改过 `inspect()`、`check.py` 或 `export.py` 后，集成前须备齐包跑一次 `--verify`。实测 21,751 键、606 包：补一键从约 30 分钟降至 19 秒，随机补 50 键 76 秒，单进程全量复核 7 分 19 秒。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data \
  akkord_skill_02_range_01 'common_ resistance_01' tomimi_skill_02_hit_02 pedro_skill_02_hit_01 \
  tuye_talent_01_end enemy_duspfr_2_Die_02 enemy_duspfr_2_Die_03 common_firedamage_hit bpipe_attack_02_hit
# 已有上面的导出时，从这里补导元素爆发特效。
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data \
  common_waterElementExplosion common_waterdamage_hit common_darkdamage_hit common_maniadamage_hit
# 补导随机组及链接特效；组的六个子键自动加入。
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data \
  trap_sglink_00 trap_sglink_01
# 补导弹道拖尾、背面切换和光环范围特效；背面子键已在索引中。
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data \
  archet_skill_03_trail archet_skill_01_start_02 enemy_lrmm_center_01 enemy_lrmm_range_01
# 按增益层数切换的多子特效，自动递归核验切换特效和每个候选。
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data common_061_numb_01
# 对局 15、62、63 的连线、高台范围和飞机特效。
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data \
  enemy_dsbish_C1_line_02 token_closur_ourbase_range_02 token_closur_ourbase_range_03 closur_skill_03_airplane_01
/tmp/prefab-venv/bin/python tools/prefab-export/test_actions.py
python3 tools/prefab-export/check.py <新目录>/prefab_data
diff -r prefab_data/actions <新目录>/prefab_data/actions
```

现有索引是在首次 `--all` 的结果上按键补导的。用扩展后的规则重跑 `--all` 可能收录更多键。`--all` 收集预制体导出和 `data/`（buff 表、`battle/`、`levels/`）里所有是特效键的字符串，连同子特效一起导出。只指定键时，遇到不能核对的特效就整批报错；`--all` 跳过它，在标准输出按原因列出，影响最多的在前。已有的行仍须原样重现，否则报错。旧版单进程约 80 分钟。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data --all data
```

`--skins` 收集所有可选（`#`）皮肤 `_replaceEffectPairs` 的非空目标，连同子特效一起补导；不能核对的同样跳过并列出，已有的行仍须原样重现。只重读拉取目录里有的包，所以可以只放这些目标所在的包、资源清单和索引。旧版单进程约 45 分钟。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/actions.py <安装包> <拉取目录> <新目录>/prefab_data --skins
```

有行只证明目标自身及其原键子特效的随机步骤。穿上皮肤后子特效也经过同一次替换（`TryHookEffect`，26E2484），所以读取皮肤时要逐对核对目标：没有行就拒绝，替换子键的目标有战斗随机步骤也要拒绝。

只在查包时转小写，键本身保留大小写和空格。白名单回退键 `common_empty` 和发射组件的子键自动加入，包括 `tuye_talent_01_end_02`。每项必须有唯一启用的根 `ParticleEffect`、`EmptyEffect`、`MapEffect`、`SimpleEffect` 或 `ProjectileEffect`（随机转角取自 `UnityEngine.Random`，33B7FD8）。根上另只允许 `FollowMountPoint`、`OnPlayAudioPlayer`、`SyncEffectScaleWithAuraRangeRadius`（只读光环半径，缩放特效）、`SwitchableBackEffect`（检查 `_backEffect` 子键）、`SwitchableRightEffect`（33AE8B0，检查 `_rightEffect`）、`YuS3EffectBehaviour`（33A4824，在所在行或列的每格创建 `_effectEachGrid`）、`YuS3EffectWithEdgeBehaviour`（33A56EC，按 33A6AE4 的顺序检查九个子键）、`SwitchableEffectByFaceDirection`（33ABF30，按 33AC570 的顺序检查上、下、左子键）、即时的 `OnPlayEmitter`、结束时发出全部子特效的 `OnFinishEmitter`（两者列表为空时什么都不创建，3398D10、3398264）、`RandomEmitter`、`LineEffectEmitterDynamic`、即时粒子根上的单个 `EmitterRandomGroup`（按原顺序保留候选，所有子键必须无战斗随机步骤）和 `Act38sideSwitchableEffect`（按类型和等级选择，导出全部候选子键）。`check.py` 的 `COSMETIC` 列出的组件只改画面，放在哪里都不影响结果。粒子、弹道特效、子特效和音效的延迟是 Unity 自己的协程（33807E0、33818AC、339859C），随机延迟和随机位置取自 `UnityEngine.Random`（9A1EA44、9A1EA6C），都不碰战斗的协程和随机数，所以允许。缺包、停用或未知的组件、环及闭包内的默认皮肤替换都拒绝。`[]` 表示整条链不消耗战斗随机数，不是资源缺失。`check.py` 对照来源键、组件、子键闭包和预制体路由；复核包摘要和组件位置须重跑导出。

`SwitchableMultiEffectByBuffStackCnt` 按层数取第一个满足比较条件的候选（33ADB4C–33ADC20），没有随机选择。索引按 `GatherEffects`（33AE01C）顺序收录非空的 `_switchEffect` 和 `_effects[].effect`；任一子键有战斗随机步骤就拒绝。

补导时先核对旧版来源和索引，再按资源索引核对每个键的归属包。资源版本、索引及重读包的字节数和 SHA-256 必须与记录一致。包完全缺失时只能保留已验证的旧行，不能据此新增键；增量还复用摘要一致的包，错版包报错。新旧键一起检查子键闭包、皮肤替换和白名单；重新生成的旧部分须与原文件逐字节相同才写入。

版本 `26-12-23-16-37-55-81331393`：首次 `--all` 导出 14,311 键，跳过 554 键；补导上述 12 键后共 14,323 键。`--skins` 补导可选皮肤的 6,760 个目标及其他单键后共 21,575 键，其中 92 个目标（60 个皮肤）不能核对，没有行。首次导出时拒绝最多的组件是 `SwitchableBackEffect`（180）、`SwitchableRightEffect`（37）、`PauseEffectWithAnimation`（32）、`CameraEffect`（23）和 `FollowTileHeight`（22）。`sources.json` 记录索引及各包的字节数、SHA-256、逐键组件和直接子键；不含素材。

## 补导场景高台高度

在同版、尚未补导场景高度的全量导出上运行。场景目录下保留 `scenes/.../level_x/level_x.ab` 路径，可与资源清单分开放置。

```sh
/tmp/prefab-venv/bin/python tools/prefab-export/scene_heights.py <场景目录> <拉取目录>/hot_update_list.json data/levels <新目录>/prefab_data
/tmp/prefab-venv/bin/python tools/prefab-export/test_scene_heights.py
python3 tools/prefab-export/check.py <新目录>/prefab_data
```

逐包核对资源版本、大小和 MD5，按 `Map._tiles` 的引用顺序与关卡倒序行逐格比对。低地高度和 `_locateHeightOffset` 必须为零，所有高台的 `_height` 必须一致。`scene_heights.json` 保存资源版本、关卡、包名、MD5 和高度的 binary32 位型，`manifest.json` 的 `sceneHeights` 保存文件摘要。`Tile.Init`（2986ED4）用烘焙高度；缺记录的关卡沿用地图配置。直接调用 `Map.GetTileHeight` 的弹道仍使用地图配置。

## 补导骨架混合时长

`python mixes.py <APK 或仅含同版 MonoScript 的 zip> <Bundles 目录> <原导出的 bundles.txt> <prefab_data 目录>`

仅新建 `spine_mix.json`。按原清单及 `bundles.txt` 校验资源版本、包 SHA-256、CAB、SkeletonDataAsset 的 pathID 和既有 spine 记录摘要。`defaultMix` 和有向动画对的 `duration` 均保留 binary32 位型；名称取骨架动画名，重复对取最后一项，显式零不省略。没有原包的骨架按包列入 `unavailable`，不能据此认定时长为零。原 `_mixSettings` 的 `zeroMixBundles` 证明不变。

## MeshAnimator 的 legacy 片段

在已有同版全量导出上补充，要求输出中还没有 `legacy/`。只写 `legacy/clips.json` 和来源包清单 `legacy/sources.json`，不改基础导出或 `bundles.txt`。例如从仓库重现：

```sh
mkdir -p <新目录>/prefab_data
cp -a prefab_data/{manifest.json,schema.json,scene_heights.json,unread.json,character,enemy,token,skin,skill,module,projectile,tile,envsystem,globalbuff,dynamicability,spine,bake,actions} <新目录>/prefab_data/
/tmp/prefab-venv/bin/python tools/prefab-export/legacy.py <安装包> <拉取目录> <新目录>/prefab_data
python3 tools/prefab-export/check.py <新目录>/prefab_data
diff -r prefab_data/legacy <新目录>/prefab_data/legacy
```

沿 `MeshAnimator._animation` 取 `Animation.m_Animation` 和 `m_Animations`。派生类 `MeshChangeableAnimator` 只多了切换渲染器（26B6D88），片段表与基类相同（26B68A4），一并导出。没有曲线的片段按零时长、零路径保存。本地引用按包名，外部引用只在索引所列依赖内按实际 CAB 匹配，均再核对有符号 pathID。缺包时只记引用，不用同名或同 pathID 的别包替代。支持无事件、未压缩的 legacy Transform 曲线，另计入 `Renderer.m_Enabled` 浮点曲线的首末键时间（不移动挂点）；路径以 Animation 所在节点为根，保存全部 Transform 路径和显式挂点、首个活跃 Renderer 的祖先（含自身）的关键帧。来源清单记录用到的包和索引摘要；`check.py` 独立检查引用闭包、摘要和曲线结构，核对原始数值需重导。

## 补齐缺失的包

安装包和拉取目录都没有正确版本的包，逐行报为 `to pull: <包名> (<字节数> …)`。缺少所选记录的包时不写任何输出。只缺敌人骨架时照常导出，并在 manifest 的 `absent` 中列出。

`pull.py` 把 `export.py --all` 需要的包一次拉齐，给出 `prefab_data` 目录时还包括全部特效和旧动画的包：先在测试服务器上 `adb pull` 到临时目录（设备没有下载的，从设备上已装的安装包里取），再用 12 条 `rsync` 并行取回，最后删掉临时目录。对设备只读。已有的包跳过，中断后重跑即可；设备上没有或版本不对的列为 `still missing`。拉取目录里的资源清单和索引会换成设备当前的版本。需要本机有 `sshpass` 和 `rsync`，服务器地址和密码从环境变量读取：

```sh
(set -a; . /root/closure-hook/.env; set +a
 /tmp/prefab-venv/bin/python tools/prefab-export/pull.py <安装包> <拉取目录> prefab_data)
```

只缺几个包时也可以手工拉，只用 `adb pull`，不写设备：

```sh
remote=/sdcard/Android/data/com.hypergryph.arknights/files/Bundles
mkdir -p "<拉取目录>/$(dirname "<包名>")"
adb -s <设备> pull "$remote/<包名>" "<拉取目录>/<包名>"
```

设备上有些包的文件名不带哈希，例如 `enm_art_3.ef56cc.ab` 存为 `enm_art_3.ab`。这时去掉哈希再拉取，保留设备上的文件名即可。

## 检查

- `export.py`：所选的键都须有记录；引用都须落在本包或外部文件；投射物按字段名和按字符串两种选法须一致；所读包内的全部烘焙和 `.skel` 都须能解析，`.skel` 还须恰好读到末字节。
- `check.py`：不使用导出器代码。核对摘要和文件清单、每个值与类型树、每个引用，并把烘焙事件与 `.skel` 的事件键逐位比较。部分 `#` 皮肤有挂点但所有面的烘焙事件表都为空；这种情况下单列只在 `.skel` 有事件的片段数，不填补烘焙数据。非空表仍要求逐项相同。
- 确定性：用不同的 `PYTHONHASHSEED` 导出两次，`diff -r` 应无输出。

| 文件 | 内容 |
|---|---|
| `export.py` | 选取、层级和记录编码 |
| `bundles.py` | 资源索引、读包和核对、LZ4 变体、脚本类名 |
| `bake.py`、`skel.py` | 烘焙 FlatBuffer 和 Spine 3.8 二进制骨架 |
| `check.py` | 独立检查 |
| `pull.py` | 经测试服务器从设备拉包 |
