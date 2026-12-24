# Design

## Context

现状（都是查过代码的）：

- `sim::vitals::Effect` 是没有数据的枚举，56 项，名字、图标、翻译键、好坏都写死。玩家的效果是 `Vitals.effects: Vec<(Effect, 剩余刻, 等级)>`，很多地方直接读写这个三元组。
- 生物（`sim::mob::Mob`）没有效果列表，只有 `slow`、`glow` 两个计时，是森罗的物品打上去的，不存档。
- 命令是 `sim::hooks::Cmd`。玩家命令在 client 的 `hooks::apply` 执行，世界命令在 `Edits::exec` 执行，生物命令放进 `lv.mob_cmds`、由 `Mobs::run_level_cmds` 执行。
- 粒子在 `crates/client/src/entities.rs`，种类是枚举 `Kind`，`World::puff` 按名字分支，不认识的名字当成烟。`effect`、`sonic_boom` 是拿别的图近似的。
- 吃东西的结算在交互里做，交出的命令在同一刻执行；同一刻稍后 `camera.rs` 的 `world_tick` 走世界、处理爆炸对生物的伤害，然后 `fx.level` 放声音、粒子、算玩家受到的爆炸伤害。

原版参考（26.3）：`MobEffect`、`MobEffectInstance`、`LivingEntity.addEffect/tickEffects`、`ParticleType`、`ParticleResources`、`SingleQuadParticle`、`ServerLevel.sendParticles`、`ClientPacketListener.handleParticleEvent`、`ServerLevel.explode`、`EntityType.spawn`。

## Goals / Non-Goals

**Goals:** 见 proposal.md。

**Non-Goals**（逐条抄进 `debt.md`）：

1. 效果上的属性修饰（`addAttributeModifier`），等第三波的属性修饰符。
2. 无限时长（`-1`）、被高等级盖住的低等级效果到期后恢复（`hiddenEffect`）、渐入渐出（`setBlendDuration`）、环境效果的淡背景图标。
3. `applyInstantaneousEffect`、`onMobRemoved`、`onMobHurt`、`withSoundOnAdded`。
4. 原版效果在生物身上只做再生、中毒、速度、缓慢、抗性提升、发光；其余的挂着、计时、存档，不起作用。
5. 原版效果在玩家身上不冒粒子（现在就是这样；要不要冒由用户定）。模组注册的效果会冒。
6. 粒子的参数只有颜色（`ColorParticleOption`）；带方块、物品、目标位置的参数类型不做。
7. 原版粒子只做 D9 列出来的；其余的命令里写了会警告一次、不放。
8. 自定义渲染类型的粒子（`registerSpecial`、`registerSprite`）；粒子数量的设置项。
9. 延后的命令不存档（原模组的队列也只在内存里）。
10. 爆炸的来源实体、自定义伤害计算、`fire`；`TRIGGER` 当成不破坏方块；游戏规则不看。
11. 给生物设冻结、点燃。
12. 引擎没有的生物（骷髅、末影人这些怪物）生成不出来。

## Decisions

### D1 效果的编号

`Effect` 加一个变体 `Mod(u16)`，编号是模组效果的注册顺序。它仍然是 `Copy`，原来的三元组、匹配都不用改。模组效果的数据放全局表 `sim::effect`（`OnceLock`，`Built::install` 时装一次就冻结，和物品行为表一样）。

- `Effect::name()`：模组效果是完整 id（`rmc_test_a:bleeding`），原有的不变。`Effect::parse` 也认完整 id。`minecraft:` 前缀照旧由调用方去掉。
- `icon()`：`<命名空间>:mob_effect/<路径>`；`key()`：`effect.<命名空间>.<路径>`（路径里的 `/` 换成 `.`）。界面取贴图、取文字本来就能从模组 jar 读带命名空间的名字。
- `good()`（appleskin 判断有害用）：类别不是 `Harmful`。新加 `beneficial()`（图标分排用）：模组效果照原版 `isBeneficial()`，中性的排下面一排；原有效果沿用 `good()`，画面不变。

不选“效果换成 id 字符串”：要改几十处，还没了 `Copy`。

### D2 效果的行为

```rust
pub trait MobEffect: Send + Sync + 'static {
    fn should_apply_effect_tick_this_tick(&self, tick_count: i32, amplifier: u8) -> bool { false }
    /// 返回 false：效果当场去掉。
    fn apply_effect_tick(&self, c: &mut EffectCtx, amplifier: u8) -> bool { true }
    fn on_effect_started(&self, c: &mut EffectCtx, amplifier: u8) {}
    fn on_effect_added(&self, c: &mut EffectCtx, amplifier: u8) {}
}
```

类别、颜色、粒子在 `MobEffectProps`（`of(category, color)`、`particle(id)`）里，注册写 `r.mob_effect("bleeding", props, Bleeding) -> Effect`。

`EffectCtx` 给：目标是玩家还是哪只生物（`target()`）、位置、血量、血量上限、随机数、`hurt(f32)`（魔法伤害）、`heal(f32)`、`cmd(Cmd)`。`hurt`、`heal` 记下来，回调返回后由持有目标的一方执行；命令走已有的路。

### D3 加效果的规则

照 `MobEffectInstance.update`，但没有 `hiddenEffect`：等级更高的换掉；等级一样的时长取大的；等级更低的不动时长和等级。`visible`、`show_icon` 总是换成新的。这和现有 `Player::affect` 的时长、等级规则一样。每次加都调 `on_effect_started`；原来没有这种效果时先调 `on_effect_added`。

### D4 开关放在哪

三元组不动。`Vitals` 加 `flags: Vec<(Effect, EffectFlags)>`，只存不是默认值的。`Player::affect` 是默认开关，会清掉这种效果的记录；`Player::add_effect(MobEffectInstance)` 带开关。每刻清掉身上已经没有的效果的记录。

命令：`Cmd::AddEffect(MobEffectInstance)` 给玩家。原有的 `Cmd::Potion`、`Cmd::RemoveEffect` 不变。

### D5 生物的效果

`Mob` 加 `effects: Vec<MobEffectInstance>`。命令 `Cmd::AddMobEffect { mob, effect }`、`Cmd::RemoveMobEffect { mob, effect }`，生物不在或者死了就什么都不做。每刻在 `tick_one` 里走，死了不走，冻住（离玩家太远）的不走。伤害走 `wound`（环境伤害那条路）。

`run_level_cmds` 只有 `lv`，没有世界，而生成生物要触发生成事件、回调要随机数。所以把它不认识的命令留在 `lv.mob_cmds` 里，新方法 `Mobs::run_effect_cmds(v, env, lv)` 紧跟着取走执行。client 和 `modtest` 各加一行。

### D6 延后执行

`Cmd::After { ticks, cmds }`（照 MCreator 模组的 `queueServerWork`）。执行时把里面的命令逐条放进 `lv.later`（剩余刻, 命令）；`ticks` 小于 0 当 0。

每刻固定在一个地方放行：`Level::release_later()`，剩 0 的取出来，其余减 1。这一刻放行之前排进去的 `ticks = n`，正好在 n 刻以后的同一个地方执行，和原模组在 `ServerTickEvent.Post` 里取队列的算法一样。client 在世界走完、算爆炸伤害之前调；`modtest::Game::tick` 在世界走完以后调。

玩家重生时，队列里的玩家命令丢掉：原模组的闭包拿着旧的实体，重生后加到旧实体上，新玩家看不到。换世界时 `Level` 重建，队列就没了。队列最多 100000 条，满了丢掉新的、警告一次。

### D7 生成生物

`Cmd::SpawnMob { entity: Identifier, pos: IVec3 }`，照 `EntityType.spawn(level, pos, MOB_SUMMONED)`：放在这格底面中心，朝向随机，成年，叫一声。先触发生物生成事件，`Why` 加 `Summoned`；取消了就不出现。生成的不会走远消失（动物的 `removeWhenFarAway` 是假）。

id 到种类：模组实体类型按完整 id；原有种类里原版就有的 9 种（牛、猪、羊、鸡、狼、狐狸、猫、蜜蜂，以及 cc 已经列着的）认 `minecraft:<名>`，其余认 `betteranimals:<名>`，和电脑雷达报的 id 一样。引擎没有的 id 每种警告一次，什么都不出现。

### D8 爆炸

`Cmd::Explode { pos, power, interaction }`，`interaction` 照 `Level.ExplosionInteraction`：`None`、`Block`、`Mob`、`Tnt`、`Trigger`。`Tnt` 就是现有的 `Edits::explode`；`Block`、`Mob` 掉落按 `1/威力` 的概率逐个留下（`explosion_decay`）；`None`、`Trigger` 不动方块。声音、粒子、玩家和生物受伤走现有的 `Event::Explode`。

现有代码里爆炸伤生物的循环在执行命令之前跑，命令引起的爆炸会漏掉生物。改成：走完世界以后先把生物交出的事件并进来、执行一遍命令、放行延后队列，再跑这个循环。

冻结：`Cmd::Freeze(ticks)`，照 `setTicksFrozen`，直接换掉。现有代码在不碰细雪时每刻减 2，不用改。

### D9 粒子

sim 这边：`sim::particle` 有 `ParticleType { id, override_limiter }` 的注册（存在扩展槽 `Registrar::ext`），`Registrar::particle_type(path, override_limiter) -> Identifier`；命令 `Cmd::Particles(ParticleCmd { particle, color, pos, count, dist, speed })`，执行时变成 `Event::Particles`。两个构造函数：

- `Cmd::send_particles(id, pos, count, dist, speed)`：照 `sendParticles`。`count > 0` 时每个的偏移是正态随机数 × `dist`，速度是正态随机数 × `speed`。
- `Cmd::add_particle(id, pos, vel)`：照 `Level.addParticle`，就是 `count = 0`、`dist = vel`、`speed = 1`。

客户端这边（`modapi::client::particle`）：`ParticleRegistrar::register_particle_provider(id, provider)`（单独一个 trait，不往 `ClientRegistrar` 里加，少碰几个会话共用的文件）照 `RegisterParticleProvidersEvent.registerSpriteSet`。`ParticleProvider::create_particle(&self, c: &mut ParticleCtx) -> SpriteParticle`；`SpriteParticle` 是普通的结构体（位置、速度、寿命、重力、摩擦、大小、颜色、透明度、是否碰撞、是否全亮、用哪张图），构造函数照 `SingleQuadParticle` 的两个构造函数。还有带默认实现的 `tick` 和 `quad_size`，默认照 `Particle.tick`、`getQuadSize`。

模拟和画法放新文件 `crates/client/src/particles.rs`，不动 `entities.rs` 的 `Kind`。画法和现有粒子一样（面向镜头的方片，进同一个顶点列表）。总数上限 16384，满了丢最早的（原版每组也是这个数）。不带 `override_limiter` 的，离镜头超过 32 格不放（`Level.addParticle` 的规则）。

原版粒子用同一套接口写在 `crates/client/src/particles/vanilla.rs`，逐个照原版的粒子类：`angry_villager`、`heart`、`cloud`、`sneeze`、`composter`、`happy_villager`、`mycelium`、`dolphin`、`egg_crack`、`crit`、`enchanted_hit`、`damage_indicator`、`entity_effect`、`effect`、`instant_effect`、`witch`、`infested`、`raid_omen`、`trial_omen`、`end_rod`、`totem_of_undying`、`flame`、`small_flame`、`soul_fire_flame`、`copper_fire_flame`、`smoke`、`large_smoke`、`white_smoke`、`poof`、`spit`、`soul`、`sculk_soul`、`snowflake`、`squid_ink`、`glow_squid_ink`、`glow`、`wax_on`、`wax_off`、`electric_spark`、`scrape`、`lava`、`note`、`portal`、`reverse_portal`、`campfire_cosy_smoke`、`campfire_signal_smoke`、`sweep_attack`、`gust`、`small_gust`、`explosion`、`explosion_emitter`、`sonic_boom`、`bubble_pop`。引擎自己的 `puff` 不改，画面不变。

### D10 粒子的定义和贴图

启动烘焙贴图时，对上面的原版粒子和注册过的模组粒子，读 `assets/<命名空间>/particles/<路径>.json` 的 `textures`，每个 id 对应 `assets/<命名空间>/textures/particle/<路径>.png`，追加在现有额外贴图列表的最后（前面的层号写死在着色器里，不能动）。照 `ParticleResources`：

- 模组粒子没有定义文件、文件读不了、`textures` 是空的，警告一次，用缺失贴图。
- 某张贴图找不到，警告一次，这一张用缺失贴图。
- 注册了类型没注册客户端样子的，放的时候警告一次、不放（原版 `makeParticle` 返回空）。

### D11 效果冒的粒子

照 `LivingEntity.tickEffects` 客户端那半：身上有开着粒子的效果时，每刻 1/4 的概率冒一个，从这些效果里随机挑一种，位置在身体范围里随机，速度参数 (1, 1, 1)。粒子是 `entity_effect` 加效果的颜色；写了 `particle(id)` 的用那种。

玩家只算模组注册的效果（Non-Goals 5）。生物算全部有颜色的效果：原版效果的颜色照 `MobEffects`；森罗、农夫乐事这些没有颜色数据的不冒。

### D12 存档

- 玩家：`VitalsData` 加 `effect_flags`（效果名, 有没有粒子, 有没有图标），空的不写。
- 生物：`MobData` 加 `effects`（效果名, 剩余刻, 等级, 有没有粒子, 有没有图标），空的不写。

两个都带 `#[serde(default)]`，旧存档照常能读，存档版本号不动。模组卸掉以后，存档里它的效果读不出来，跳过（和现在不认识的效果名一样）。

### D13 试点

`table.rs` 的 `gains` 换成按字节码先后排的一串动作：加效果（带概率）、点燃、延后的效果、冻结、粒子、爆炸、生成（带概率）。必得的不取随机数，和现在一样。`queueServerWork(80, …)` 用 `Cmd::After`。`igniteForSeconds(15)` 用 `Cmd::Fire(15)` 加 `Cmd::Freeze(0)`（原版点燃会清掉冻结）。

骷髅、末影人、末影螨、烈焰人、蠹虫、幻翼、监守者引擎里没有，照样交命令，由 D7 警告一次；以后有了这些生物自动生效。只有变质鸡肉碗的鸡现在能出来。

`SONIC_BOOM` 照字节码是 `addParticle(x, y, z, 0, 2, 0)`，在脚底放一个。

### D14 虚弱

照 `MobEffects.WEAKNESS`：攻击伤害每级减 4，和力量一起在蓄力折算之前算，减到 0 为止。伤害是 0 时打不出伤害。

## Risks / Trade-offs

- `Effect` 加带数据的变体以后，`effect as usize` 编译不过 → 只有 `name()` 用到，改成查表。
- 爆炸伤生物的时机挪动 → 现有爆炸场景测试守着；命令引起的爆炸另有场景。
- 额外贴图多一百多张，贴图层数变多 → 收尾和 main 对照跑分，看启动日志里的层数有没有碰到显卡上限。
- 和并行变更 `mod-item-actions` 都改 `ItemBehaviour` 一带、`Cmd`、`camera.rs` → 新代码放新文件，这些文件只加几行；每组开始前合一次 main。
