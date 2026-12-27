# 设计

## Decisions

### D1 玩家扩展 `PlayerExt`

原件靠一串 Mixin（`onJumpFromGround`、`onClimbable`、`onIsStayingOnGroundSurface`、`onGetEyeHeight`……）加 NeoForge 的 `LivingFallEvent`、`PlayerTickEvent.Post`。逐个做成事件要让每个处理器自己找到"这个玩家的跑酷状态"，这里合成一个 trait `sim::player::PlayerExt`，`Player.ext: Option<Box<dyn PlayerExt>>`，状态就在里面，跟着玩家走、能克隆。所有方法都有照原版的默认实现。

调要改玩家的方法时先把 `ext` 拿下来，调完放回去；这段时间里玩家自己的方法看不到扩展，所以模组里要用"算上自己"的值时自己加（攀爬、速度、跳起）。

登记：`Registrar::player_extension(工厂)`，最多一个，登记两次启动失败。`Game` 每刻开头发现有工厂、玩家身上没有时建一个，所以换玩家、重生、读档都不用另外管。不存档，和原件一样。

### D2 模型动作 `PlayerAnimation`

`RenderRegistrar::register_player_animation`，最多一个：`pre`（返回真 = 不跑原版的 setupAnim）、`post`、`rotate`（拿到原版 setupRotations 算好的矩阵，返回要用的：原样返回 = 不改，另给一个 = 换掉，乘上去 = 接在后面）、`camera`（第一人称的俯仰、翻滚）、`detached`（藏在方块里时强制第三人称）。参数是玩家、部分刻和六个部位的姿势。

### D3 粒子和声音

跑酷的粒子（方块碎屑、末地烛、方块碎掉）由扩展的 `take_particles` 交出，客户端照画。声音走模组自带资源里的 `sounds.json`。死亡原因"贴墙滑降磨伤"留在 `Cause` 里（存着的死亡消息要认得它），欠账里写明。

### D4 按键

按键在模组里登记，扩展在记录输入时直接看按键按着没有。单人的玩家物理就在客户端进程里；联机时本地玩家的移动也归客户端算，和原版一样。

### D5 改回原版的

`key.sprint` 默认左 Ctrl；"趴下"的设置项和按键去掉。自动趴下照旧。

## Risks

- 联机的会话在动 `crates/game`，这里只在每刻开头加一行，撞到时以它为准。
