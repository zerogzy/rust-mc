# 设计

## 现状

- `EntityId::Player` 没有编号，意思是"轮到的那个人"。`Game::as_player(id, f)` 把一个人换到 `Game` 的字段上，连同引擎里他的那一份（`commands::Own`）。命令执行时引擎从 `Game` 里拿出来，`Host`（`Seen`）借着整个 `Game`，所以执行到一半没法换人。
- 单人时只有一个人，0 号位，编号 `mob::PLAYER`。

## D1 玩家实体带编号

`EntityId::Player(u32)`，编号就是生物那边的实体编号（`mob::player_id`）。`Commands::who()` 是正换在上面的人，`Commands::myself()` 是他的 `EntityId`。

`Commands::people: Vec<(u32, Me)>` 是在场的人，按进来的先后，由 `Game::name_people` 填。名字、UUID 和编号互查都看它；没填过的宿主（`TestHost`）只有 `me`。

## D2 换人

`Host::turn(id, engine) -> bool`：把 `id` 换到上面来，`engine` 是正在执行的引擎，里面他的那一份一起换。`Game` 的实现是把引擎放回去、`exchange`、再拿出来，和 `as_player` 走同一条路，不另写一份换的字段。

命令那边只用 `Ctx::on(e, f)`：`e` 是另一个玩家时换上来跑 `f`，再换回去；别的情况直接跑。换人严格按后进先出嵌套，各人在 `Game::others` 里的位置因此不变。

规矩：**碰 `Host::player()`、`slot()`、`give()`、`message()`、引擎里 `Own` 那几样之前，那个人必须在上面。** 只读位置、朝向、模式这些的用 `Host::body(id)`，不用换。

考虑过给 `Host` 的每个方法加玩家编号：`slot`、`give`、`riding`、`mount`、`set_respawn`、配方、进度……二十来个方法，每个宿主都要跟着改，而换人一处就够。

## D3 选择器

`Selector::find` 的候选从"一个玩家"换成 `Host::ids()` 的每个人，条件判断（`fits`）包在换人里，所以 `level`、`nbt`、`advancements`、`predicate` 不用另写。没有人在场时一个也选不到（现在会选到空着的 0 号位）。`selector/online.rs` 和 `find_online` 删掉，管理命令用 `find`，再把编号变成名字和 UUID。

次序照原版：`@a` 是进来的先后（`PlayerList.getPlayers`），`Host::players()` 也改成这个次序，不管正换着谁。

## D4 对几个玩家做的命令

`Ctx::players` 返回选到的编号。命令照原版的循环对每个人 `on` 一遍，结果记进 `Tally`。原版里几处不是简单相加的照源码：`give` 返回人数；`gamemode` 只数变了的；`experience set` 有一个人成就算成，一个都不成才报错；`playsound` 数听得到的，一个都听不到报 `commands.playsound.failed`；`clear` 分一个人和几个人的失败。

## D5 执行者和听反馈的人

`Source::entity` 是别的玩家时，执行最后那个命令前换上他（`Ctx::execute`），换执行者的那几步（`Modifier::Map`）也一样。`Ctx` 记着开始时是谁（`origin`）：反馈和报错给他，照原版 `withEntity` 不换 `source`。`sendSystemMessage`、`sendChatMessage` 不一样：执行者是玩家就直接发给执行者，不是才给 `source`（`Ctx::system`）。

## D6 跟着人走的东西

共用的表（标签、多出来的 NBT、谁骑着谁）按 `EntityId` 记，换人时不动。编号会重用，所以人离开时 `Commands::part(id)` 把他的标签、NBT 拿进 `Own`，骑乘解开；进来时 `Commands::meet` 放回去。

`Own` 的标签、NBT、配方、进度写进玩家存档的 `commands`（没有内容就不写）。单人的房主照旧在 `world.json` 的 `commands` 里，读旧存档不变。专用服务器没有房主，`Commands::save` 不写玩家那几项。

## D7 `data modify … compute`

语法树和 `compute` 命令一样（`default|block <位置>|entity <目标>`，再接 `float|integer <提供器>`，没有 `scale`）。算不出来、不是有限数的是 0（`getFloat`、`getInt`），不报错，和 `compute` 命令不同。得到一个 `Float` 或 `Int`。

## 风险

- `Trigger` 那边在引擎以外记的"玩家亲手打的"（`Hit::player`）不知道是谁：写成 `EntityId::DOER`，`settle` 时换成正在结算的那个人。所以命令换人做事（`Ctx::on_settled`）时，换之前、换回去之前各结算一次。
- 一条 `execute as @a` 里每人换两次，换的是几十个字段的交换，不分配；几十个人的服务器上不是问题。
