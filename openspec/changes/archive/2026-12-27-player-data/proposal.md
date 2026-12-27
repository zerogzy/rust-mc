## Why

`multi-player` 以后一局里能有几个玩家，存档却只存得下一个：玩家写在 `world.json` 里，别人离开东西就没了。驯服的动物也不记得主人是谁，谁都能叫它坐下。

用户 2026-12-26 续期冲刺要把联机引擎做完；`第六波范围.md` 联机假设第 6 条定了玩家数据一人一份，照原版的分法。

## What Changes

- 玩家数据从 `world.json` 分出来，写在 `players/data/<uuid>.json`（26.3 的 `LevelResource.PLAYER_DATA_DIR`）。`world.json` 记 `singleplayer_uuid`。
- 重生点、末影箱、说过的提示跟着人走。末影箱原来全世界共用一个。
- 玩家进来读他那一份，没有就当新来的；离开时马上写。每次存档写在场的每个人。
- 驯服的动物记主人。只有主人能叫它坐、染项圈；它只跟主人、帮主人打架，别的玩家打它会还手。
- **BREAKING**：`world.json` 不再有 `player`、`level.spawn`、`level.ender`、`ranch.told`、`spawn_forced`。旧存档照样读得进来，存一次就成新样子；旧程序读不了新存档。

## Capabilities

### New Capabilities

- `player-data`：玩家数据怎么分、怎么读写，驯服的动物归谁。

### Modified Capabilities

- `content-registry`：「存档写全名」的物品场景换成新的文件。
- `game-authority`：「存档不变」换成“旧存档读进来，内容不变”。

## Impact

- `crates/client`：`save.rs`、`session.rs`，新文件 `save/players.rs`。
- `crates/game`：`Someone` 多末影箱；进来离开时把名单告诉动物。
- `crates/sim`：`Mob::owner`，`Mobs` 认主人；命令的 `Owner`、`execute on owner`。
