## Context

照原版 26.3 `server/commands/{DamageCommand,RideCommand,RotateCommand,SwingCommand,SpectateCommand,StopSoundCommand}`、`world/damagesource/`、`world/entity/Entity`（骑乘）、`server/level/ServerPlayer.setCamera`。

引擎里已有的：

- 玩家受伤 `Player::hurt_in(view, Cause, 伤害)`，生物受伤 `Mobs::hurt_from(...)`。`Cause` 是写死的一张表，护甲、抗火、难度各处按它 `matches!`。
- 玩家骑生物 `Game::ride`（驯鹿、上了鞍的猪，移动键给坐骑）、坐椅子 `Game::seat`；生物摞在生物头上 `Mob::on`。展示实体、掉落物没有骑着这回事。
- 挥手 `level::Event::Swing`，客户端播第一人称的手。
- 声音由客户端 `sound.rs` 按名字和类别放，混音器里的声音不记名字。

## Goals / Non-Goals

**Goals:** 六条命令照原版；骑着和旁观在画面上看得见，随存档；伤害种类能由数据包加。

**Non-Goals:** 骑着的实体碰撞箱合在一起；坐骑由骑它的生物驾驶；生物挥手的动作。

## Decisions

### D1 伤害种类

`damage_type.rs` 的 `DamageType{ id, message_id, exhaustion, scaling, effects, 标签 }`。`Loot` 多一种文件 `damage_type`，数据包和模组 jar 的由它读。官方那 51 种导出成 `vanilla_damage_types.txt`，不带官方 jar 也认得（CI 上没有 jar），文件里的盖掉表里的。标签照现有的标签表读，没有官方 jar 时用导出的。

`Cause` 是 `Copy`，到处都在用，所以加一种 `Cause::Typed(&'static DamageType)`，不改现有各种的行为。同一个种类只漏一份内存：按内容查重，重载数据包不会越漏越多。引擎有对应 `Cause` 的种类也走 `Typed`：命令要的是照种类的数据算，不是照引擎的特例算。`Cause` 上原来的几个 `matches!`（护甲、消耗、声音、死亡消息、火、难度、规则）各加 `Typed` 一支，查种类的标签。

### D2 damage 怎么打

- 玩家：照 `Player.hurtServer`、`LivingEntity.hurtServer` 的次序，走 `hurt_in`。难度缩放看 `scaling`：`never` 不缩，`always` 缩，`when_caused_by_living_non_player` 看凶手是不是生物。
- 生物：走 `hurt_from`，击退方向取伤害的位置（`at`，或者直接来源实体的位置）；种类有 `no_knockback` 标签的不退。凶手是玩家时照常算玩家打的（还手、掉落、进度）。
- 掉落物有 5 点血，`Health` 键存着；到 0 就没了。展示实体、`marker`、`interaction` 打不动，报 `commands.damage.invulnerable`。
- 伤害 0：玩家打不动；生物算打中（原版 `hurtServer` 返回真），不掉血。
- 死亡消息：有凶手时把名字接在键后面，写成 `键:=显示名`（`=` 表示照样写出来，不当作生物种类去翻译）。
- 命令打人时，玩家受伤的事件处理器看到的世界是空的（引擎正借着命令的宿主），记 `debt.md`。

### D3 谁骑着谁

`riding.rs`：`Commands` 里一张表，按骑上的先后记（骑的，坐骑），`EntityId` 作键。现有的 `Game::ride`、`Mob::on` 不动，查“骑着谁”时三处一起看。

- 每刻在生物、玩家、掉落物都走完以后，从最底下的坐骑往上摆：骑的位置 = 坐骑位置 + 坐骑的乘客点（按身体朝向转，第几个乘客取第几个点）− 骑的自己的坐骑点。点照 `EntityTypes` 抄（`passengerAttachments`、`ridingOffset`、玩家 0.6），没写的是身高、脚底。骑着的速度和摔落清零，走路动作停下。
- 玩家骑着时每刻的身体走 `Player::ride`，位置由宿主从表里问（`Commands::seat_of_player`）；骑上了鞍的猪、驯鹿仍然走 `Game::ride`（`Host::mount`、`Host::unmount`），照样能驾驶。按潜行下来。
- `marker` 不收乘客（`Marker.couldAcceptPassenger`）：骑它报 `commands.ride.mount.failure.generic`，`Passengers` 写在它身上的不召唤。
- 下来：从动物身上下来先找旁边八格里能站的（`Animal.getDismountLocationForPassenger`），都站不下和别的坐骑是站到碰撞箱顶上（`Entity.getDismountLocationForPassenger`）；坐骑没了就留在原地；不是活物的留在原地。
- 传送骑着的实体先下来；传送坐骑，骑着的一起走。
- 坐骑或骑的没了，那一条去掉。`kill` 坐骑不杀骑着的。

### D4 Passengers

`summon` 的 NBT 里有 `Passengers` 列表时，每一项照 `EntityType.loadEntityRecursive` 召唤一个（`id` 必须有，可以再套 `Passengers`），骑上去；某一项的 `id` 不认识就跳过它。`data get entity` 写出 `Passengers`（不含玩家，每一项带 `id`）。写 `Passengers`（`data merge`）照原版没有作用。

存档：表按 UUID 以外的现有编号键存（和标签同一套），读档时跟着重编号；玩家那条也存，读回来接着骑。

### D5 rotate

绝对和相对照 `forceSetRotation`；`facing` 用传送命令已有的 `LookAt`。玩家、生物、命令实体都转；掉落物没有朝向，照样成功。

### D6 swing

玩家推一条 `Event::Swing`；生物引擎里没有挥手的画面，只算进反馈的个数。`animation`（`none`、`whack`、`stab`）和 `duration` 解析、校验：`Event::Swing` 带上时长，`none` 不动手，`stab` 按 `whack` 画（记 `debt.md`）。

### D7 spectate

`Commands` 记玩家附在谁身上，不存档（原版也不存）。每刻：对象还在，就把玩家挪到它的位置和朝向，按潜行回来；对象没了也回来。客户端附着时视角用对象的位置、朝向和眼睛高度，按两刻之间插值；移动键和鼠标不起作用。不再是旁观模式时也回来。

跟踪范围是 0 的实体（只有 `marker`）不能附：`commands.spectate.cannot_spectate`。

### D8 stopsound

推一条 `Event::StopSound { source, name }`。`playsound` 原来把写的类别丢了，由客户端按名字猜，按类别停就停不准：改推 `Event::Play`，带着类别，没写是 `master`。客户端放声音时在混音器里记下声音事件的完整 id 和类别；停的时候照两个条件去掉，都没写就全停（`SoundManager.stop`）。音乐也算（类别 `music`）。每刻重报的循环声音停了以后不出声，直到不再报它。

## Risks / Trade-offs

- [`Cause` 多一种，漏改的 `matches!` 会静悄悄按“不是”算] → 场景测试把有特殊处理的标签各试一种。
- [表按编号记，读档后编号会变] → 和标签、UUID 走同一套换编号的代码，存档测试覆盖。
- [每刻摆位置的花费] → 表是空的时直接返回；只走表里的。
