## Context

包早就定义好了（`protocol::game::{commands,misc,scoreboard}`），两端没接。照现成的写法：服务端 `sync/` 一类一个文件，和发过的比，变了才发；客户端 `replica/` 一类一个文件，画面从那里读，单人和联机走同一条路。

## Decisions

### D1 对话框的内容用 NBT 传

同原版。编码用 `net-display` 写好的 `sim/src/commands/nbt_bytes.rs`，原样拿来，两边合到一起时是同一份。`Dialog` 读进来时把原来的 `Tag` 留着，发的就是它，两端用同一个 `Dialog::read`。

连着服务器时，画面只看副本里的对话框，不读影子世界的 `engine.dialogs()`：`server-thread-default` 要让影子世界不再读数据包。

### D2 注册表怎么给

- 专用服务器：配置阶段的 `registry_data` 带 `dialog` 注册表，`update_tags` 带它的标签，同原版。
- 进游戏以后和现在的不一样时，发一个自己的包 `rmc:dialogs`，内容是整个注册表。用得着的有三处：单人的内存连接在打开世界之前就进了游戏阶段；局域网的监听不拿着 `Game`；我们的 `/reload` 会重读对话框（原版不会，要重进）。
- 服务端记着每条连接配置阶段给的是什么（`ServerEvent::PlayerJoined` 多带 `registries`），一样就不发。
- 命令打开的对话框在注册表里就发名字，写在命令里的发内容（`Holder<Dialog>`）。`rmc:dialogs` 和 `show_dialog` 在同一条通道上，先发的先到。

### D3 附身

- 服务端：附的对象变了就发 `set_camera`，看回自己发自己的编号。附着时玩家的身体每刻放到对象那里，客户端报来的位置和朝向不要；看回自己的那一刻传送他一次，免得他照旧报附身之前的位置（原版 `setCamera` 也传送）。
- 客户端：每刻看一次对象在哪、朝哪，画面在两刻之间插值；生物用头的朝向（`LivingEntity.getViewYRot`）。对象还没收到时先看自己的，收到了再换。联机时自己的身体跟着放过去：要哪些区块、声音从哪听都看它。
- 命令实体（展示实体、标记）的线上编号新开一类 `Class::Thing`。它们自己还没同步，等 `net-display`；在那以前单人直接从 `Game` 取。

### D4 路标

- 谁给谁发照 `WaypointTransmitter`、`ServerWaypointManager`，算在 `game::waypoint`。隐身、潜行、戴头颅的不发。
- 三种目标照原版：对象的区块他那边有就给方块；没有、332 格以内给区块；更远给方向，转过 0.5 度才更新。换种类、换图标时先 `Untrack` 再 `Track`。
- 编号：玩家是他的 UUID。生物用 `add_entity` 里给的那个（线上编号），客户端才对得上是哪只。颜色由服务端算好放在图标里，因为没有颜色时要按真的 UUID 算，客户端没有它。
- 客户端照 `TrackedWaypoint`：给了方块的，对象就在 3 格以内时用它这一帧的眼睛，否则用方块的中心；给区块的用区块中间；只有方向的算地平线。附着的对象自己不画。

## Risks / Trade-offs

- 每刻替每个人把发信号的生物扫一遍 → 只在走完一刻时算；范围是 0 的生物最先排除。
