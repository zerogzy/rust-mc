# Proposal

## Why

模组接口的事件现在只有 13 个：方块的破坏、放置、左右键，使用物品，生物生成和掉落，玩家每刻，世界加载保存。和玩家、生物打交道的那一半是空的：右键生物、打生物、受伤、死亡、重生、捡东西、丢东西都没有事件；处理器读不到容器里装着什么，也没有办法把一格方块连同里面的东西整个拿走再放回去。

这是三天冲刺（`docs/冲刺.md`，截止 2026-12-26 06:36）sim 线的第 2 段。要补的内容取自 Carry On 2.12.4（NeoForge 26.3）逻辑部分实际用到的 NeoForge 事件和原版方法，用测试模组逐项验证。

## What Changes

- 新事件（名字和字段照 NeoForge 26.3，订阅方式和现有事件一样）：
  - 右键实体（`PlayerInteractEvent.EntityInteract`，能取消）
  - 攻击实体（`AttackEntityEvent`，能取消）
  - 挖掘速度（`PlayerEvent.BreakSpeed`，能改速度、能取消）
  - 玩家受伤以后（`LivingDamageEvent.Post`）
  - 死亡（`LivingDeathEvent`，玩家和生物）
  - 玩家重生（`PlayerEvent.Clone`）
  - 捡起物品前、后（`ItemEntityPickupEvent.Pre` / `Post`）
  - 丢出物品（`ItemTossEvent`，能取消）
- 处理器能读一格的方块实体（照 `Level.getBlockEntity`）：容器里的物品、熔炉的进度、告示牌的字。
- 新命令：
  - 把一格连同方块实体整个拿走、什么都不掉（照 `removeBlockEntity` 加 `removeBlock(pos, false)`）
  - 把一格摆成指定的状态并装回方块实体的内容（照 `setBlockAndUpdate` 加 `BlockEntity.loadStatic`）
  - 去掉玩家的一个效果（照 `LivingEntity.removeEffect`）
  - 在一个位置放声音（照 `Level.playSound`）
  - 让玩家挥一下手（照 `LivingEntity.swing`）
  - 把一只生物从世界里拿走、把一只生物放进世界（照 `Entity.remove`、`addFreshEntity`）
- 客户端到服务端的消息（照 `PayloadRegistrar.playToServer` 和 `ClientPacketDistributor.sendToServer`）：模组注册一种消息和它的处理器，客户端那边的代码发出去，下一刻带着世界上下文交给处理器。单进程里不走网络。
- 不迁 Carry On 的逻辑：`sim/src/haul.rs` 和 `interact.rs` 里写死的搬运原样留着，行为不变。

不做（见 design.md 的 Non-Goals，实施时逐条记进 `debt.md`）：受伤之前能取消、能改数值的事件；死亡事件的取消；处理器里查"这样放会放成什么状态、能不能放"；效果的"无粒子、无图标"开关；方块实体和生物的快照随存档；把 Carry On 迁成模组。

## Capabilities

### New Capabilities

- `interaction-events`：玩家和生物之间的事件。右键实体、攻击实体、挖掘速度、玩家受伤、死亡、重生、捡起物品、丢出物品，各自什么时候触发、带什么、取消或修改以后怎样。
- `world-access`：处理器对世界的读写。读方块实体；整格拿走和放回；去掉效果、放声音、挥手；生物的拿走和放回。
- `mod-payloads`：客户端到服务端的消息。注册、发送、什么时候送到、处理器拿到什么。

### Modified Capabilities

没有。冲刺里新接口只放进新的能力目录（`docs/冲刺.md` 临时例外第 6 条）；不改 `mod-events`、`mod-attachments`、`block-behavior`、`content-registry`、`mod-loading`、`mod-resources`，也不改第 1 段新建的 `item-behavior`、`block-entity`、`client-extensions`。

## Impact

- 代码：`crates/sim/src/hooks/mod.rs`（事件、`Ctx`、`Cmd`、消息）、`crates/sim/src/vitals.rs`（记下这一刻受的伤）、`crates/sim/src/mob/mod.rs`（生物死亡事件、拿走和放回）、`crates/sim/src/place.rs`、`level.rs`、`haul.rs`（两条方块命令和两条生物命令的执行；`haul.rs` 只是把现成的一段抽成内部函数，搬运的行为不变）、`crates/modapi/src/lib.rs`（导出）、`crates/modtest`（测试辅助）、`crates/client/src/hooks.rs`（玩家命令的执行、受伤和消息的分发）、`crates/client/src/interact.rs`（右键实体、攻击实体、挖掘速度的触发）、`crates/client/src/camera.rs`（死亡、重生的触发）、`crates/client/src/entities.rs` 和 `main.rs`（捡起、丢出的触发）。
- 行为：没有模组订阅这些事件、不交这些命令时，游戏行为和现在逐项一样。写死的搬运照旧排在右键方块事件和右键实体事件之前。
- 存档：不动。受伤记录、待发的重生事件、消息队列、生物命令的待办表都只在内存里。
- 和客户端线第 2 段同时改的文件：`crates/sim/src/hooks/mod.rs`、`crates/modapi/src/lib.rs`、`crates/client/src/hooks.rs`、`crates/client/src/interact.rs`、`crates/client/src/camera.rs`、`crates/client/src/main.rs`。新代码尽量放新文件，后合回的一方 merge main 时解决冲突。
- 性能：挖掘速度和捡起前这两个事件每刻都可能触发，只在有模组订阅时才走事件总线。冲刺里不按规格的线验收，只在收尾和记录对照一次（`docs/冲刺.md` 临时例外第 3 条）。
- 流程：照 `docs/冲刺.md` 的临时例外（审查一轮、全量测试过了不等确认直接合回 main）。
