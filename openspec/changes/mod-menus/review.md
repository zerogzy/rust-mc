# 审查记录

冲刺期间不派审查子代理（`docs/冲刺.md` 临时例外），主代理做完后自查一次。

## 场景对照表

测试文件简写：

- 「sim 菜单」= `crates/sim/tests/scenario_mod_menus.rs`
- 「client 菜单」= `crates/client/src/scenario_mod_menus.rs`
- 「sim 实体」= `crates/sim/tests/scenario_mod_block_entity.rs`
- 「client 实体」= `crates/client/src/scenario_mod_block_entity.rs`
- 「渲染器」= `crates/client/src/scenario_mod_block_entity_renderer.rs`
- 「能力」= `crates/sim/tests/scenario_mod_capabilities.rs`
- 「试点」= `mods/mcwfurnitures/tests/scenario_mod_menus_pilot.rs`
- 「试点 jar」= `mods/mcwfurnitures/tests/jar_menu_texture.rs`

测试函数名就是场景名。

### mod-menus（32 个场景）

| 需求 | 场景 | 测试 |
|---|---|---|
| 注册菜单类型 | 注册成功、名字重复、玩家格子编号超出 | sim 菜单 |
| 方块打开自己的菜单 | 右键打开、放进去的东西写回 | client 菜单 |
| | 开关回调、没有方块实体不打开 | sim 菜单 |
| 格子的规则 | 不收的放不进去、每格上限 | client 菜单 |
| Shift 点击按菜单的搬法 | 容器搬到玩家、按东西分流、搬不动就不动 | client 菜单 |
| 注册界面 | 默认的位置、界面大小和居中、没有注册界面的菜单、重复注册界面 | client 菜单 |
| 方块实体每刻回调 | 每刻一次、挖掉就停、没有回调的不受影响 | sim 实体 |
| | 读档后接着走 | client 实体 |
| 方块实体自己的数据随存档 | 存下再读回来、旧存档没有数据 | client 实体 |
| | 换方块就没了 | sim 实体 |
| 自定义名字 | 放下后标题是名字、名字随存档 | client 实体 |
| | 写明的掉落带名字 | `crates/sim/tests/scenario_mod_block_entity_name.rs` |
| 方块实体渲染器 | 每个方块实体调一次、太远不画 | 渲染器 |
| 试点 Macaw 家具的菜单和界面 | 菜单类型照 jar、Shift 点击照 jar、柜台还是三排箱子 | 试点 |
| | 界面和贴图 | 试点 jar |

### mod-capabilities（21 个场景）

| 需求 | 场景 | 测试 |
|---|---|---|
| 漏斗存取模组容器 | 往下放进容器、从容器里抽、满了放不进、没登记的不是容器的不能存取 | 能力 |
| 登记物品能力 | 按面查处理器、没登记的查不到、先登记的优先、类型不存在 | 能力 |
| 处理器的放和抽 | 放到上限为止、不同的东西放不进、抽出 | 能力 |
| 漏斗和投掷器用能力 | 漏斗放进处理器、漏斗从处理器抽、没有方块实体的方块、投掷器放进处理器 | 能力 |
| 比较器读模组方块 | 按容器算、按处理器算、漏斗放进去后更新、没有信号的方块照旧 | 能力 |
| 试点 Macaw 家具的柜台 | 漏斗放进柜台、比较器读到 0 | 试点 |

## 自查（2026-12-24）

通读了 `git diff origin/main...HEAD`，按“会崩的、坏存档的、展示看得出来的”三类找：

- **改掉**：每刻循环的兜底分支会删掉方块实体。前面的模组回调若在同一轮里把后面某一格换成箱子，那个新箱子的方块实体会被一起删。改成只在这一格不带方块实体时才删（`level.rs` 的 `block_entities`）。
- **改掉**：`Cmd::SetBlockEntity` 摆模组方块时，给的格子数可能和类型对不上，漏斗按下标取格子会越界崩溃；也可能没带自己的数据。放之前由 `block_entity::fit` 配齐。
- **改掉**：注释里的 `dropperInsertHook` 是旧版 NeoForge 的名字，26.3 是 `DropperBlock` 的补丁直接调 `ItemUtil.insertItemReturnRemaining`。
- **看过没问题**：`Inside.extra` 可省略，旧存档读得出来；空表不写，已有方块的存档内容不变；没有模组注册渲染器时每帧只多一次判断；`Kind::Mod` 的新分支都排在原有的种类之后。
- 比较器的两种算法（容器对所有格子求平均、处理器只对有东西的格子求平均）和 `ResourceHandlerUtil`、`AbstractContainerMenu` 对过。

jar 数值抽查：`example_chest` 的 63 格位置、`quickMoveStack` 的两段区间、贴图名和 256×256 与字节码、jar 里的 PNG 对过（贴图由 `jar_menu_texture` 守着）。

测试写错改过的（都还没提交过）：「写明的掉落带名字」原来没给测试方块配战利品表，改成用假 jar 配上，断言没变；client 的「不收的放不进去」末尾的对照段被算成双击，改成隔一次点击，规格要求的断言没变。

## 全量测试和端到端（2026-12-24）

提交 `46a94e0`（已合进 `mod-item-actions`、`mod-config-commands`）：CI 那半（运行 51577269750）通过；本机那半 `tools/ci/test.ps1 -Local` 全部通过，42 个测试程序 0 失败。

合并 `mod-item-actions` 时 git 没报冲突、但编译不过：它的 `Used::open` 按旧类型用 `Edits::open_menu`。改成带 `Menu`（`b6e19e3`），物品的右键处理里也能打开模组菜单。合并提交 `3081e91` 单独编译不过，因为已经推送，没有改写；CI 在它上面是失败的，后面的提交都过。

端到端用 `46a94e0` 的 release 客户端（20:57 编），截图逐张看过：

| 视图 | 看到的 |
|---|---|
| `mod-menus-play:hopper` | 柜台界面第 1 格有圆石 ×5，漏斗 32 刻搬空，快捷栏的圆石没了 |
| `mod-menus-play:menu` | `example_chest` 的界面：贴图、标题、27 格和物品栏都在位置上，三样东西画在格子里 |
| 展示清单 16 个视图 | 全部退出码 0，动作日志出错 0 处，画面和展示清单的内容对得上 |

展示清单里两处看着怪的不是这次改出来的：`6-carry-*`、`7-penguin-show` 前面漂着的草方块是测试视图自己生成的掉落物（`mod-client-render` 的 `review.md` 记过）；`3-appleskin-tip` 物品栏里 30 个沙子只有数字没有图标，用 main `28fea1c` 的客户端跑同一个视图也一样，记进 `debt.md`。
