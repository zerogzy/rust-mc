## Context

- 存档在 `crates/client/src/save.rs`：`WorldData` 里有 `player: PlayerData`；重生点在 `LevelData.spawn`，它的俯仰在 `spawn_forced`，末影箱在 `LevelData.ender`，提示在 `ranch.told`。后台线程写盘，先 `.tmp` 再改名，留 `.bak`。
- `Game` 里每人一份的东西在 `Someone`（multi-player D1）。末影箱还在 `Level::ender`。
- 原版 26.3：`PlayerDataStorage` 读写 `players/data/<uuid>.dat`，坏了用 `.dat_old`，都坏了当新玩家并留一份坏文件；`PlayerList.loadPlayerData` 对房主读 `singleplayer_uuid` 那一份，存的时候写他现在的 UUID；`PlayerList.remove` 离开时马上存。
- 原版的主人：`TamableAnimal.isOwnedBy`、`canAttack`，`Wolf`、`Cat` 的 `mobInteract`、`wantsToAttack`。

## Goals / Non-Goals

**Goals:** 每个玩家的东西各存各的；宠物认主人；一个玩家时玩起来和原来一样。

**Non-Goals:** 统计和进度文件（`players/stats`、`players/advancements`，进度归命令乙）；骑着的动物跟玩家走（`RootVehicle`）；命令标签按人分（命令引擎只认 0 号位）。

## Decisions

**D1 一个人的文件。** `players/data/<uuid>.json`，内容是 `PlayerData` 原有的字段平铺，加 `version`、`respawn`（位置、偏航、命令定的俯仰）、`ender`、`told`。用 JSON 不用 NBT：和 `world.json` 一套工具，格式本来就是自己的。写法照旧：`.tmp`、`.bak`、改名。版本高于现在的拒绝，和 `world.json` 一样。

**D2 `world.json`。** 加 `singleplayer_uuid`。内存里的 `WorldData` 样子不变，还是世界加房主；写盘前 `split` 把房主的几样拆出去，读盘后 `adopt` 拼回来。旧存档里它们本来就在 `world.json`，不用拼，下次存自然写成新样子，不另写迁移。先写玩家文件再写 `world.json`，中途断电时旧的 `world.json` 里还有玩家。

房主的文件丢了，世界的默认模式、允不允许作弊就没处推，所以这两样在不是“生存、不允许”时总写出来。

**D3 房主。** 打开世界时房主读 `singleplayer_uuid` 那一份，不看他现在叫什么；存的时候写他现在的 UUID，并改 `singleplayer_uuid`。换了账号东西还在，照原版。

**D4 别人。** `session::join`：按 UUID 读，有就照着放，没有就是新来的，默认游戏模式、世界出生点。`session::leave`：取下来、交给后台线程马上写。后台还没写完他又进来时不能读到旧的，所以 `Save` 留着这次开局写过的每一份，先看它再看盘。没写成的下次存档再写。

**D5 读不了的玩家文件。** 正式文件坏了用 `.bak`；都坏了写警告，坏文件改名 `.damaged` 留着，当新来的，世界照样打开（原版如此）。版本太新的报错，文件不动：单人时世界打不开，联机时这个人进不来。

**D6 末影箱。** `Level::ender` 留在原处，代码都不用改；`Game::trade` 换人时一起换。

**D7 主人。** `Mob::owner: Option<[i32; 4]>`，存进动物的 `owner`。`Mobs::people` 是在场玩家的（编号，UUID），`Game` 每刻和进出时写。`Mobs::owned_by(m, who)`：记着主人就比 UUID；驯服了却没记主人的（旧存档、测试）算 0 号位 `PLAYER` 的，一个玩家时就和原来一样。

各处的规则照原版：
- 坐下、染项圈只有主人能；狼谁喂都回血，猫只有主人喂才回血；繁殖谁喂都行，小的归被放出它的那一只的主人。
- 跟主人：`focus` 在“拿着它吃的”之后先挑主人；主人不在场就不跟。
- 还手：打它的是主人才不还手。同族帮忙时也按各自的主人看。
- 帮主人：`foe` 从一个改成每人一个。主人打的、打主人的才帮；别人驯服的动物，猫狗不去打（现在就不打，不变）。
- 牧羊杖只叫自己的狗；`execute on owner`、`data` 的 `Owner` 给真的主人。`data merge` 写谁的 UUID 就归谁，没写就是没驯服（`readAdditionalSaveData`）。

**D8 牵着的绳子。** 房主牵着的照旧存 `Player`；别人牵着的存 `Other`，读回来找不到人，第一刻绷断掉一根拴绳。原版等 100 刻，记进 `debt.md`。

## Risks / Trade-offs

- [`save.rs` 别的线也在改] → 新代码放 `save/players.rs`，`save.rs` 只改交接的几处。
- [世界列表要多读一个文件才知道游戏模式] → 一个世界几 KB，读不到就空着。
- [测试写死了 `world.json` 的 `player`] → 规格跟着改的那两条场景（`物品写全名`、`旧存档读进来再存不变`）换成在新位置比同样的值，别的断言不动。
- [换了账号，宠物还认旧的 UUID] → 照原版。
