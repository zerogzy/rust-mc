# multi-player-sim 欠下的

这次只让 `sim` 的接口收得下几个玩家。产品里仍然只有一个玩家，下面这些要到 `Game` 真放进第二个玩家时才看得出来，都归后面的 `multi-player`。

## `sim` 里还当成一个玩家的

- **宠物不记主人**：`TAME` 只是一个标志，谁都算主人，跟着走、坐下、不还手对每个玩家一样。要记玩家的 UUID，和 `playerdata/<uuid>` 一起做。
- **`Mobs::foe`（主人在打谁、谁在打主人）只有一个**，狗帮的是最近动过手的那个玩家。
- **`Event::Note`、`Event::Tip` 没写给谁看**：点动物得到的提示会发给所有人。
- **存档里牵绳只记"玩家牵着"**，读回来都算 0 号玩家的。

## `game` 里还当成一个玩家的

- `show.rs` 按下标 0 认玩家（`Push`、`Zap`、`Crush` 等），`mob_tick` 不看 `Out::hits`、`Out::push` 的编号。
- `world_tick` 只交一个中心；睡觉按人数跳夜、区块按几个中心加载没有做。
- `Level::brief`（commands-rules）每刻把 `Level::players` 整个换成这一个玩家：火的蔓延半径要看所有玩家。
- `interact.rs` 打动物时写死 `sim::mob::PLAYER`。

## 性能

没有量过十几个玩家时的开销：找最近的玩家是逐个比，每只动物每刻一到几遍。

`bench_hooks` 的爆炸一项慢了约三成五（53 → 68～78 µs 一次），原因没查实，见 `bench.md`。要查的话先用 `codegen-units=1` 加 fat LTO 把两边各编一份再比。
