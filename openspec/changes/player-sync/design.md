# 设计

照 `origin/main` `c8da209a` 和 `change/entity-sync` `ff78b7f3` 的代码写。开分支时先核对标了「开工先查」的几处。

## D1 发给谁、发哪些人

每个连接有自己的 `Seen`。`Seen` 加一项 `player`，一刻走完，对 `Game::ids()` 里除了他自己的每个人比一遍、发变了的。

照 `ServerPlayer.broadcastToPlayer`：

| 看的人 | 被看的人 | 发不发 |
| --- | --- | --- |
| 不是旁观 | 不是旁观 | 发 |
| 不是旁观 | 旁观 | 不发，已经发过的去掉 |
| 旁观 | 任何人 | 只发他正附着的那个 |

最后一行照原版的代码：`player.isSpectator()` 时返回 `getCamera() == this`，这里的 `this` 是被看的人，`getCamera()` 是**被看的人**的镜头。镜头平时就是自己，所以实际效果是：旁观的人看得见所有人，除了镜头正附在别的东西上的。按代码的实际效果做，上表最后一行改读作"被看的人镜头在自己身上就发"。

开工先查：`Server` 里的 `ServerPlayer` 怎么对上 `Game` 里的编号。现在 `Seen::send(&Game, ..)` 不知道自己是谁，要由 `dedicated-world`（联机丙）那边的对应关系给。没有的话在 `ServerPlayer` 加一个 `body: Option<u32>`，None 是还没落进世界，不发。

## D2 发什么

编号用 `wire(Class::Player, id)`。人走了以后编号会给下一个进来的人用：同一刻里一走一来，要先发 `remove_entities` 再发 `add_entity`，所以 `Entry` 里记着 UUID，UUID 变了就当换了人。

| 状态 | 包 | 说明 |
| --- | --- | --- |
| 出现 | `add_entity`，UUID 是档案的 | 名字和皮肤在玩家列表里，要先发 `player_info_update` |
| 位置、朝向 | 和生物一样，用 `entity.rs` 的 `Track` | `y_rot` 是看的方向，不是身体的方向（原版也这样） |
| 标志位 | 状态 `FLAGS` | 着火、潜行、疾跑、游泳、隐身、发光、张着鞘翅，位的次序照 `Entity.DATA_SHARED_FLAGS_ID` |
| 姿势 | 状态 `POSE` | |
| 血量 | 状态 `HEALTH` | 0 就是死了，客户端放倒下的动画 |
| 受伤 | `hurt_animation` | 客户端把 `hurt_time` 设成 10 自己往下数 |
| 正在用东西 | 状态 `USING` | 0 没有、1 右手、2 左手；望远镜、雪克杯、燃烧瓶三种姿势从手里的物品推 |
| 睡觉 | 状态 `BED` | 床的位置，没睡是空 |
| 手里、身上 | `set_equipment` | 六个槽位，变了的才发 |
| 饰品栏里看得见的 | 状态 `CURIOS` | 原版没有，编成字节；藏起来的不发 |
| 骑着谁 | `set_passengers` | |
| 挥手 | `swing_animation` | 从 `Interact` 的 `Event::Swing` 和 `lv.events` 的 `Swing` 来 |

- 物品怎么写用联机丁 `net-id-tables` 的 `server::stack::write`、`read`。它没合回以前用 `sync/item.rs` 的 `put_stack`。
- `hurt_time` 这样的倒计时不每刻发：发起点，两边自己数。
- 挥手的事件现在由谁取走，开工先查。权威一侧要在客户端取走之前看一眼，不能抢着取。

模组挂在玩家身上的数据（附件）这次不发。跑酷正在搬成模组，它的动作要发给别人时，照 NeoForge 的 `AttachmentType.sync` 给附件加一个"要发"的标记，记进 `debt.md`。

## D3 客户端怎么走

副本里存的就是 `sim::player::Player`，和生物的副本一样：画法、模组的渲染接口拿的都是 `&Player`，不用改。画面用不到的字段是默认值。

`sim::player` 加 `Player::follow(&mut self, to: Followed)`，照 `RemotePlayer.tick` 加 `LivingEntity.tick`：

1. 上一刻的位置、朝向存成 `_o`；`tick_count` 加一。
2. 放上这一刻收到的位置、朝向、标志位、姿势。`delta` 由两刻的位置差得出，鞘翅的翅膀要用。
3. `move_cloak`、趴下的进度、身体转向（`tick_head_turn`，目标由走的方向定）、步幅（`walk.update`）、`move_wings`、`gliding` 自己加一。

第 3 步的几行现在散在 `Player::tick` 和 `ride` 里，抽成一个函数，三处都调它，算出来的数必须和抽之前逐位相同（现有的玩家逐刻对照守着）。

生物的副本是"一刻的包收齐了再放"（`Entities::settle`），玩家照做：动作要用这一刻的全部状态算。

## D4 装备

副本里另放一份 `Inventory`，只填六个装备槽和饰品栏里看得见的几格。`Inventory::gear()` 原样能用，枪、背包、护甲、草帽这些画在身上的东西一个分支都不用加。

## D5 画

新 `client/src/people.rs`，`camera.rs` 画完自己以后调一次：

- 每个副本调 `player_model::build`，`Show::All`，旁观的画 `Show::Head`。
- 皮肤从玩家列表里他的档案取，`Wardrobe::skin(profile, server, true)`。
- 光照取他站的那格。视锥外的不画。
- 自己正附着的那个人不画。
- 藏在草丛里的（`hidden`）不画。

名字照 `LivingEntityRenderer.shouldShowName` 和 `EntityRenderer.extractNameTags`：

- 64 格以内（属性 `name_tag_distance` 的默认值）；潜行的 32 格以内。
- 隐身的、界面藏起来的（F1）、正被骑着的、自己正附着的，不显示。
- 队伍的名字规则照 `Team.Visibility` 四种。队伍数据发没发给客户端开工先查，没发就先当没有队伍，记 `debt.md`。
- 位置在头顶加 0.5 格，朝着镜头，每像素 0.025 格；底色是黑的 25%。没潜行的隔着墙也看得见，潜行的不行。
- 字用 `display_entities.rs` 里 `text_display` 的画法，它本来就有隔墙可见和底色。

## D6 验证

- `sim`：同一个玩家，一份走 `Player::tick`，一份只给位置和朝向走 `follow`，画面用的字段每刻相同。走、跑、潜行、趴、鞘翅、骑、传送各一段。
- `server` 加 `client`：一个 `Game` 里两个人，两条内存连接，逐刻比副本和真的。
- 画面：测试视图加一个 `people`，五个人各一种姿势，拿着不同的东西，头顶有名字；和第三人称画自己的同姿势截图比。

变异检查两处（续期第 12 条）：UUID 变了不当换人；`follow` 里身体转向的目标写成看的方向。

## 风险

- `Player` 很大，每个别的玩家存一整份。几十个人没有问题，几百个人时再说。
- `player-state`、`prediction-move` 都要改 `replica/` 和 `sync/`：新代码放新文件，`mod.rs` 各加一行。
