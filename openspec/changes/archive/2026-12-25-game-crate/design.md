# 设计

## Context

`Game` 用到的类型散在 `client`：`EditWorld`、`Sight`、`edit` 在 `interact.rs`，`Inventory` 带着 `curio::Curios`，命令执行（`hooks::apply`）在 `hooks.rs`。这些都只依赖 `sim`、`world`。`Interact` 一个结构里两边的状态都有。

## Goals / Non-Goals

目标：`crates/game` 能单独编译和测试；交互只经 `Action` 改权威状态；一刻里的先后和结果不变。

不做：容器和界面的动作、`session.rs`、`save.rs`、命令宿主的搬迁、枪、协议、预测。

## Decisions

### D1 crate 和模块

`crates/game`，依赖 `sim`、`world`、`computer`、`glam`、`serde`、`serde_json`。`crates/client` 依赖它，根上写 `extern crate game;`，原来的 `crate::game::…` 路径照样能用。

| 模块 | 从哪来 |
|---|---|
| `access` | `interact.rs` 的 `EditWorld`、`Sight`、`edit`、`fluid_at` |
| `inventory` | `inventory.rs`；`curio.rs` 的 `Curios`、格子常量、鞘翅和背包两个方法 |
| `wear` | `warborn.rs` 里只查物品名的函数 |
| `bus` | `hooks.rs` 里触发事件、执行命令的函数；启动时扫 jar、建总线的留在 `client` |
| `drops`、`show`、`time`、`body`、`tick` | `client/src/game/` |
| `pack_work`、`cc_jobs` | `backpack/work.rs`、`cc_jobs.rs` |
| `stored` | `essentials::Ess`、`save::Item` 的定义；读写和界面留在 `client` |
| `action`、`interact` | 新；`interact.rs` 的权威一半 |

孤儿规则不让 `client` 给 `game` 的类型写固有方法。`Inventory::gear`、`draw` 要查枪，枪不搬，改成 `client` 里的扩展 trait，调用写法不变。

单元测试要用 `client` 的 `testkit`，留在 `client`。只给测试用的方法去掉 `#[cfg(test)]`，标 `#[doc(hidden)]`：跨 crate 时 `cfg(test)` 不生效。

### D2 动作

名字和字段以 26.3 `network/protocol/game` 的包为准。没有 `sequence`，它是给预测对账用的，⑤ 再加。

```rust
pub enum Action {
    /// ServerboundPlayerActionPacket
    PlayerAction { action: PlayerAct, pos: IVec3, direction: IVec3 },
    /// ServerboundUseItemOnPacket（点着方块）
    UseItemOn { hit: BlockHit },
    /// ServerboundUseItemPacket（什么也没指着）
    UseItem,
    /// ServerboundInteractPacket
    Interact { entity: Pointed, location: DVec3 },
    /// ServerboundAttackPacket
    Attack { entity: Pointed },
    /// ServerboundPunchPacket（挥空）
    Punch,
    /// ServerboundPickItemFromBlockPacket、ServerboundPickItemFromEntityPacket
    PickItemFromBlock { pos: IVec3 },
    PickItemFromEntity { entity: Pointed },
    /// ServerboundPlayerInputPacket
    /// carry = 按着搬东西的键（Carry On）；look = 镜头不在眼睛上时从哪看（Real Camera）。变了才发。
    PlayerInput { shift: bool, carry: bool, look: Option<Look> },
}
pub enum PlayerAct { StartDestroyBlock, MoveDestroyBlock, AbortDestroyBlock, ReleaseUseItem }
/// 展示框、盔甲架、绳结、奶桶在原版是实体，在引擎里不是，没有实体编号，各用各的。
pub enum Pointed { Mob(u32), Frame(usize), Stand(usize), Knot(IVec3), Pail(usize) }
```

`ServerboundSetCarriedItemPacket`（换快捷栏）这一块不接：换格子的地方在界面、滚轮、枪里，和容器那一块一起接。

和原版不同的，都是为了结果不变：
- **一次右键一个动作**，不按手分成两个。引擎的右键方块事件、潜行判断、穿串都同时看两只手，分开会改变先后。
- **没有"挖完"（`STOP_DESTROY_BLOCK`）**：原版客户端和服务端各算一遍进度。算进度会触发模组的挖掘速度事件，算两遍结果会变，所以只有权威一侧算，满了就碎。以后做预测（⑤）时本地再算一份，那时补上。
- **多一个 `MoveDestroyBlock`**（按着没松，准星挪到了别的格子）。原版客户端这时发放弃加开始，前提是它自己算着进度和间隔；引擎里这两样在权威一侧，连挖的间隔没到就不该开始，也不该再触发一次左键方块事件。
- **扳手指着哪根电线由权威一侧算**，不进 `Pointed`：指着接线点时先触发右键方块事件再拉线，两个目标同时有；而且从哪一点拉线本来就是权威状态。
- **镜头偏移随 `PlayerInput` 带上**：舀水、遥控器、剪线这些在权威一侧从视线射出去。
- **准星还是本地算**，动作里带着结果，权威一侧照用不校验。校验距离是有了服务端以后的事。

### D3 交互拆成两半

- `client::interact::Interact`（本地）：点击次数、按住没有、挥空间隔、右键间隔、准星（方块、动物、展示框）、镜头偏移，加上告诉过权威一侧什么。
- `game::interact::Interact`（权威，`Game::hands_on`）：挖哪一格、进度、连挖间隔、吃着什么、举着望远镜、攻击蓄力、指着和拉着的电线、花掉的体力、喝下去还没生效的东西、事件。

`Interact::tick` 的步骤不动，本地的步骤和权威的步骤照原来的次序交替：

1. 本地：间隔减一，算准星。
2. 权威 `begin`：蓄力、吃东西、效果、望远镜。`PlayerInput`、松开右键的 `ReleaseUseItem` 在这之前发。
3. 本地：正用着东西就清掉点击；否则把每次点击变成动作，每个动作当场处理。处理完再看世界决定要不要接着挖，和现在一样。
4. 权威 `end`：接着挖一刻，执行事件交出的命令，扣体力。

动作处理完给回一个 `Outcome`：处理了没有、右键要隔几刻（牧羊杖 20、搬运 6、平常 4）、是不是一下就碎了。以后走网络时，这些由客户端预测或者等状态包，这一块先直接返回。

### D4 事件

`Event` 跟着权威一半搬走。打开界面、坐下、上床、骑上照旧从它出来，次序不变。坐下、上床、骑上、放下蜂箱和食槽要改权威状态，由 `Game::hands_event` 处理；声音、挥手、打开界面由 `Controller` 处理。

### D5 全局量

`gui::PULL`、`gui::BITE`、口袋电脑的 `LOOKS` 都在 `client`，由 `Controller` 每刻从 `Game` 抄一份，权威一侧不碰它们。读它们的是画物品的代码，层数深、调用处多，参数传不进去，这一块不改签名，写进 `debt.md`。

### D6 枪

不动。它每帧直接改 `Game` 的字段。以后把"打中了谁、哪一格"当成动作交给权威一侧，所以 `Action` 不写死只在每刻处理：`Game::act` 任何时候都能调。

## Risks / Trade-offs

- **一刻里的先后变了却没测出来** → 拆 `interact` 之前先写一个对照测试：固定种子，照脚本按键几百刻（挖、放、吃、打、搬、开箱子），每刻记下玩家、背包、世界改动、事件的摘要；拆之前和拆之后各写一份记录，逐行比，结果记进 `review.md`。样本不进仓库：以后加方块、改行为都会让它失效；仓库里的测试只守"同一串按键跑两遍相同"。
- **别的会话也在改 `client`** → 原路径留再导出，搬文件单独提交，每组前合 main。
- **跨 crate 少了内联，热路径变慢** → 跑分对照；workspace 的 release 配置已有 LTO 就不另加标注。
