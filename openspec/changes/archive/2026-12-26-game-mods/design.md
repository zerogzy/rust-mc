# 设计

## D1 枪分两半

| 留在 `client/src/guns` | 搬进 `game/src/guns` |
|---|---|
| `state.rs`、`held.rs`、`motion.rs`、`walk.rs`、`body.rs`、`look.rs`、`view.rs`、`effects.rs`、`printer.rs` 的动画、`ui.rs` 的画面 | `data.rs`、`stack.rs`（枪和配件的数据、物品上记的组装）、`shoot.rs`（命中、伤害、爆炸、飞行物）、打印和装拆配件的规则 |

`client` 里用 `pub use` 接回 `data`、`stack`，画面的代码不用改路径。先单独一个提交只搬文件。

## D2 枪的动作

`Action::Gun(GunAct)`，经 `Game::act` 当场处理，和别的交互一样不等下一刻，所以手感不变：

- `Fire { off, aiming, muzzle, dirs, target, seen }`：`dirs` 是散布以后的每一发方向，随机数本地掷，画的弹道和打中的是同一条。`Game` 查手里真有这把枪、有弹药、发数不超过这个模式的弹丸数、枪口离眼睛不超过 4 格、方向是单位长度，然后扣一次弹药、算命中。
- 给延迟补偿留口子（`计划.md`「联机」，做在 `prediction` 或 `lag-compensation`）：`Fire` 多一个 `seen: f64`，是本地画面上这时显示的刻号（带小数，插值以后的）。命中判断写成一个函数，动物的碰撞箱由参数给（编号、箱子、眼高），不直接去 `Mobs` 里取；现在给的就是当前刻的，`seen` 只记不用。以后换成倒回去的那一刻的箱子，扣血仍按编号落在当前刻的动物上。榴弹、火箭、手雷不补偿，照旧查当前刻。
- `Load { off, count }`：`Game` 按身上有的和弹匣装得下的截断，扣物品、写进枪里。
- `NextMode`、`NextScope`：改手里那把枪的组装。
- `Throw { dir }`：扔手雷，扣一个。
- `Holster { slot }`：和背上、腰上的枪对换。
- `Hold { aiming, busy }`：变了才发。瞄着、忙着时不能疾跑，这个判断每刻要做，所以记在 `Game` 里。

换快捷栏、主副手交换用已有的 `SetCarriedItem`、`SwapItemWithOffhand`。弹药只有 `Game` 写；状态机里的数在本地先减，和枪上写的不一样时照枪上的改回来。长枪放不进副手这条规则搬进 `Game::tick`。

后坐直接加在本地的视角上，和转头一样，等 `prediction` 进移动包。

## D3 枪的表现

`Show` 加：

- `GunHit { muzzle, at, off, effects }`：弹道和激光。
- `Burst { name, pos, size }`：血、爆炸这些一次性的特效。
- `Smoke { kind, from, to }`：火箭屁股后面的烟。
- `Rumble { pos, power }`：镜头晃多少由本地按远近算。

声音用已有的 `Show::Sound`。开火的声音归 `Game`：以后别的玩家也要听见。`Game::act` 产生的 `Show` 放进 `Game::shows`，动作做完本地当场取走放掉，不等这一刻走完。

飞行物存在 `Game::missiles`，每刻走完经 `Ticked` 交回一份快照（哪一种、上一刻和这一刻的位置、方向、烧没烧着），本地照快照插值着画，画面不直接读 `Game`：渲染线程和世界的线程以后要分开（`计划.md`「架构」第 1 节）。它不进存档，和现在一样。

## D4 成片放置

照 Effortless 的 `ServerboundPlayerBuildPacket`：客户端发整个 `Context`。

- 搬进 `game/src/effortless`：`shape.rs`、`pattern.rs`、`build.rs` 和 `mod.rs` 里算格子、真做、撤销重做的部分。
- 留在本地：选点（`trace`）、预览、提示框、轮盘和界面。预览调的是 `game` 里同一份算格子的函数，不会和真做的不一样。
- `Action::Build(Box<Build>)`：状态、点的几下、形状和它的选项、图案、策略、剪贴板、工具留几点耐久。`Game` 查：不是旁观、点离玩家不超过够得着的上限、体积不超过 `MAX_VOLUME`、剪贴板的格数也不超过它。
- `Action::BuildHistory { redo, strategy, reserved, shift }`（撤销也照现在的策略和留的耐久来，和原来一样）。历史在 `Game::builds`，条数上限照旧。
- 结果（每格成没成、工具坏了没有、复制到的剪贴板）放进 `Game::built`，本地当场取走：提示框、声音、挥手、聊天照原来的次序。

点击的先后：现在是一刻开头先处理成片放置的点击，不要的还给平常的左右键。改成本地先判断要不要、点够没点够，够了就在同一个位置调 `g.act`。

## D5 老界面

- `UiAct::GunPart { path, at, shift }`：`at` 是那格里现在装着的类别（空格是 None）；把鼠标上的配件装到这一格，或者拆到鼠标上（按着 Shift 直接进背包）；`UiAct::GunPartQuick { from, path }`：Shift 点背包里的配件直接装。能不能装由 `Game` 用 `Build::fits` 查。
- `UiAct::GunPrint { pos, recipe }`：查配方在、材料够、打印机在那儿而且够得着，扣材料、给成品、放不下的掉出来。时间由本地算（记 `debt.md`）。
- 工作台里点背包格子用已有的 `ContainerClick`。
- `UiAct::Projector { off, settings }`（投影的位置用物品上原来的，不听界面的）、`UiAct::NightVision`、`UiAct::Jammer`：`Game` 查手里、头上、背上真是那件东西。

守护测试 `直接指定格子的动作只有老界面用` 的名单变成空的，`UiAct::Slots`、`Port::slots` 一起删，测试改成断言搜不到它们。

## D6 不加全局可变状态

搬进 `game` 的规则只经参数拿状态，历史、飞行物、疾跑的限制都放在 `Game` 的字段里。枪的组装表（`stack.rs` 的 `TABLE`，内容换编号，只增不改，带锁）是原来就有的，照搬；世界分区并行时读得多写得少，不挡路，记 `debt.md`。

## D7 验证行为不变

- 逐刻对照的那串按键（`scenario_game_tick_trace`）加上开枪、装弹、扔手雷和一次成片放置加撤销：先在没改的代码上记下来，改完比。随机数用固定的种子。
- 现有的枪、成片放置、界面的测试断言不改，只改取数据的路径。
