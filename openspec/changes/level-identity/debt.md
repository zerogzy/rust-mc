# 留到以后的

- `level-set`：`login`、`respawn` 里的 `is_flat` 要看主世界的生成器，不看玩家所在的世界（26.3 `ServerLevel.isFlat`，值在 `WorldDimensions` 里算）。
- `level-switch`：`login` 要带上一个游戏模式（`ServerPlayer.getPreviousGameModeForPlayer`），还要随玩家存档（`previousPlayerGameType`）。不能直接填 `previous_mode`：新玩家的默认模式是用 `set_mode` 设的，会多出一个"上一个是生存"，`respawn` 现在就是这样。
- `level-switch`：世界出生点能在别的维度（`MinecraftServer.getRespawnData`），现在的包写死主世界。
- `entity-travel`：`Mobs::list` 按编号从小到大排，换维度的生物要拿新编号（原版也是新建一个实体）。
