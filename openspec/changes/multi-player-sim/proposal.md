## Why

联机拆分清单 3.1 G：`sim` 里到处写死"只有一个玩家"。生物的 `mob::Env` 只装得下一个玩家，`Level::tick` 只有一个中心，爆炸、铁砧、烟花、扔出去的瓶子拿 `bodies[0]` 当玩家。服务端要带两个以上的玩家，这些得先去掉。

这一批不依赖联机甲的 `embedded-server`，只动 `sim` 和 `game` 里调它的几行。`Game` 里真的放多个玩家、睡觉按人数跳夜、玩家数据一人一份、区块按多个中心加载，等"方块和区块"那一批接上以后做。

## What Changes

- 玩家也有实体编号：`mob::PLAYER` 是 0 号玩家，`mob::player_id(n)` 从它往下数，`mob::is_player` 判断。`Env` 加 `who`。
- `Mobs::tick_all` 收一组玩家：放动物、补动物、冻住、收走都按各玩家算；每只动物挑它该理的那个玩家（目标、牵着它的、拿着吃的、最近的）。`Mobs::tick` 留着，等于只有一个玩家。
- 打中玩家、把玩家挤开都写明是哪个玩家；牵绳记着谁牵的；掉落照打死它的那个玩家手里的东西算。
- 模组的 Goal：`EntityRef` 能指任何一个玩家，找玩家、跟食物、看玩家、挨打还手都照原版在所有玩家里挑。
- `Level::tick_all` 收一组中心：随机刻、降水、打雷走各玩家周围区块的并集，重叠的只走一次。
- `Body` 带实体编号；爆炸对每个玩家各算露出多少，铁砧砸到谁算谁，绑在身上的烟花跟着放它的人，瓶子前 5 刻不打扔它的人，树朝离得最近的玩家的反方向倒。

只有一个玩家时结果和以前逐项相同（同一个随机数次序）。

## Capabilities

### New Capabilities

- `multi-player`：世界里有几个玩家时，生物、区块刻和世界里的东西各照谁算。

### Modified Capabilities

（无）

## Impact

- `crates/sim`：`mob/`、`level.rs`、`grow.rs`、`weather.rs`、`firework.rs`、`timber.rs`、`food/kt.rs`。
- `crates/game`：`tick.rs`、`show.rs`、`interact.rs`、`cc_jobs.rs` 里跟着改的几行；`client` 的 `save.rs`、`things.rs`、`main.rs` 各一两行。
- 测试里构造 `Env`、`Body`、`Event::Explode`、`Event::Squash` 的地方补字段，断言不动。
- 不改存档格式，单人玩起来没有变化。
