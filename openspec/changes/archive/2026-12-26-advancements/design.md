## Context

`commands-items` 做完以后，战利品引擎里已经有原版的谓词（实体、位置、物品、方块状态）、战利品表和各个数据来源（官方 jar、模组 jar、数据包）的读法，`Commands` 每刻跑一次、存档里有玩家的命令数据。进度的条件全由这些谓词拼成，缺的是进度文件本身、每个玩家的进度，和“玩家做了什么”传到引擎的路。

原版的对应：`advancements/{Advancement,AdvancementTree,AdvancementRewards,CriteriaTriggers}.java`、`advancements/triggers/*`、`server/{PlayerAdvancements,ServerAdvancementManager}.java`、`server/commands/AdvancementCommands.java`。

## Goals / Non-Goals

**Goals:** 数据包能拿进度当事件用；命令、选择器、谓词都照原版；原版自己的进度在引擎有的内容上能完成。

**Non-Goals:** 进度界面；引擎没有的系统（交易、钓鱼、附魔、酿造、别的维度）的触发；多个玩家各自的进度（引擎现在只有一个玩家，等拆分做完）。

## Decisions

### D1 触发用一个队列，不当场调

玩家做事的代码在 `game`、`sim` 各处，手里没有命令引擎。它们往 `Level::notes` 里记一条（`Notes::add`；生物的代码手里没有 `Level`，先记在 `mob::Out::done`），写清楚当时的东西：哪一格、当时是什么方块、手里是什么。命令引擎每刻开头（记分准则之后、`#minecraft:load` 和 `#minecraft:tick` 之前）取走，逐条判断。

玩家执行命令之前也取走一次：先合成、再 `recipe take`，次序不能反过来。

原版是当场判断、当场跑奖励里的函数。差别：函数晚到这一刻的命令阶段才跑，手上的动作和它在同一刻；生物打伤玩家这类世界里发生的事晚一刻。没人听的事不记：`Notes::on` 是一组位，引擎每刻取走以后、收回进度时按有监听的触发器设好，记之前先看一眼。例外是合成：做过的配方要学会，没人听也记。

不选“把引擎传进各处”：要改几十个函数的参数，还要解开 `Game` 的借用。

### D2 从状态看得出来的，引擎自己比

物品栏变化、走进方块、药水效果变化、每刻、位置这几种不在各处记，引擎每刻拿现在的和上一刻的比：

- 物品栏：41 格（主栏、盔甲、副手）逐格比，变了的格子各触发一次 `inventory_changed`。原版在 `broadcastChanges` 里也是逐格比，刚进世界时上一次的是空的，所以身上有的东西各触发一次；这里相同。
- `enter_block`：玩家碰撞箱（缩 1e-5）碰到的每一格每刻触发一次（`Entity.checkInsideBlocks`），空气不算。
- `location`：每 20 刻一次；`tick`：每刻一次。
- 效果：有哪些、几级，变了触发一次。
- 骑上、上床：从没有到有触发一次。摔落：`fall_distance` 大于 0 时记下起点，回到 0 而且还活着时触发。
- 耐久：同一格里还是那件东西、磨损多了，触发 `item_durability_changed`。用坏了消失的那一下看不出来（`debt.md`）。

### D3 判断

每个条件读成 `Arc<dyn Fn(&mut Env, &Done) -> bool>`，里面用 `loot::P` 的谓词。实体谓词放在 `this` 上（原版 `EntityPredicate.createContext`：origin 是玩家的位置，`this` 是那个实体）；`location` 谓词的参数是 `this`（玩家）、`origin`（方块中心）、`block`、`block_entity`、`tool`。

照 `SimpleCriterionTrigger.trigger`：先把全部对得上的收集起来，再逐个给，所以一次触发里前一个的奖励函数不影响后一个判断。同一个条件给过了（`award` 返回 false）不再触发，收回以后重新听。

`player_killed_entity` 等要看死掉的实体：生物死后还在 `Mobs` 里躺 20 刻，下一刻开头还查得到。

### D4 奖励的次序

照 `AdvancementRewards.grant`：经验（没有，跳过）→ 战利品表（放进物品栏，放不下的掉在脚下，成功放进的响 `entity.item.pickup`）→ 配方 → 函数（以玩家为源，静音，2 级权限）。奖励的函数里可以 `advancement revoke` 自己：先记下进度，再给奖励。

函数引起的触发（比如函数里 `give`）下一刻才判断，不会在一刻里绕圈。函数里 `advancement grant` 别的进度是当场的，照原版一层套一层；两个进度的函数互相给、又各自收回时原版会栈溢出，这里套到 64 层停下，写一条警告。

### D5 读文件

`<包>/data/<名字空间>/advancement/**.json`，后面的包盖掉前面的。来源和战利品表一样（官方 jar、模组 jar、数据包）。一份写错只丢那一份，原因进 `failed`；原版是整次重载失败，这里照函数、战利品表已有的做法。引用不存在的父进度的，进度本身在（命令按 id 找得到），不进树（`AdvancementTree.addAll`）。

官方 jar 有 1866 份，要在载入时全部读出来（得知道谁在听什么）。每 256 份分给一个线程读。

条件里提到引擎没有的物品、方块：原版表里有的照常读，永远对不上；原版表里也没有的算写错。

### D6 引擎没有的触发器

58 种触发器的名字和字段都认，字段写错的报错。没有对应系统的不触发，名单写进 `debt.md`。

### D7 存档

`Commands::save` 里多一项 `advancements`：`{id: {"criteria": {名字: "yyyy-MM-dd HH:mm:ss Z"}, "done": bool}}`，照 `AdvancementProgress` 的写法，只存有进展的。读档时找不到的 id 留着不丢（原版丢掉并警告）：引擎里常见的情况是官方 jar 没装好就开了世界，丢掉就找不回来。重载时保留全部进度，按新的文件重新算完成没有。

### D8 提示

完成一个有 `display`、`announce_to_chat` 的进度：规则 `show_advancement_messages` 开着就往聊天栏说 `chat.type.advancement.<task|goal|challenge>`。`show_toast` 的放进 `Commands::toasts`，客户端每帧取走，照 `ToastManager`、`AdvancementToast` 画：从右边滑进来 600 毫秒，停 5 秒，滑出去；挑战响一声 `ui.toast.challenge_complete`。读档、重载时不弹。

客户端直接问引擎要，和侧边栏一样；等客户端不再拿着引擎时一起换成消息。

### D9 命令

照 `AdvancementCommands`：`from`（自己和子孙）、`until`（自己和祖先）、`through`（两者）、`only`、`everything`。反馈、失败、返回值照 `commands-scoreboard` 做的 `Tally`。

## Risks / Trade-offs

- [`inventory_changed` 有 1700 多个监听，捡一叠东西就要全部判断一次] → 物品条件只是比 id，量一下带官方 jar 时最坏一刻要多久，写进 `review.md`。量过：变一格 0.11 毫秒，一次变 36 格 4 毫秒，所以监听上抄一份物品的位掩码先粗筛，降到 0.007 和 0.9 毫秒。
- [载入世界多读 1866 份文件] → 分给几个线程读（D5）。带官方 jar 重载整个数据包（不只是进度）量过：一个线程 134～201 毫秒，分开读 106～135 毫秒。
- [漏记某处动作] → 每种会触发的触发器一个场景测试，走玩家真实的动作。

## Migration Plan

旧存档没有 `advancements`，读出来是空的。打开世界后身上已有的东西会触发一次 `inventory_changed`，原版的几个进度会马上完成，聊天栏多几行。
