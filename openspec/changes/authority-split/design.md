# 设计

## Context

现状见 `rust-mc-wt\demo\联机拆分清单.md` 第 2、3 节。全部在主线程上：`App::world_frame` → `Controller::frame` → 每刻。规格和现有测试守着玩法，这里只改状态放在哪、谁能碰。

## Goals / Non-Goals

- 目标：以后搬进独立 crate 时，`Game` 能整个拿走。
- 不做：把权威逻辑搬出 `client`、动作枚举、拆 `Streamer`、预测、换线程，任何协议上的事。

## Decisions

### D1 两个结构

`crates/client/src/game.rs` 的 `Game` 放权威状态。`Controller` 就是本地状态，另有一个字段 `game: Game`。没有再套一个 `Local`：那样本地字段的几百处用法也要改路径，和别的会话的冲突翻倍，换不来别的好处；下一步把 `game` 从 `Controller` 里拿出去就分开了。

| 归 `Game` | 留在 `Controller` |
|---|---|
| `player`、`inv`、`lv`、`mobs` | `camera_type`、`fov`、`sensitivity` 等选项，`toggles`、`keys`、`mouse` |
| 时间 `time`、掉落物 `drops` | `acc`、`pt`（一帧跑几刻、插值） |
| `spawn`、`spawned`、`settle`、`search`、`respawning`、`life` | `hands`、`needle`、`real`、`warborn`、`scope_zoom`、`nausea`、`hide_cam` |
| `sleep`、`sleep_timer`、`morning` | `open`、`pack`、`toolbox`、`manual`、`pocket`、`survey`、`projector`、`say`、`note`、`tips` |
| `ride`、`seat`、`belt_split`、`belt_chute` | `charge`（按住空格几刻） |
| `ess`、`cmd`、`pack_work`、`told`、`ticks`、`sim_radius` | `eff`、`interact`、`guns`、`reach` |

`interact`（挖掘进度、吃东西、准星）和 `guns` 两边的状态都有，现在分不开：它们直接改 `player`、`inv`、`lv`。这一步整个留在本地，记进 `debt.md` 给 ②。

只碰权威状态的方法搬成 `impl Game`；两边都碰的留在 `Controller`。

### D2 `Game` 往外说话

`Game` 里原来直接写 `say`、`note`、`tips` 的地方，改成往 `Game::out: Vec<Out>` 里放（`Say`、`Note`、`Tip`）。`Controller` 在每次调用之后马上取走，后到的盖掉先到的，和现在一样。`interact.rs` 的 4 处全局量（面团拉到哪、串咬到第几口）改成 `Interact` 的两个字段，`Controller` 每刻在交互之后抄给画手的代码；没有走 `events`，那样现有测试里数事件的断言会变。

一刻里准星指着哪一格、有没有按潜行、快捷栏上方的提示，由 `Controller` 当参数传进来。地震勘测仪的烟和读数偏差原来用声音的随机数，改用掉落物的，烟走 `lv.puff`，和别的世界粒子一起出来。

`game.rs` 和 `game/` 不引用 `gfx`、`crate::gui`、`crate::sound`、`crate::fx`、`crate::hand`、`winit`，用一个读源码的测试守住。它调用的 `interact::edit`、`hooks`、`cc_jobs` 等还在 `client` 里，那些模块自己的问题留给 ②。

### D3 时间

```rust
pub struct Time { now: f64, old: f64, pub speed: f64, pub paused: bool }
```

- 一刻的最后推进一次：`now += 倍率 × speed`，倍率照现在的 `time_rate`（睡觉 110，平时按设置分白天黑夜）。现在也是先跑刻、后推进时间。睡到早上、时间停着也能睡到早上的规则照旧，挪到同一处。
- 画面用 `old` 和 `now` 按 `pt` 插值；直接改时间（命令、面板拖动、读档）时两个一起改，不会扫过去。比现在晚不到一刻，太阳一刻走 0.015 度，看不出来。睡觉时一刻走 110，插值后仍然是平滑的。
- 设置里的昼夜速度是权威一侧的规则，放 `Game::day_speed`，应用选项时写入。
- 命令改时刻直接改 `Game::time`，`cmd.clock` 这个中转去掉。
- 等地形加载、等重生点时不跑刻，但现在时间照走。保持这样：这时每满一刻只推进时间。
- 暂停时 `dt` 是 0，时间不走，和现在一样。

和现在的差别，都是有意的：
- 一帧里补跑几刻时，现在这几刻看到的是同一个时刻，改后各走各的。
- 存档里的 `time` 现在带帧长造成的小数，改后倍率是 1 时是整刻数。格式不变。

### D4 掉落物

`Drops { list, rng, next_id }` 放 `Game`，`pop_resource`、`spawn_item`、`scatter_from`、`throw` 和每刻的移动、合并、拾取跟着搬。`entities::World` 只剩粒子。

- 先后不变：一刻里先走粒子，再走掉落物和拾取。
- 随机数原来和粒子共用一个，分开以后各用一个，起始种子一样。掉落物弹开的方向和改前不会逐次相同，分布不变。
- 碰撞用的 `move_box`、`on_belt` 和 `Rng` 跟着搬到 `game` 下面，粒子反过来用它们。
- `session::open`、`save`、`close` 不再另收掉落物和时刻，从 `Controller::game` 里拿。
- 被捡起来飞向玩家的 3 刻动画仍记在掉落物上（`picked`），留给 ④。

### D5 结算和表现分开

`Fx::level` 拆成：

1. `Game::settle(&mut self, w) -> Vec<Show>`：按原来的次序处理 `lv.events`，改玩家、生成掉落物，同时按原来的次序写出 `Show`。
2. `Fx::show(&mut self, list, 看的人在哪)`：放声音、粒子、盖子和烟花。只拿到 `Show` 和玩家的位置，改不了 `Game`。

`Show` 的分类和字段名照 26.3 的包：

```rust
pub enum Source { Weather, Blocks, Neutral, Players }
pub enum Show {
    /// ClientboundLevelEventPacket。2001 方块碎了（data = 方块），2002 药水瓶碎了（data = 物品）。
    LevelEvent { event: u32, pos: DVec3, data: BlockId },
    /// ClientboundSoundPacket。spread：放的时候音高再随机加减多少。
    Sound { sound: String, source: Source, pos: DVec3, volume: f32, pitch: f32, spread: f32 },
    /// ClientboundLevelParticlesPacket。dist = 往各个方向散开多大。
    LevelParticles { particle: Particle, pos: DVec3, dist: DVec3, count: u32 },
    /// 命令和效果放的粒子，参数原样带着。
    Particles(ParticleCmd),
    /// ClientboundExplodePacket。volume = 4 的才出烟（和原来的 loud 一样）。
    Explode { center: DVec3, radius: f32, volume: f32 },
    // 26.3 没有对应包的，或者现在的数据还对不上的，各自一种：
    Lid { pos: IVec3, open: bool }, Ring { pos: IVec3, dir: usize },   // 以后并成 BLOCK_EVENT
    Survey { pos: IVec3 }, Crash { wood, leaves }, Trail { pos, vel }, Firework { pos, vel, tag },
    Flip { pos, i }, Tap { pos }, Flushed { pos, stack }, Bounce { pos, high }, Parkour(..),
}
pub enum Particle { Named(&'static str), Item(BlockId) }
```

玩家身上攒着的声音、粒子（`p.sounds`、`p.puffs`、`p.pk.fx`、`p.sprung`、`p.vitals.bubbles`）在 `settle` 的最后也写进表里。

`Mine`（定向采矿爆炸）在表里就是一条 `Explode`，威力 5、音量 4，和它原来放的声音、烟一样。

音高的随机留在表现里，原版的爆炸也是客户端自己随机。地震勘测仪让屏幕往哪边歪原来用的是声音的随机数，结算不能碰声音，改用掉落物那个随机数；歪的方向仍是玩家数据（`vitals.hurt_dir`），不另发事件。

### D6 不动的

枪的命中（`guns.frame` 在帧里算）、`Fx` 里读世界放的环境声和机器动画、`interact` 和 `guns` 的归属。都进 `debt.md`。

## Risks / Trade-offs

- 改动面大、别人也在改 `main.rs` → 先做一次纯搬字段的提交，照编译器报的位置改，马上合 main；后面每组小步走。
- 现有测试守不到的先后 → 每刻的主流程不重排，只在原位置换成调用；合回前拿 main 的截图逐张比。

## Migration Plan

存档格式不变，不用迁移。回退就是回退合并提交。

## Open Questions

没有要先问用户的。
