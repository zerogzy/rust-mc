# Proposal

## Why

mod-event-bus 和 mod-registry 留下了 10 处和原版、NeoForge 26.3、InControl 原模组不一样的地方（`docs/待办.md` 第 4 节的 9 条和第 9 节）。用户 2026-12-23、2026-12-24 定了：全部照原版对齐，原模组的 bug 也照搬。这些偏差都在事件总线的语义上，后面的客户端扩展点、兼容桥和每一个迁过来的老模块都压在它上面；现在 `rules/` 下 7 个文件都是 `[]`、只有两个模组，改的代价最小。

## What Changes

事件总线（`mod-events`）：

- 玩家每刻事件在玩家死着、睡着的时候也照常触发。照原版 `ServerPlayer.doTick` 每刻都调 `Player.tick()`，NeoForge 在它头尾发 `PlayerTickEvent`。**BREAKING**：原来"死了和睡觉时不触发"。
- 玩家死着的时候，交给玩家的命令照常执行在死着的这个玩家身上；物品栏在死的那一刻掉出去，重生时是空的，死着期间给的物品、加的效果重生后都没有了。照原版 `ServerPlayer.die`、`ServerPlayer.restoreFrom`。**BREAKING**：原来物品栏等死亡界面打开才撒、重生时不清，死着时给的物品重生后还在。
- 破坏方块事件交出的命令改到挖掉之前执行，顺序照 NeoForge 26.3 `ServerPlayerGameMode.destroyBlock`：先记下方块状态，发事件，没被取消就不管这一格现在是什么都挖空，掉落按记下的状态算。**BREAKING**：原来命令在挖掉之后执行，同一格 `setblock` 换上的方块会留下。
- 放置事件改成先把方块写进世界再触发，处理器看到的是放下以后的世界；被取消时把这次写的每一格写回原来的方块，同一格 `setblock` 换上的也被盖掉；放下以后的事（方块自己的放下反应、通知邻居）放行以后才做。照 NeoForge 26.3 `CommonHooks.onPlaceItemIntoWorld`。**BREAKING**：原来在放下之前触发，被取消时命令换上的方块留下。
- 加两条命令：往玩家物品栏里加物品（照原版 `Inventory.add`，数量超过一组的拆开放，没全放进去时执行调用方给的后续命令）；在玩家身上生成掉落物（照原版 `Entity.spawnAtLocation`）。原来的"给玩家物品，放不下的掉在脚下"留着不变。
- 处理器 panic 时游戏照旧崩溃（NeoForge 事件总线接住异常、记日志、原样再抛），往外传之前写一条日志，含有出错的模组 ID 和事件名。
- 「同一优先级」的场景改成做得到的写法（行为不变）；「右键方块事件」补上 Carry On 搬起、放下成功时不触发的例外，注明迁 Carry On 时去掉。

InControl（`incontrol-rules`）：

- effects 规则的间隔改成每个玩家自己数：进世界以后第 1 刻记 1，数到间隔的整数倍才看；死亡、重生不清零，不进存档，重新进世界从 1 数起。**BREAKING**：原来按进世界以后的总刻数、从 0 起，进世界第一刻就触发一次。
- effects 规则在玩家死着、睡着时照常看。**BREAKING**：原来不看。
- `give`、`drop` 的物品写法照原模组 `Tools.parseStackWithFactor`：数量只能写在 `{"item": ..., "count": ...}` 里，没有上限；字符串前面的 `数字=` 是权重；写了几项时每次按权重随机挑一项。**BREAKING**：删掉原模组没有的 `"3 minecraft:diamond"` 写法；原来写几项是全给。
- `give` 照原模组 `RuleBase.addGiveAction`：照原版拆堆放进物品栏；没全放进去时，在玩家身上再掉出完整的一份（不是剩下的那部分，原模组的 bug，照搬）；数量小于等于 0 时什么也不发生、不报错。**BREAKING**：原来数量只认 1 到 64，放不下的只掉剩下的。

模组资源（`mod-resources`）：

- 模型的面画在哪一层，不再看模型里的 `render_type`，一律照 26.3 `FaceBakery.computeMaterialTransparency` 按每个面用到的那块贴图区域算。NeoForge 26.3 没有读 `render_type` 的代码。**BREAKING**：写了 `render_type`、贴图又和它对不上的面会换层（窗户模组和老模块里写了 `render_type` 的模型）。

文档：`docs/总纲/计划.md`「架构」第 10 节写进"处理器 panic 让游戏崩溃是照 NeoForge 的行为"；`docs/待办.md` 第 4、9 节做完后删掉，Carry On 的两件事（4.4 的后续、4.7）并成一小节留到迁 Carry On 时做。

和用户 2026-12-23 确认的文字不一样的地方（核对源码后改正）：

- 待办 4.1 写的是"重生换了新实体，间隔从 1 重新数"。实际上原版 `PlayerList.respawn` 把旧玩家的实体编号给了新玩家（`player.setId(serverPlayer.getId())`），InControl 按实体编号记数，所以重生后是接着数。提案按接着数写。
- 核对 `give` 时多看到一处：原模组写了几项时是按权重随机挑一项，现在是全给。和 4.3 是同一段代码（`RuleBase.getItemsWeighted`、`getRandomItem`），一并照原模组改。

不在这个变更里：Carry On、Effortless 建造接上破坏和放置事件（待办 4.7，迁 Carry On 时做）；待办第 5～8 节；核对时另外看到的几处差别（记在 `docs/待办.md` 第 10 节，design.md 的 Non-Goals 里逐条列出）。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `mod-events`：处理器的调用顺序、处理器通过命令改动世界、破坏方块事件、放置事件、右键方块事件这 5 条需求改写；"玩家每刻事件"删掉，换成新增的"玩家每刻事件（含死着、睡着）"（原来的场景"死了和睡觉时不触发"和新行为相反，OpenSpec 不让改写的需求丢场景，所以走删掉加新增）；另外新增"往玩家物品栏里加物品的命令""在玩家身上生成掉落物的命令""处理器出错""死着的玩家照常收到命令"4 条。
- `incontrol-rules`：玩家操作类规则只取第一条对上的这 1 条需求改写；"玩家效果规则按间隔看"删掉，换成新增的"玩家效果规则按每个玩家的刻数看"（原来的场景"死了不给"和新行为相反，理由同上）；另外新增"give 和 drop 的物品写法""give 和 drop 有几项时只挑一项""give 给物品的做法"3 条。
- `mod-resources`：方块状态和模型的写法这 1 条需求改写；原来的场景"半透明的模型画在半透明层"留着名字，内容从"`render_type` 是半透明"改成"贴图是半透明"。

## Impact

- 代码：`crates/sim`（事件总线的派发、挖方块、放方块、命令）、`crates/client`（玩家每刻事件的触发、玩家命令的执行、死亡掉落和重生）、`crates/modapi`（新命令的导出）、`crates/modtest`（测试辅助）、`mods/incontrol`（间隔计数、give 和 drop 的解析和执行）、`crates/assets`（模型分层）。
- 性能：线用 `mod-loading`「不装新模组时不变慢」。事件派发、挖方块在 `bench_hooks` 的基准里，模型烘焙在启动路径上，这三组做完当时就量。
- 存档：格式不变。
- 玩家能感知到的变化：现在规则文件都是空的，事件这部分感觉不到；窗户模组个别面的透明效果可能有变化，收尾时和 main 的截图对照。
- 并行：本变更改 `mod-events`、`incontrol-rules`、`mod-resources` 三份规格，改这三份规格的别的变更要等它合回 main。
