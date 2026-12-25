# 欠的

都是给清单 ②（把权威一侧搬进不依赖图形的 crate）的。这一步只处理拆 `Controller` 时碰到的。

## 两边的状态混在一起，还留在 `Controller`

- **枪的命中在帧里算**：每帧的 `guns` 更新直接改生物、方块、背包、玩家，同时放声音、火光、镜头后坐。`guns::shoot::Field` 里 `lv`、`mobs` 和 `fx` 放在同一个结构里。联机以后命中要在服务端按刻算，帧里只留枪口火光和后坐。这一步照要求没动。
- **`interact`（挖掘进度、吃东西、准星）**：准星、按键是本地的，进度和结果是权威的，现在在一个结构里，直接改 `player`、`inv`、`lv`、`mobs`。③ 定动作枚举时拆：本地发"开始挖、停下、用这一格"，权威一侧算进度。
- **`eff`（成片放置）**：预览是本地的，真正放的那一下直接改世界。
- **`warborn`（装备的姿态）**：`warborn.tick` 改玩家，画身体又读它。
- **`charge`**：按住空格几刻在本地数，算好的起跳力度交给 `Game::steer`，原版也是客户端算好发过去。
- **`Game::world_tick`、`body_tick` 还收本地的东西**：准星指着哪一格、按没按潜行、快捷栏上方那行提示。③ 以后准星和潜行从玩家的输入包来，提示走 `Out`。

## 一刻的次序还在 `Controller::frame`

`Game` 的各步是分开的方法，由 `Controller::frame` 夹着本地的步骤依次调。要先把夹在中间的本地步骤（挥手、枪、粒子）挪到最后，才能有一个 `Game::tick`；挪动会改变一刻里的先后，这一步不许动。

## `game/` 之外的权威代码还碰着表现

- `hooks.rs`：引用 `crate::hand`（处理器让手挥一下）和 `crate::camera`（几个函数收整个 `Controller`）。
- `vanilla_commands.rs`：收整个 `Controller`；回话的颜色、物品名字从 `gui` 里拿。
- `essentials.rs`：`Game::ess` 是权威状态，同一个文件里还有它的界面。
- `backpack`、`guns`、`cc_jobs`：权威的计算和界面在同一个目录里，搬的时候按文件拆。
- 权威状态的类型还在 `client` 里：`inventory::Inventory`、`interact::EditWorld`、`backpack::work`、`vanilla_commands::State`。

## 权威数据经全局量传给画手

`gui::PULL`、`gui::BITE`、`home::cc` 的 `LOOKS`（口袋电脑开没开）、`gui::PACKS`、`world::visual` 的指南针和时钟。现在都由本地一侧写，画的代码读。单人没问题；一个进程里有两个客户端时会互相盖掉。

## 直接伸手拿 `camera.game` 的地方

`main.rs` 里有 228 处 `camera.game.玩家、背包、世界、生物、掉落物`，多数是界面：开箱子、合成、机器面板直接改背包和世界。④ 以前要改成发动作。

## 别的

- 被捡起来飞向玩家的 3 刻动画记在掉落物上（`picked`），是表现，④ 换成 `TAKE_ITEM_ENTITY`。
- `Show` 里 `Lid`、`Ring`、`Flip`、`Tap`、`Flushed`、`Bounce`、`Trail`、`Crash`、`Survey`、`Parkour`、`Firework` 在 26.3 没有同名的包；前两种能并成 `BLOCK_EVENT`，烟花能走实体加 `ENTITY_EVENT`，其余要么做成模组消息，要么由客户端看方块自己放。
- `Show::Sound` 的声音名是字符串，编成包时要换成注册表编号。
