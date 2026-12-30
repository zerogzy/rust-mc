# 留到以后的

- `level-set`：旧格式的世界要干净地拒绝：在世界列表或日志里说明这个世界是旧格式的，不能崩，也不能读一半（规划会话 2026-12-30 定）。规格里要有一条场景。
- `level-set`：`login`、`respawn` 里的 `is_flat` 要看主世界的生成器，不看玩家所在的世界（26.3 `ServerLevel.isFlat`，值在 `WorldDimensions` 里算）。
- `level-set`：电脑的目录用的是第一个用到电脑的世界的 `save_dir`（`host.rs` 的 `Store::machines`）。每个世界的 `save_dir` 都要是服务器那一个，不能是维度自己的目录，也不能空着（空着是临时目录，关掉就删）。
- `level-set`：世界停走或卸载时，那里的电脑要关掉：过时卸载、拿走 `Machines::waiting` 里的事和声音都等它自己的世界走刻，不走就一直留着，声音越积越多。
- `level-set`：新建的 `Mobs` 在第一次 `Level::brief_mobs` 之前当自己在主世界，加载世界时就要抄一次。
- `level-set`：没有玩家的世界里，生物的事件给出的时间和天气还是上一次有玩家时的（`Mobs::tick_all` 有玩家才抄）；`brief_mobs` 手里有 `Level`，可以整份抄过去。
- `level-set`：客户端手里那份 `Level`（`crates/client/src/session.rs`）一直当成主世界，`login`、`respawn` 里的维度没有记下来（换维度的部分在 `level-switch`）。
- `level-mods`：FTB 的传送点、家、`/back` 都只记坐标（`TeleportPos` 没有维度），传送点现在各个世界共用，在下界设的到主世界会去同样坐标的地方。
- `level-mods`：`systemdevice` 给 Lua 的维度写死主世界（`computer/src/machine.rs`），要把维度传给电脑线程。
- `level-switch`：人只听见同一个维度里电脑放的音乐（`server.rs` 的 `sounds`），现在没有测试，人能换维度时补。
- `dimension-rules`：`IntProvider` 过了范围检查、取样时仍可能溢出（`clamped` 里包一个跨度超过 i32 的 `uniform`）；`monster_spawn_light_level` 开始取样时要管。
- `level-switch`：`login` 要带上一个游戏模式（`ServerPlayer.getPreviousGameModeForPlayer`），还要随玩家存档（`previousPlayerGameType`）。不能直接填 `previous_mode`：新玩家的默认模式是用 `set_mode` 设的，会多出一个"上一个是生存"，`respawn` 现在就是这样。
- `level-switch`：世界出生点能在别的维度（`MinecraftServer.getRespawnData`），现在的包写死主世界。
- `entity-travel`：`Mobs::list` 按编号从小到大排，换维度的生物要拿新编号（原版也是新建一个实体）。
