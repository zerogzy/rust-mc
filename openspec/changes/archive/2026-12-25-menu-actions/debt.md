# 欠的

## 还能直接改背包的过渡口子

`UiAct::Slots` 等于界面说了算：拿一份物品栏的副本去改，把变了的格子发过去。只有这三个文件用，`client` 的 `scenario_menu_actions.rs` 守着名单。上服务端以前要把规则搬到权威一侧，换成各模组自己的包。

| 在哪 | 做什么 | 以后换成 |
|---|---|---|
| `guns/ui.rs` | 改枪台换配件、打印机扣料和出成品 | 枪那一块 |
| `projector.rs` | 投影仪的设置、滚轮、翻面 | 沉浸工程投影仪自己的包 |
| `warborn.rs` | 夜视仪、护甲开关 | 装备姿态那一块 |

`UiAct::Spill`（打印机吐出来的）、`UiAct::CreativeCarried`（创造模式手上换成什么）也不检查内容，同样要在服务端以前去掉或加检查。

别的界面动作见 design.md D5 的表，都由权威一侧照规则处理。

## 没碰的

| 在哪 | 是什么 | 归哪一块 |
|---|---|---|
| `essentials.rs`、`commands.rs`、`vanilla_commands.rs`、`session.rs`、`save.rs`、`guns/`（除了 `ui.rs`）、`effortless/`、`warborn.rs` 的 `State::tick`、`hooks.rs` | 还在 `client` 的权威代码 | 同 `game-crate` 的 `debt.md`，这次范围里写明不做 |
| `main.rs` 的 `check_screen` | 方块拆了、走远了关界面（`stillValid`），还由本地一侧判断。`Game` 收到点击时不再查一遍 | 服务端启动时搬进 `Game` 的一刻 |
| `--ui-test` 的演示布置 | 直接摆背包和世界，不是玩家操作 | 不搬 |

## 动作还不完整

- `ContainerClick` 没有 `stateId`、`changedSlots`、`carriedItem`：现在当场处理完，两边不会不一致。界面和权威分到两个进程时要补，界面一侧照同一份规则（`game::menu::Container`）先算一遍。
- 界面直接读 `Game` 的背包、方块实体来画，没有"发给界面的一份"。做背包和界面同步的包时再分。
- 对着 Shift 点出来的机器面板幽灵格按数字键或 Q，会真的放进、拿走东西。拆之前就这样，照搬了。

## 权威数据经全局量传给画手

点击规则里读的 `gui::PACKS`、`gui::NOW` 去掉了，直接看 `Level`。画物品的代码还在读 `gui::PACKS`、`NOW`、`PULL`、`BITE`，`home::cc` 的 `LOOKS`，`world::visual` 的指南针和时钟：层数深，参数传不进去。一个进程里开两个客户端时会互相盖掉。

## 收尾没做完的

- 客户端 `--bench` 和 main 对照的一轮没跑，合回以后补进 `bench.md`。界面没开着时每帧不经过这次改的代码；开着界面时每帧多抄一份容器的格子（几百个编号）。

## 顺带看到的老毛病，没修

- `sim/src/tech/ie.rs` 的 `sync_internals`：同一格里两端内部接线的编号重复时 `unwrap()` 会崩。乱点脚本避开了这种摆法，要等迁移沉浸工程时看。
