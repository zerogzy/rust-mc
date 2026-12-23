# Design

## Context

事件总线（`crates/sim/src/hooks/`）、InControl（`mods/incontrol`）和模型烘焙（`crates/assets/src/model.rs`）里有 10 处和原版 26.3、NeoForge 26.3、InControl 原模组不一样，用户定了全部对齐。这份设计先写清现在的代码怎么做、原版怎么做，再写每处怎么改。

对照用的源码：

- 原版 26.3：`reference/原版源码-26.3/net/minecraft/`，下文写成 `VAN/`。
- NeoForge 26.3（commit `4dfee609`）：`reference/NeoForge-26.3/`，下文写成 `NF/`；补丁文件的行号是补丁文件自己的行号。
- InControl 1.21.1：`C:\Users\12953\Desktop\MC-1.21.1-底层改写\mod源码\incontrol\源码\github\src\main\java\mcjty\incontrol\`，下文写成 `IC/`。只读。

实现时逐个方法、逐个分支照这些源码写。每条决策里的「有意不照搬」是全部的例外；别的地方和源码不一样，就是写错了。

现在的代码（改之前）：

- 派发：`Hooks::fire`（`hooks/mod.rs` 约 413 行）顺序调处理器，取消即停，不接 panic。每个处理器的排序键是（优先级，模组在列表里的位置，注册序号），遗留处理器的模组位置是 -1；`Hooks` 里不存模组 ID。
- 玩家每刻：`client/src/camera.rs` 每刻在交互之后、移动之前调 `hooks::player_tick`，死了或睡着直接返回（`client/src/hooks.rs` 约 110 行）。
- 死亡和重生：`Player::die` 只记下死因。物品栏由 `main.rs` 的 `check_death` 在打开死亡界面那一帧撒出去（没有界面时不撒）。`Camera::respawn` 换一个新的 `Player`（效果、血量都是新的），物品栏不动。
- 破坏：`Edits::dig`（`sim/src/uses.rs` 约 1002 行）发事件；取消时当场执行命令；没取消时先 `dig_as` 再执行命令。
- 放置：`Edits::place_as`（`sim/src/place.rs` 约 1472 行）在 `plan` 之后、`put_placed` 之前发事件；取消时当场执行命令、返回 `None`；没取消时先 `put_placed` 再执行命令。
- InControl：`effects` 用 client 传来的总刻数 `tick % timeout == 0`，死了或睡着直接返回；`give` 认 `"名字"`、`"3 名字"`、`{"item","count"}` 三种写法，数量 1 到 64，写了几项全给，执行成 `Cmd::Give`。
- 模型分层：模型写了 `render_type` 的整个模型照它分层，没写的按每个面 uv 盖住的像素分（`model.rs` 约 375 行的 `layer_of`）。

## Goals / Non-Goals

**Goals:**

- 提案列的每一处，行为和对照的源码一致，原模组的 bug 也照搬。
- 每处都有规格场景和测试守着。
- 没有处理器时的路径不多做事，`bench_hooks` 四项和客户端跑分不超过 `mod-loading`「不装新模组时不变慢」的线。

**Non-Goals:**

下面这些是核对时看到的差别，这次不改，记在 `docs/待办.md` 第 10 节：

- 取消挖掘、取消放置时，原版的放置者因为客户端先预测，会听到声音、看到方块闪一下；我们取消时不出声。
- NeoForge 对任何物品 `useOn` 里改的方块都发放置事件（锄地、剥树皮、铲土径、打火石点火）；我们只在方块物品放方块时发。`EntityMultiPlaceEvent` 的快照列表也不暴露给处理器。
- NeoForge 的玩家每刻事件分 `Pre`、`Post` 两个，在 `Player.tick()` 头尾；我们只有一个，在一刻里交互之后、移动之前。
- NeoForge 的 `BlockDropsEvent` 只在工具能采集时发；我们生存模式采集不了时也发一次空列表（现有规格「掉落事件」）。
- InControl 的其他地方：动作的先后和原模组 `RuleBase.addActions` 不一样；`fire` 原模组先扣 0.1 点火焰伤害；`drop` 原模组掉在方块坐标、初速度随机；物品对象里的 `damage`、`nbt` 不支持；原模组 22 个动作里有 15 个没移植。
- Carry On、Effortless 建造接上破坏和放置事件（待办 4.7）。

## Decisions

### D1 处理器出错：派发时带一个守卫，不接 panic

`Hooks` 建好时记下模组 ID 列表（按列表里的位置）。`Hooks::fire` 进循环前在栈上放一个守卫，里面是事件名和"现在调到哪个模组"；每调一个处理器之前把模组位置写进去。守卫的 `Drop` 里看 `std::thread::panicking()`，为真就写一条错误日志："模组 `<id>` 处理 `<事件名>` 时出错"。不用 `catch_unwind`：panic 照常往外传，游戏崩溃。

- 事件名取 `std::any::type_name::<E>()` 的最后一段（`BreakBlock`、`PlaceBlock`……），不给事件 trait 加东西。
- 遗留处理器（模组位置 -1）写成"内置"。
- 日志走 `world::log`：新加 `error`，和 `warn` 一样能被 `world::log::Capture` 收到。
- 处理器交出的命令在 `fire` 返回以后才执行，所以命令又引起的事件里 panic 时，栈上只有出错的那一层的守卫，只写一条。NeoForge 的处理器在 `post` 里直接改世界，外层的 `post` 还在栈上，会多记一条；这一条有意不照搬（要照搬得给命令的执行再套一层守卫，命令又不记是哪个模组交的），规格只要求一条。
- 开销：每调一个处理器多写一次栈上的值；没有处理器的事件调用方先看 `has::<E>()`，进不来。已有的单元测试 `no_handlers_no_alloc` 要照样通过。

对照：`net.neoforged.bus` 8.0 `EventBus.post`（接住 `Throwable` → `exceptionHandler.handleException` 记日志 → 原样再抛）。这份源码不在 `reference/`，行为只有这一条。

考虑过 `catch_unwind` 加 `resume_unwind`：结果一样，但要给处理器和上下文套 `AssertUnwindSafe`，不如守卫简单。

### D2 玩家每刻事件：去掉两个提前返回

`client/src/hooks.rs` 的 `player_tick` 只留"没有处理器就返回"，死着、睡着照常触发。触发的位置（交互之后、移动之前）和事件里的游戏刻不动。

对照：`NF/patches/net/minecraft/world/entity/player/Player.java.patch` 43、67 行（`firePlayerTickPre` 在 `tick()` 第一行，`firePlayerTickPost` 在最后一行，中间没有提前返回）；`VAN/server/network/ServerGamePacketListenerImpl.java` 311、326～331 行（`tickPlayer` 无条件调 `player.doTick()`）；`VAN/server/level/ServerPlayer.java` 687～690 行（只有"旁观者且碰到未加载区块"时跳过）。

### D3 死亡掉落挪到死的那一刻，重生时清空物品栏

client 加一个函数（放 `client/src/hooks.rs`，下文叫 `settle_death`）：玩家已经死了、物品栏还没掉过时，把物品栏每一格（主栏、盔甲、副手、鼠标上拿着的、合成格、饰品格，和现在 `check_death` 撒的范围一样）取出来掉出去，并在 `Inventory` 上记下"掉过了"。掉出去的算法照现在的 `scatter`（眼睛高度往下 0.3，水平随机方向、速度 0 到 0.5，竖直 0.2，40 刻后才能捡）；`apply` 手里没有 `fx`，所以给 `sim::level::Event` 加一种事件 `Scatter { pos, stack }`，由 `fx` 收到后生成掉落物。起点 `pos` 在死的那一刻算好放进事件：`camera.rs` 每刻末尾交出的事件要到下一刻的 `world_tick` 才被 `fx` 处理，中间玩家可能已经点了重生。

调用的地方：

1. `hooks::apply` 开头（执行任何命令之前）。
2. `hooks::apply` 里每执行完一条 `Damage` 之后。
3. `camera.rs` 每一刻的末尾。

这样任何命令执行时，死了的玩家的物品栏都已经掉空了，和原版 `die()` 当场掉一样。`main.rs` 的 `check_death` 去掉撒东西那几行，只管界面。Carry On 抱着的东西照旧在 `camera.rs` 里另外放下。

掉出去的顺序照 `Inventory.dropAll`：先主栏第 0 到 35 格，再按 `EquipmentSlot` 的顺序掉副手、盔甲（脚、腿、胸、头）；原版不在这里掉的鼠标上拿着的、合成格、饰品格排在最后。

`Camera::respawn` 把物品栏每一格清空，选中的格子回到 0（新玩家是新的 `Inventory`，`PlayerList.respawn` 不同步选中格），清掉"掉过了"的标志。死的时候是旁观者的，物品栏和选中格整份留着（`restoreFrom` 在旁观者时 `transferInventoryXpAndScore`）。

对死着的玩家执行命令，现有代码已经和原版一样，不用改：`Potion` 加在旧的 `Player` 上，重生换新的就没了（`LivingEntity.addEffect` 不看死活，`restoreFrom` 不带效果）；`Damage` 在 `hurt` 里对死了的玩家不起作用（`LivingEntity.hurtServer`）；`SetData` 改的附件重生时只留标了 `copy_on_death` 的。

对照：`VAN/server/level/ServerPlayer.java` 923～983 行 `die`（962 行当场 `dropAllDeathLoot`）；`VAN/world/entity/LivingEntity.java` 1527～1536 行 `dropAllDeathLoot`；`VAN/world/entity/player/Player.java` 551～557 行 `dropEquipment`；`VAN/world/entity/player/Inventory.java` 450～464 行 `dropAll`；`VAN/server/players/PlayerList.java` 392～462 行 `respawn`；`VAN/server/level/ServerPlayer.java` 1686～1702 行 `restoreFrom`。

有意不照搬：

- 没有 `keepInventory` 游戏规则，一律当作不保留。
- NeoForge 的 `LivingDropsEvent`、`PlayerEvent.Clone` 没有对应的事件。
- 合成格、饰品格、鼠标上拿着的东西照现在的做法一起四散掉出。原版合成格和鼠标上的东西要等重生移除旧玩家时（`Player.remove` → `AbstractContainerMenu.removed`）才往前扔（`drop(stack, false)`）。
- 在 `fx` 里死的（爆炸、铁砧这类伤害）要到这一刻末尾的 `settle_death` 才掉，原版是 `die` 当场掉；这一刻里重生不会发生，东西不会丢。

### D4 两条新命令

```rust
/// 往玩家物品栏里加 `count` 个 `item`（`item.count` 不看），照 26.3 `Inventory.add(ItemStack)`。
/// 没全放进去（原版返回 false）时接着执行 `or_else`。
InventoryAdd { item: Stack, count: i32, or_else: Vec<Cmd> },
/// 在玩家身上生成 `count` 个 `item` 的掉落物，照 26.3 `Entity.spawnAtLocation(ItemStack, float)`：
/// 位置是玩家坐标、y 加 `dy`。
SpawnAtPlayer { item: Stack, count: i32, dy: f32 },
```

两条都是玩家命令（`Cmd::for_player()` 为真），在 `client/src/hooks.rs` 的 `apply` 里执行。`Cmd::Give` 不动。

`InventoryAdd`：

- `Stack.count` 是 `u8`，所以 `Inventory` 加一个按 `i32` 数量加的方法，循环照 `Inventory.add` 的 do-while：每一轮填一格（先 `getSlotWithRemainingSpace`：选中格、副手、第 0 到 35 格里能叠的；没有再 `getFreeSlot`），直到放完，或者这一轮一个也没放进去。
- 结果照原版的返回值：放完了是成功；有一轮没放进去是不成功，创造模式（`hasInfiniteMaterials`）这时把剩下的丢掉、算成功；`count <= 0` 是空的物品，不成功。
- 不成功时用同一个 `apply` 执行 `or_else`。

`SpawnAtPlayer`：

- `count <= 0` 什么也不做。
- 位置是玩家坐标加 `(0, dy, 0)`；初速度 x、z 各取 `lv.random` 的 `[-0.1, 0.1)`，y 是 0.2（`ItemEntity` 六个参数的构造）；用现有的 `Event::Throw`，`fx` 生成掉落物时拾取延迟是 10 刻（`setDefaultPickUpDelay`）。
- 一个掉落物最多 255 个，数量更多时拆成几个，位置相同、初速度各自随机。最多拆 64 个（16320 个物品），再多的丢掉，写一条警告。

对照：`VAN/world/entity/player/Inventory.java` 254～290 行 `add(int, ItemStack)`、196～223 行 `addResource`、225～239 行 `getSlotWithRemainingSpace`、97～102 行 `hasRemainingSpaceForItem`、104～112 行 `getFreeSlot`；`VAN/world/Container.java` 35～41 行每格上限；`VAN/world/entity/Entity.java` 2302～2316 行 `spawnAtLocation`；`VAN/world/entity/item/ItemEntity.java` 64～69、401～403 行。

有意不照搬：

- 原版一个掉落物能装任意多个；我们的 `Stack.count` 是 `u8`，拆成几个，总数一样。超过 16320 个的部分丢掉，是为了规则里写了离谱的数量时不卡死。
- `Inventory.add` 对有损伤的物品走另一支（整个放进一个空格）；现有的 `Inventory::add` 怎么处理有损伤的物品，这次不动。
- 掉落物的初速度：原版用新掉落物自己的随机数（`nextDouble`，53 位），我们取 `lv` 的随机数（24 位的 `float`），每生成一个掉落物世界随机数往后走两步。
- 叠进副手时副手不弹跳：现有的弹跳计时只有主栏 36 格（现有的 `Inventory::add` 也这样）。

考虑过只加一条"加不全就再掉一整份"的命令：那是把 InControl 的 bug 做进了框架。分成两条照原版方法的命令，bug 留在 InControl 模组里（D6）。

### D5 InControl 的间隔计数放在世界的附件上

InControl 注册附件类型 `incontrol:tick_counter`：`i32`，默认 0，不带存档写法，不标 `copy_on_death`，挂在世界（`Holder::Level`）上。玩家每刻事件的处理器里：

1. 从上下文读世界上的计数，加 1（`wrapping_add`，照 Java `int`），交出 `SetData`（`Holder::Level`）写回去。
2. 按文件顺序看每条规则：`计数 % timeout == 0` 而且条件全满足的第一条，执行它的动作，然后结束。
3. 去掉处理器开头"死了或睡着就返回"的判断。

这样得到的行为：进世界第一刻是 1；重生不清零（世界没换）；重新进世界从 1 起（没存档，读档后是默认值）。附件类型总是注册，不看 `effects.json` 空不空；`effects.json` 是 `[]` 时照旧不订阅玩家每刻事件。

不挂在玩家上：玩家附件要重生后留着得标 `copy_on_death`，而框架照 NeoForge 规定 `copy_on_death` 必须带存档写法（`NF/src/main/java/net/neoforged/neoforge/attachment/AttachmentType.java` 244～247 行 "copyOnDeath requires a serializer"），带了存档写法重新进世界就不会从 1 数起。NeoForge 里要做到"死后留着、不进存档"得另写 `copyHandler` 和不写盘的序列化器，框架没有这两样，为这一个计数加接口不值。我们只有一个玩家，世界上的一个计数和原模组按玩家实体编号记的一个计数是一回事。

装了 effects 规则时，每刻多一条 `SetData` 命令（一次分配），只在规则非空时发生。

附件类型在全局注册表里：要测间隔计数的测试程序，装全局注册表时模组列表里要有 `incontrol`。

对照：`IC/ForgeEventHandlers.java` 323 行 `tickCounters`、454～479 行 `onPlayerTick`；`IC/rules/EffectRule.java` 180、231 行 `timeout`；`VAN/server/players/PlayerList.java` 400 行 `player.setId(serverPlayer.getId())`。

考虑过照原模组用一张全局表：我们的处理器在整个进程里只有一份，同一个进程里的几个世界、几个测试会共用这张表，而且我们的玩家没有实体编号可以当键。放在世界附件上，每个世界各有一份。

有意不照搬：

- 将来有多个玩家时，一个世界只有一个计数，几个玩家共用；原模组是每个玩家一个。到那时再换成按玩家记。

### D6 InControl 的 give 和 drop

解析（`mods/incontrol/src/rules.rs` 的 `stack`），每一项读成（物品，数量 `i32`，权重 `f32`，是不是空的）：

- 字符串照 `parseStackWithFactor(String)`：开头连续的数字和小数点后面紧跟 `=` 时，`=` 前面是权重（解析不了取 1.0），后面是物品 id；否则整串是物品 id，权重 1.0。数量是 1。
- 对象照 `parseStackWithFactor(JsonObject)` 和 `parseStack(JsonObject)`：有 `empty` 就是空的；`item` 是物品 id；`count` 照 gson `getAsInt`（数字截掉小数部分；能解析成整数的字符串也行；别的报错），不写是 1；`factor` 是权重，不写是 1.0。
- `give`、`drop` 的值是一项或一个数组（现有的 `list`）。

执行（`rules::commands`），`give` 和 `drop` 各自：

- 一项也没有：不做。只有一项：用它。有几项：照 `getRandomItem`，`r = ctx.random() * 权重总和`，按书写顺序 `r <= 权重` 就挑它，否则 `r -= 权重` 看下一项，都没挑中就什么也不给。只有一项时不抽随机数，已有规则的随机序列不变。
- 挑中的是空的、或者数量 `<= 0`：不交命令（原模组这时 `Inventory.add` 返回 false、`spawnAtLocation` 返回 null，什么也不发生）。
- `give`：交出 `InventoryAdd { item, count, or_else: [SpawnAtPlayer { item, count, dy: 1.05 }] }`。
- `drop`：照现在交出 `Drop`，数量超过 255 的拆成几条（最多 64 条，再多的丢掉、写一条警告）。

对照：`IC/tools/rules/RuleBase.java` 91～114 行 `getItemsWeighted`、116～126 行 `getRandomItem`、398～425 行 `addGiveAction`；`IC/tools/varia/Tools.java` 45～162 行 `parseStackWithFactor`（两个）、`parseStack`（两个）、`parseStackNoNBT`；`IC/rules/support/RuleKeys.java` 178 行。

有意不照搬：

- 认不得的物品 id：原模组字符串写法是记一条错误、跳过这一项，对象写法是当成空的；我们照现有需求「写错的规则不生效，其他照常」，整条规则不生效并打印。
- 字符串里带 `{` 的组件写法、对象里的 `nbt`、`damage`：我们没有物品组件。带 `{` 的字符串认不出物品，按写错处理；对象里这两个键照现在忽略。
- `count` 超出 32 位整数范围：原模组会回绕成别的数，我们按写错处理。
- `drop` 掉在哪、初速度多少，这次不动（见 Non-Goals）。

### D7 破坏方块事件：命令先执行，再挖

```rust
pub fn dig(&mut self, p: IVec3, who: &Actor) -> bool {
    let id = self.get(p);                 // 记下方块状态
    if id == AIR { return false; }
    if self.lv.hooks.has::<BreakBlock>() {
        let (cmds, layer) = self.fire_later::<BreakBlock>(&mut ev);
        self.exec(cmds, layer);           // 不论取消没有，命令马上执行
        if ev.cancel { self.flush(); return false; }
        if self.get(p) != id {            // 命令把这一格换掉或拆掉了
            self.dig_replaced(p, id, who);
            return true;
        }
    }
    self.dig_as(p, who.held, who.creative(), Some(who));
    true
}
```

这一格没被命令动过时（绝大多数情况），走原来的 `dig_as`，行为和现在一样。没有处理器时这条路径一行不多。

`dig_replaced`（新函数，标 `#[inline(never)]`，不挤热路径）照 `destroyBlock` 事件之后的部分，用记下的状态 `id`：

1. `Event::Broke { pos, id }`（`playerWillDestroy` 按记下的状态出粒子和声音，不看这一格现在是什么；`id` 是火时照 `destroy_by` 不发）。
2. `now` 是这一格现在的方块，`left` 是 `level.getFluidState(pos).createLegacyBlock()`：`now` 本身是液体（水、岩浆，`Kind::Liquid`）时就是 `now`，否则是 `leftover(now)`（含水的留下水，别的是空气；`leftover` 对液体返回空气，所以液体要单独判断）。`now == left` 时这一格已经是空的：`removeBlock` 返回 false，不掉东西，不发掉落事件和方块被破坏事件，到此为止。
3. 生存模式：`harvest = can_harvest(工具, id)`；掉落列表在移除之前算（`harvest` 为真时 `drops(p, id, 工具)`，读到的方块实体是这一格现在的，对应原版"事件之后才读方块实体"）。
4. `set(p, left)`（标志位 `UPDATE_ALL`），把现在的方块移除。
5. 生存模式：发掉落事件（列表是第 3 步算的，采集不了时是空的，和 `destroy_by` 现在的规则一样），按列表掉。创造模式不掉、不发掉落事件。
6. 发方块被破坏事件，状态是 `id`。
7. `flush`。

`dig_as` 里按方块种类写的特殊处理（创造模式两格方块的另一半、森罗的桶和黑板、绊线、活塞头、蛋减一个、冰变水、`reaped`）在 `dig_replaced` 里都不做：那个方块已经不在了。

`dig` 返回 true 时 client 照常扣工具耐久（原版 `mineBlock` 在移除之前，不看移除成没成）。

对照：`NF/patches/net/minecraft/server/level/ServerPlayerGameMode.java.patch` 36～95 行 `destroyBlock`、`removeBlock`；`NF/src/main/java/net/neoforged/neoforge/common/CommonHooks.java` 606～632 行 `fireBlockBreak`；`NF/src/main/java/net/neoforged/neoforge/common/extensions/IBlockExtension.java` 233～241 行 `onDestroyedByPlayer`；`VAN/world/level/block/Block.java` 463～474 行 `playerDestroy`、523～531 行 `playerWillDestroy`。

有意不照搬：

- `fireBlockBreak` 里三种"预先取消但事件照发"（手里的物品不让破坏方块、冒险模式的限制、命令方块类没权限）：我们没有对应的限制。
- `playerWillDestroy` 可以返回改过的状态：我们一律用记下的状态。
- 这一格被命令换掉时，原版照样调记下的那个方块的 `playerWillDestroy`（不稳定 TNT 点燃、火的熄灭声、创造模式潜影盒掉落、蜂箱放蜂）；`dig_replaced` 只出 `Broke`，这些按种类的副作用都不做。
- 掉落列表在移除之前算：原版先移除（箱子这时把东西撒出来、清空），再在 `playerDestroy` 里算。记下的是潜影盒、换上的是装了东西的箱子这类情况，东西的去向不同。
- 疲劳：原版只在移除成功而且能采集时加；client 照旧只看能不能采集，这一格事件后已经是空的时也加。
- 创造模式挖树和树叶也掉东西是本项目的规则（`dig_as`）；`dig_replaced` 在创造模式一律不掉。
- `PlayerDestroyItemEvent`、经验值没有对应。

### D8 放置事件：先悄悄写上，放行以后再正式放

NeoForge 的做法是放方块时打开"记快照"：方块照常写进区块，但不调 `onPlace`、不通知邻居；事件之后取消就倒着写回快照，放行就补调 `onPlace` 和通知。我们的 `Edits::set` 把写入后果（`changed`）和形状更新连在一起做，拆不开，所以换一种做法得到同样的结果：

```
plan → (p, state)
没有处理器：和现在一样 put_placed，返回
1 悄悄写上：用 put（只写进这批改动，不引起任何后果）写主格；state 是床、门、双格植物时，
  另一半也用 put 写上。记下每一格 (位置, 原来的方块, 悄悄写的方块)。
2 发放置事件（处理器读到的是写上以后的），马上执行交出的命令。
3 取消：按相反的顺序，每一格 set(位置, 原来的方块)（标志位 UPDATE_ALL），flush，返回 None。
  这期间形状更新拆掉 state 那种方块不掉东西（quiet）。
4 放行：
  主格现在还是 state 那种方块（形状更新可能改了状态，比如箱子连上命令放的箱子）：每一格用 put
  写回原来的方块，再走 put_placed(p, 主格现在的状态)（和现在的放置完全一样）。
  主格已经换成别的方块（被命令换了）：主格不动；别的格子里还保持悄悄写的状态的，先 put 写回原来的，
  再 set 成悄悄写的方块（走完整的写入后果和形状更新）。返回 Some((p, 主格现在的方块))。
```

- 第 1 步用 `put`，所以事件之前世界上没有任何后果：`on_place` 没调、邻居没收到通知、没有建方块实体、没有声音。这对应 NeoForge 记快照期间推迟的那些事。
- 第 3 步用普通的 `set`：对应 `BlockSnapshot.restoreToLocation` 里普通的 `setBlock`，邻居会收到一次形状更新（比如对着这一格的侦测器会响，原版也这样）。这一格被命令换成了别的方块，也照样写回原来的。
- 第 4 步主格没被动过时先撤掉悄悄写的再正式放，是因为 `set` 看到新旧一样会直接返回。
- 床头、门上半、双格植物上半的位置和状态从 `put_placed` 里现有的两个分支提成一个函数，`put_placed` 和这里共用。
- 调用方不变：返回 `None` 不扣物品、不出放置声；返回 `Some` 照常扣物品、出声。

对照：`NF/src/main/java/net/neoforged/neoforge/common/CommonHooks.java` 648～711 行 `onPlaceItemIntoWorld`；`NF/patches/net/minecraft/world/level/Level.java.patch` 41～57 行（记快照时的 `setBlock`）；`NF/patches/net/minecraft/world/level/chunk/LevelChunk.java.patch` 35～37 行（不调 `onPlace`）；`NF/src/main/java/net/neoforged/neoforge/common/util/BlockSnapshot.java` 156～175 行 `restoreToLocation`；`NF/src/main/java/net/neoforged/neoforge/event/EventHooks.java` 204～215 行；`VAN/world/item/BlockItem.java` 55～96 行 `place`。

有意不照搬：

- 记快照期间原版照常做的区块层面的事（移除原来方块的方块实体、建新方块的方块实体）我们推迟到放行以后。被放置换掉的都是可替换的方块，没有方块实体；处理器在事件里读不到新方块的方块实体。
- 老模块自己的多格方块（森罗的食物、桶、八仙桌、稻子等）和模组方块在 `set_placed_by` 里写的别的格子，事件时还没写上，取消时也不用还原。等迁移那个模组时再看。
- 快照不存方块实体的数据（理由同第一条）。
- 物品数量：原版先扣、事件前改回放置前的数、放行再改成扣过的；我们放行以后才扣。事件里看到的手持数量一样。
- 还原时原版不让任何方块掉落物掉出来（`restoringBlockSnapshots`）；我们只压住形状更新拆掉的放置的那种方块（门、床、双格植物的另一半，不压会多出一件），别的方块照 `changed` 现有的做法。
- 主格被命令换成别的方块时，原版放置声和后续处理（`BlockItem.place` 里 `updateCustomBlockEntityTag`、`setPlacedBy`、出声）按主格现在的方块算；我们调用方照常按放的方块出声、扣物品，不补 `setPlacedBy`。
- 放行时另一半（床头、门上半、双格植物上半）只要还是悄悄写的状态就先写回再 `set`，不管命令在中间是否把它改过又改回；原版对快照格逐个比较，结果相同，只有命令改过又改回的格子我们会多一次写入后果。
- 只有方块物品放方块走这条路；取消时不出声（见 Non-Goals）。

考虑过"照常放下、发事件、取消就还原"：放下的后果（铁轨改了邻居的朝向、TNT 被点燃、被挤掉的邻居掉了东西）在取消时收不回来，会多出东西或留下改动，原版没有这些。

### D9 模型分层不读 render_type

`crates/assets/src/model.rs`：

- 删掉模型的 `render_type` 字段、读它的那一行、`Models::render_type`。`layer_of` 只剩现在的最后一支：`(none && !half && !force, half || force)`，其中 `none`、`half` 是这个面 uv 盖住的区域里有没有全透明、半透明像素，`force` 是贴图引用写了 `force_translucent`。
- `Tex::transparency` 的取整照 `SpriteContents.computeTransparency`：下界 `floor(u0 * 宽)`、`floor(v0 * 高)`，上界 `ceil(u1 * 宽)`、`ceil(v1 * 高)`，去掉现在的 `1e-4` 容差；uv 取这个面四个值里的最小和最大再除以 16（现在已经是这样）。区间是空的（uv 宽或高为 0、落在像素边界上）时一个像素也不看，算不透明（`NativeImage.computeTransparency` 的循环一次也不进，返回 NONE；reference 里没有这个类，按 26.3 jar 的字节码核对），去掉现在"至少看一个像素"的处理。
- 对所有命名空间都这样：原版模型本来就没有 `render_type`；老模块的叠加包里写了的，回到 mod-registry 之前的分法。
- 没有 uv 的面用 `default_uv`，不经过旋转和 `uvlock`（现在已经是这样）。OBJ 四边形不走 `layer_of`，但和模型面共用 `Tex::transparency`，取整和空区间跟着一起改。

对照：`VAN/client/resources/model/cuboid/FaceBakery.java` 37～48 行 `computeMaterialTransparency`；`VAN/client/renderer/texture/SpriteContents.java` 的 `computeTransparency`；`NativeImage.computeTransparency`（透明度 0 算全透明，不是 0 也不是 255 算半透明）；`VAN/client/renderer/chunk/ChunkSectionLayer.java` 的 `byTransparency`；`VAN/client/resources/model/sprite/Material.java` 的 `CODEC`、`TextureSlots.java` 的 `parseEntry`（`force_translucent`）。NeoForge 这边：`NF/src`、`NF/patches` 里搜不到 `render_type`。

有意不照搬：

- 原版动画贴图只看动画用到的帧，我们看贴图里的每一帧。
- 原版在"镂空树叶"选项关掉时把树叶强制放进实心层，我们没有这个选项。
- `crates/assets/src/bake.rs` 里对 `item/` 开头的贴图把透明度 200、252、253 当成 255 的处理，这次不动。
- 待用户定（第 9 组源码对照意见 2）：uv 超出 0～16、贴图又不是全不透明时，26.3 的 `NativeImage.computeTransparency` 抛异常，`ModelBakery` 记一条 `Unable to bake model` 警告、这个方块状态烘焙失败；我们把区间截在贴图里照常画。窗户 jar 里没有这样的面。照搬要加"烘焙失败回落到缺失模型"，在收尾报告里交用户定。

### D10 只改规格文字的两处

- 「同一优先级」：模组按列表顺序一个一个初始化，排序键是（优先级，模组位置，注册序号），和 NeoForge 按订阅先后调用是一回事。场景改成做得到的写法，实现不动；已有的测试 `order_same_priority` 核对一遍是不是就是新写法，注释跟着改。
- 「右键方块事件」的 Carry On 例外：实现本来就是这样（mod-event-bus 的 D7），这次只补规格和一个测试。

### D11 性能线和判法

线用 `mod-loading`「不装新模组时不变慢」。本变更没有新模组，两边都用默认的模组列表、同样的命令行。

动到的热路径和量的时机（做完那一组就量）：

| 组 | 动到的 | 量什么 |
|---|---|---|
| 处理器出错（D1） | `Hooks::fire` 的循环 | `bench_hooks` 四项 |
| 破坏方块事件（D7） | `Edits::dig` | `bench_hooks` 挖方块 |
| 模型分层（D9） | 启动时的烘焙、面进哪一层 | 客户端启动、进世界、帧时间 |

判法（`docs/review-and-testing.md`「性能怎么判定」）：

- 挖方块：波动 3.6%（`docs/bench-noise.md`），2% 的线不到它的两倍，用 codegen-units 1 + fat LTO 编两边，交替跑比中位数。
- 爆炸、自然生成、随机刻、客户端各项：没记过波动。测基线时先量波动，记进 `docs/bench-noise.md`，再按"线不小于波动两倍用产品配置，否则用 cgu1 + fat LTO"定，定下来的写回 tasks.md。

### D12 测试手段

- 场景放在哪一层：
  - `crates/sim/tests/scenario_mod_events.rs`：处理器出错、调用顺序、破坏方块事件、放置事件（测试模组的方块 `rmc_test_a:marker` 在测试文件里定义，照 `scenario_block_behavior.rs` 的写法）。
  - `crates/client/src/scenario_mod_events.rs`（`#[cfg(test)]`）：玩家每刻事件、死着的玩家、两条新命令、Carry On 例外。要物品栏、死亡、重生的都在这一层。
  - `mods/incontrol/tests/scenario_incontrol_rules.rs`：规则的解析（旧写法不认、数量 0 不报错）、同一格 setblock、放置被拒绝。
  - `crates/client/src/scenario_incontrol_rules.rs`（新文件，`#[cfg(test)]`）：要看物品栏格子、地上掉落、睡觉、死亡、重生、重新进世界的 InControl 场景。规则目录用系统临时目录下的 `rmc-test-*`。
  - `crates/assets/tests/scenario_mod_resources.rs`：模型分层。测试模组的 jar 照这个文件里现有的 `write_jar` 现场拼，贴图用代码生成 PNG。
- 日志断言用 `world::log::Capture`。
- 处理器 panic 的测试在触发的地方用 `std::panic::catch_unwind` 接住。
- 没有只能在端到端测的场景。端到端跑已有的窗户截图检查（`tools/模组接口/窗户截图检查.py`）、窗户试玩视图（`--ui-test windows-play:place|use|dig`，放置和挖掘的代码改了）和跑分；模型分层改了以后，窗户截图和 main 的对照着看。
- 模型分层改之前，先用一次性的测试代码（不提交）把窗户 jar 里每个模型每个面的层导出来，改之后再导一次，哪些面换了层写进 `review.md`，端到端看截图时对着查。

## Risks / Trade-offs

- 窗户模组个别面换层以后看起来不一样 → D12 的导出对照和截图对照；这是 26.3 的实际画法，看得出差别也照它。
- `dig` 是基准里的热函数，改它的结构可能让布局变化 → `dig_replaced` 单独一个不内联的函数；这一组做完就按 cgu1 + fat LTO 量。
- 死亡掉落从"打开死亡界面那一帧"挪到"死的那一刻"，会碰到已有的测试和 `check_death` → 这一组先 grep 出依赖旧时机的测试，放进同一组改。
- 放置事件的悄悄写入只覆盖主格和原版的两格方块 → 老模块的多格方块在事件里看不到另外几格，已写进有意不照搬。
- InControl 规则里写了离谱的数量 → `InventoryAdd` 最多填满物品栏就停；掉落物最多拆 64 个，再多的丢掉并警告。

## Migration Plan

存档格式不变，没有迁移。规则文件：`"3 minecraft:diamond"` 这种写法不再认，写了的规则启动时会打印出来、不生效；现在 `rules/` 下的文件都是 `[]`，没有受影响的规则。整个变更要撤掉时，回退合并提交即可。

## Open Questions

下面几条是按"照原版"的原则自己定的，用户不同意的话在实施之前改：

1. 取消挖掘、取消放置时不出声、不闪（原版是客户端预测带来的副作用）。默认不照搬。
2. 掉落物一个最多 255 个、最多拆 64 个（D4）。默认这样。
3. Non-Goals 里列的几处差别这次不改，记待办。默认这样。
