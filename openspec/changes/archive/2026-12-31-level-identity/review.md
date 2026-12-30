# 审查记录

## 场景对照

| 规格 / 需求 / 场景 | 测试 |
|---|---|
| levels / 维度类型的全部字段 / 读官方 jar 里的下界 | `crates/world/tests/scenario/levels.rs`：`official_nether` |
| levels / 维度类型的全部字段 / 读官方 jar 里的主世界和末地 | 同上：`official_overworld`、`official_end` |
| levels / 维度类型的全部字段 / 引擎自带的主世界和 jar 里的一样 | 同上：`builtin_overworld_matches_official` |
| levels / 维度类型的全部字段 / 少字段、超范围 | 同上：`bad_fields_are_refused`、`every_required_field_is_required`、`height_is_at_most_2048` |
| levels / 世界知道自己的维度 / 新建的世界、厚平地 | `crates/client/src/scenario_world_generator.rs`（:448、:462） |
| levels / 世界知道自己的维度 / 发出去的维度 | `crates/server/tests/scenario/player_state.rs`：`出生信息里是世界的维度`、`重生的包里是世界的维度`；`login` 用同一份 `spawn_info` |
| levels / 几个世界的实体不重号 / 两个世界轮流生成 | `crates/sim/tests/scenario/levels.rs`：`mobs_spawned_in_turn_count_together` |
| levels / 几个世界的实体不重号 / 读档放回来的也不重 | 同上：`restored_mobs_do_not_collide_and_stay_leashed` |
| levels / 几个世界的实体不重号 / 掉落物和物件 | `crates/game/tests/scenario/levels.rs`：`drops_do_not_collide`；sim 的 `frames_do_not_collide` |
| mod-server-data / 挂在服务器上的数据 / 三个场景 | `crates/sim/tests/scenario/mod_server_data.rs`，测试名和场景名一样 |
| mod-server-data / 服务器上的数据随存档保存 / 两个场景 | `crates/client/src/scenario_mod_server_data.rs`，测试名和场景名一样 |
| mod-server-data / 共用的模组数据在服务器上 / 背包的内容 | `mods/sophisticatedbackpacks/tests/scenario/mod_server_data.rs` |
| mod-server-data / 共用的模组数据在服务器上 / 传送点和工具包 | `mods/ftbessentials/tests/scenario/essentials.rs`：`路径点和套件记在服务器上` |
| mod-server-data / 共用的模组数据在服务器上 / 别的世界走刻不关这个世界的电脑 | `mods/cc_system_devices/tests/scenario/mod_server_data.rs` |
| mod-server-data / 模组问得到维度 / 两个场景 | `crates/client/src/scenario_mod_server_data.rs`：`每一种上下文`、`加载保存卸载` |

## 源码对照

### 第 1 组（维度类型）

对照 `DimensionType.java`、`CardinalLighting.java`、`IntProviders.java`、`ServerPlayer.createCommonSpawnInfo`、`PlayerList`，看的是 CI 快照 `cc90f6c9d`。

| 意见 | 处理 |
|---|---|
| 可缺省的字段写成 `null`，原版当没写，这里报错 | 采纳，改了，加单元测试 |
| `height` 写 `256.0` 报错，`monster_spawn_light_level` 写 `7.0` 却收，原版都收 | 采纳，整数字段收没有小数部分的数 |
| `trapezoid` 的 `max - min` 会溢出，调试版崩（老代码，现在能从维度类型的 JSON 走到） | 采纳，溢出时报错 |
| `default_clock` 有没有登记没查，没写进偏差 | 采纳，写进 `from_json` 的注释 |
| `DimensionType::new` 不查 `min_y + height` ≤ 2032 | 不改：`rmc:tall` 就到 2047；写进注释 |
| `login` 不带上一个游戏模式 | 本变更之前就这样，要连存档一起做，记进 `debt.md` |
| `is_flat` 在原版是整个服务器一个值，看主世界的生成器 | 现在只有一个世界，一样；写进 `debt.md`，`level-set` 做 |

## 先失败再通过的证据

| 组 | 没有实现时（CI 运行） | 有实现时 |
|---|---|---|
| 1 | 52718846142：新写的 13 条失败，别的照过 | 52721779513 两个 job 全过 |
| 2 | 52721591224：新写的 5 条失败，别的照过 | 同上 |
| 3、4 | 52724192693：新写的 9 条失败，别的照过 | 52724685857 两个 job 全过 |

两处测试守不到的，审查时要看代码：

- `scenario_mod_server_data::加载保存卸载` 查了次序和维度，但是没见过它失败：没有实现的那次也通过，因为只有主世界，占位的写法给的也是主世界。
- `LevelCtx::dimension()`、`BlockView::dimension()` 没有场景直接调。

## 统一审查

### 第 1 轮（`80f9ffb87..e8282e4f2`）

| 谁 | 意见 | 处理 |
|---|---|---|
| 功能 1、稳定性能 6 | 没有玩家的世界里，生物受伤、死亡、掉落的事件给出的维度是主世界：`hs.world` 只在有玩家时更新 | 采纳：`Mobs::set_dimension` 一起换，加场景测试。第一次走刻之前的记进 `debt.md` |
| 功能 2 | 电脑的事和声音等自己的世界、时钟只跟主世界走，没有测试 | 采纳：加单元测试和场景测试；人只听见同维度的那处记进 `debt.md` |
| 功能 3a、3b、3d，稳定性能 3 | 电脑的目录、传送点没有维度、客户端那份 `Level`、停走的世界里的电脑，只有一个世界时没事，后面会出错 | 记进 `debt.md`，写明归哪个变更 |
| 功能 3c | 口袋电脑的定位报的维度写死主世界 | 采纳：`jobs.rs` 的两处用电脑自己的维度；电脑线程里的那处记进 `debt.md` |
| 功能 4、稳定性能 1 | 旧存档的背包、升级卡会认到别的背包、别的卡上，自动熔炼卡还会越界崩掉 | 不写兼容：用户定过开发阶段旧存档可以不能用，而且 `level-set` 以后旧世界整个打不开。`proposal.md` 和合并说明写明会串、会崩 |
| 功能 5、6 | 几处注释还说挂在世界上；四处逗号后面少空格 | 采纳 |
| 稳定性能 2 | `Level::new` 每次新建维度类型，事件里试放方块时也临时建 `Level` | 采纳：主世界的那份只建一次 |
| 稳定性能 4 | 旧存档里挂在世界上的背包、传送点一直留着、一直重写 | 不改：只有旧存档有，理由同上 |
| 稳定性能 5 | `IntProvider` 取样时仍可能溢出 | 老代码，维度类型的这个字段还没人取样，记进 `debt.md` |

改完的 `bbc78e41f` CI 两个 job 全过（52734463737）。变异检查，别的测试照过：

- 事件里的维度不换、时钟跟着每个世界走（52734581633）：`没有玩家的世界里生物受伤`、`radar_waits_for_the_level_of_the_computer` 各自失败，后一条停在"别的维度走了 40 刻不应醒"。
- 电脑的事不分世界（52734718294）：`work_waits_for_the_level_of_its_computer`、`radar_waits_for_the_level_of_the_computer` 失败，后一条停在"主世界走的时候不应有结果"。

### 第 2 轮（`e8282e4f2..bbc78e41f`，功能和稳定性能一起看）

没有要改实现的意见，通过。

| 意见 | 处理 |
|---|---|
| 口袋电脑报自己的维度没有测试 | 采纳：加单元测试 `pocketloc_tells_the_dimension_of_the_computer`，两条路都查 |
| 没有玩家的世界里，生物的事件给出的时间、天气是旧的 | 老代码；记进 `debt.md`，`level-set` 做 |
| 雷达的场景里两处"没有发生"靠固定刻数等 | 不改："没有发生"没有条件可以等；机器太慢时只会漏掉错的实现，不会让对的失败。分世界的那一处另有不看时间的单元测试 |
| `sophisticatedbackpacks/src/lib.rs` 注释少一个空格 | 采纳 |

## 全量测试

`7095ea257`（合了 main `6a3a7e896`）：

- CI 两个 job 全过（52736461994）。
- 本机那一半：第一遍只有 `--test integration` 这一步失败，36 条都是 `jar_compat_bridge*`，原因是新 worktree 没有 `run/java-home.txt`，编出来的程序不带兼容桥的 Java 那一半。补上文件、`cargo clean -p jvmbridge` 后用同一条命令重跑这一步，71 条全过；别的步骤第一遍就过了。

合了 main `d071431c1`（酿造台、制图台）以后的 `dc54a2323`：CI 两个 job 全过（52765729258）；本机那一半 209 条全过。

## 端到端

CI 编的 release 客户端和服务器（`7095ea257`），`--offscreen --preset 上次`，装精妙背包、FTB Essentials、方块电脑，用 `--ui-test script:` 走真实输入。没有会动的东西要看，都是单张；每张都看过。之后合进来的只有酿造台和制图台，没有重拍。

| 怎么跑 | 图 | 核对的点 |
|---|---|---|
| 单人（服务端在自己的线程，默认选项），平坦的新世界 | 6 张 | 背包放下、打开；7 颗钻石放进去，走开 20 格回来再开还在；`/setwarp mine` 后 `/listwarps` 列出「mine: 20m 之外」，`/warp mine` 传回背包跟前；电脑放下时屏幕是黑的，打开后出 CraftOS 提示符 |
| 同一个单人世界，正常退出，新开一个客户端读存下来的世界 | 5 张 | 传送点还列着、传得回去；背包里还是 7 颗钻石；电脑自己开机、屏幕上有提示符，能打开 |
| 专用服务器（平坦世界，单独的进程） | 6 张 | 同第一行 |
| 同一个服务器 `stop` 后重开，客户端重新连 | 5 张 | 同第二行 |

- 脚本退出码是 0 不算通过：服务器那一遍第一次跑完也是 0，看图才发现玩家还不是管理员，命令全被拒绝，什么都没试到；改成进来以后再给管理员，重跑才算数。
- 拿本变更开始时的 main（`f0070050c`）跑过同一份单人脚本的初稿：关背包以后接着按 E 会开着物品栏，两边一样，不是本变更引起的，是脚本多按了一次。

## 合回

合了 main `43c50c59d`（附魔、协议版本分大小）的 `d12154c20`：CI 两个 job 全过（52797238088），本机那一半 209 条全过。之后只改了文档。

中间一次（`038660cc4`，CI 52781627583）只有 `scenario_mod_gaps::坐家具` 失败：点一下凳子没坐上。不带本变更的 `392613664` 压慢了跑也会这样失败（6 次里 1 次），不是本变更引入的；原因没查出来，村民那条线在查。重跑那个 job 全过，合了新 main 后又全过。
