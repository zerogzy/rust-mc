# net-effects 设计

照的是 26.3 的 `ServerLevel`（`playSeededSound`、`levelEvent`、`sendParticles`、`explode`、`runBlockEvents`）、`PlayerList.broadcast`、`SoundEvent.getRange`、`ClientPacketListener`（`handleSoundEvent`、`handleParticleEvent`、`handleLevelEvent`、`handleExplosion`、`handleBlockEvent`、`handleStopSoundEvent`）、`LevelEventHandler`。

## Goals / Non-Goals

**Goals**：`Ticked` 里的 `shows`、`guns`、`missiles` 和 `Game::shows` 全部走包，客户端只照包放；单人和联机同一份代码。

**Non-Goals**

- 客户端自己预测、当场放的：放方块、敲方块、脚步、物品使用的声音（`fx.event`、`fx.after_move`）。原版也在客户端放。联机时别人听到这些声音要服务端另发，等动作走包（多人那一批）再做。
- 机器和环境的动画（`ieanim`、`ambient`、`home::Rig::tick`）读的是方块实体和世界，归区块和方块实体的同步。
- 捡起掉落物的声音：原版由 `ClientboundTakeItemEntity` 带出来，这个包在 `entity-sync` 里发。叠到它上面以后在收包处放，之前照旧读 `Ticked.picked`。
- 挥手（`Ticked.swing`）和身上电脑的样子（`Ticked.looks`）不是表现，归实体那一批。
- `ClientboundSoundEntity`：现在没有跟着实体走的声音要发，不写没人用的代码。
- 几个玩家各在哪：`Game` 现在只有一个玩家，远近都按他算；`multi-player` 合回后换成各人的位置，只改一行。

## Decisions

### D1 什么时候发、什么时候放

`Server::effects(&mut Game, Option<&mut Ticked>, 方块)` 在 `chat` 之后、`send` 之前调。它取走 `Ticked.shows`、`Ticked.guns`、`Ticked.missiles`，另外取走 `Game::shows`（两刻之间开枪攒下的），变成包发出去。

- 一刻走完：`Local::ticked` 里调，同一刻里写进副本，`Camera` 接着照副本放，和现在同一刻，不晚。
- 两刻之间：开枪在画面帧里发生，`Guns::act` 执行完动作当场要出弹道和枪声。`Link` 加一个 `local`、`replica`，动作之后调 `Local::effects` 走一趟，再从副本取出来放。

取走以后 `Ticked` 里是空的，客户端想直接读也读不到。

### D2 `Show` 变成哪个包

| `Show` | 包 | 发给多远以内的（照原版） |
|---|---|---|
| `Sound` | `ClientboundSound`，音高的随机部分在服务端算好 | 音量大于 1 是 16×音量，否则 16 格；`playsound` 的不看远近 |
| `StopSound` | `ClientboundStopSound` | 都发 |
| `LevelEvent` 2001、2002 | `ClientboundLevelEvent` | 64 格 |
| `LevelParticles`、`Particles` | `ClientboundLevelParticles` | 512 格，见下 |
| `Explode`，音量 4 | `ClientboundExplode` | 64 格 |
| `Explode`，别的音量 | 只有声音，变成 `ClientboundSound` | 同声音 |
| `Lid`、`Ring` | `ClientboundBlockEvent`，b0 = 1，b1 是开没开、往哪边响 | 64 格 |
| 其余 | `rust_mc:show`（D4） | 64 格；枪的弹道、晃镜头、飞着的都发 |

- `playsound` 的声音该给谁听、放在哪，命令已经照 `PlaySoundCommand` 算好了，再按远近筛一次会把 `minVolume` 那条路筛掉。
- 粒子：原版平常 32 格，`particle … force` 是 512 格。引擎交出的 `ParticleCmd` 不记是不是 `force`，注册时写了 `override_limiter` 的又要在远处也放，所以服务端按 512 格发，客户端照旧按 32 格和 `override_limiter` 筛，看到的和现在一样。
- 2001 的 `data` 是方块编号，同原版。2002 原版是药水的颜色，我们的药水粒子没有颜色，瓶子渣要知道是哪种瓶子，所以写物品编号，记在 `debt.md`。
- `LevelEvent` 的位置是方块坐标。2001 本来就在方块中心；2002 落到方块上，照 `LevelEventHandler`。
- `BlockEvent` 的 `block`：钟写钟的编号，别的写那一格的方块。客户端看 `block` 是不是钟，决定是响还是开盖。

### D3 声音和粒子写名字

声音照 `SoundEvent.STREAM_CODEC`：先一个变长整数，0 表示后面直接写名字和固定范围，n 表示注册表里第 n−1 个。原来的包只有编号，补成 `SoundHolder::{Reference, Direct}`，我们都发 `Direct`：声音的名字散在模组和资源包里，没有两端都有的表。

粒子原版只有编号这一种写法。两端没有同步过粒子表，我们自己的粒子（`blast`、`happy` 等）又不在原版的表里，所以 `particle` 改成名字，`Explode` 里的两处一样。内容注册表同步以后再换回编号，记在 `debt.md`。

自己的粒子写 `rust_mc:<名字>`，客户端交给 `World::puff`；别的交给 `put_particles`。`rust_mc:level_chunk` 已经用了这个命名空间；登记模组时没有保留它，真有模组叫 `rust_mc` 才会混，不在这里加检查，记在 `debt.md`。

`options`：模组的粒子也能带颜色、大小、方块，按粒子类型定编码的话两端都要知道是哪种粒子，所以不分类型，统一写一个字节说明有哪几样，后面跟着颜色、大小、编号；都没有就是空的。

包的字段变了，`PROTOCOL_VERSION` 加一。`chunk-sync` 也要加，后合的那个再加一。

### D4 自己的包

`rust_mc:show`：`kind`（变长整数）加 `data`（字节，上限同别的不定形数据，2 MiB）。各种怎么编在 `server/src/effects.rs`，读和写放在一起，客户端调它的读，和 `entity-sync` 的做法一样。

- 14 种一次性的：`Survey`、`Crash`、`Trail`、`Firework`、`Flip`、`Tap`、`Flushed`、`Bounce`、`Parkour`、`GunHit`、`Burst`、`Smoke`、`Rumble`、`Launch`。
- `Missiles`：飞着的榴弹、火箭、手雷现在各在哪。有的时候每刻发，没有了再发一次空的。只走世界的一刻（刻速加快）不推进飞行物，那一刻 `Ticked.missiles` 是空的，要看 `Game` 里是不是真没有了。
- 枪的特效名、飞行物的物品名在权威一侧是 `&'static str`，读回来要找同一个名字，不为收到的字符串永久占内存。特效从客户端画得出来的那张固定的表里找，表里没有的客户端本来就不画；飞行物从枪的数据里找，找不到的整个包不要。
- `Firework` 的 `tag`、`Flushed` 的物品带的是本进程表里的编号，只有内存连接时才对，和 `entity-sync` 的物品一样，记在 `debt.md`。
- 读不出来的（长度不对、编号超出方块表）整个包不要，打印一次，不断开、不崩。

### D5 客户端

`replica/effects.rs`：`Effects` 认上面这些包，变回 `Show`，按收到的次序攒着；`take()` 取走。变回 `Show` 是为了放的那一段（`Fx::show`、`Guns::show`）不改，两边对照容易。

`Fx::show` 拆成两个：`show` 只放，`tick` 推进烟花和蜂蜜滴落，每刻只调一次。原来 `Guns::show` 也调 `Fx::show`，烟花一刻走两步。

`Camera`：一刻走完先 `let list = replica.effects.take()`，枪认的归枪，其余归 `Fx`。刻速冻结时世界没走，`shows` 本来就是空的，枪的照样放，和现在一样。

攒着的最多 4096 件，多了丢最早的：客户端卡住时不无限长。

### D6 守护测试

`crates/client/src` 的非测试代码不许出现 `.shows`（`Game` 和 `Ticked` 的）、`t.guns`、`t.missiles`。做法照 `net-commands` 的那一条，名单里写明例外。

## Risks

- 开枪改成走一趟包：内存连接不编码，多的是建包和取包，跑枪的试玩核对手感没有变。
- `entity-sync`、`chunk-sync` 都改 `replica/mod.rs`、`sync/mod.rs`：新代码都在新文件里，共用文件只加几行。
