# Design

## Context

动机见 proposal.md 的 Why。和做法有关的现状：

- InControl 的 7 个钩子各写各的，有的在 client，有的在 sim：

  | 钩子 | 位置 | 所在 |
  |---|---|---|
  | breakevents | `client/src/interact.rs` `destroy()` | client |
  | leftclicks | `client/src/interact.rs` `start_destroy()` | client |
  | rightclicks / placeevents | `client/src/interact.rs` 右键流程开头 | client |
  | effects | `client/src/control.rs` `effects()`，由 `camera.rs` 每刻调用 | client |
  | spawn | `sim/src/mob/mod.rs` `populate()` | sim |
  | loot | `sim/src/mob/mod.rs` `loot()` | sim |

  规则存在全局 `OnceLock`（`RULES`）里；世界时间、天气靠 client 每刻调 `set_world` 写进全局原子量（`CLOCK`、`WEATHER`）；`random` 条件用全局 xorshift（`SEED`）。同一个进程里没法用两套规则，测试也不能并行。
- 玩家的数据分在两边：`sim::player::Player`（位置、血量、效果）在 sim，`Inventory`（物品栏、盔甲）在 client。世界的方块也在 client，sim 只通过 `View` 读，通过 `Edits` 批量改，再由 client 写回。
- `Mobs` 和 `Level` 是两个独立的东西，client 分别持有。
- 爆炸（`level.rs` `explode_loud`）自己算掉落、直接 `set` 成空气，不走 `destroy`。
- `Edits.smelt`（瞬间熔炼）由 client 在挖之前从玩家效果里算好赋值，在 `destroy` 里换掉落；`Edits.hat`（草帽）同样由 client 赋值，在 `dig` 里额外掉东西。
- client 只有可执行程序（`main.rs`），没有库，所以 `crates/client/tests/` 用不了。现有的 client 测试是 `#[cfg(test)]` 模块，比如 `interact.rs` 末尾用 `Flat` 测试世界跑交互。
- sim 的集成测试（比如 `crates/sim/tests/machines.rs`）自己实现一个 `View`，用 `Level::new(seed)` 和 `Edits` 推进。
- `Level::new` 有 86 处调用，`Mobs::new` 有 21 处。

## Goals / Non-Goals

**Goals:**

- 模组的定义、列表、启动检查、事件总线都定下来，以后的变更只往 `Registrar` 上加能力，已经写好的模组不用改。
- 事件触发的位置尽量放在 sim，让它能在不开窗口的测试里验证，以后服务器也能直接用。
- 没人订阅时，事件的开销只有一次分支判断。
- InControl 规则的语义不变（有意的偏差见 D10），并去掉它的全局变量。

**Non-Goals:**

- 方块和物品的注册、名字的命名空间、方块行为 trait、模组数据附件、存档、世界加载和保存事件（第二个变更）。
- 客户端扩展点，以及把 `crates/client` 拆成库和可执行程序（第三个变更）。
- 服务器接入：服务器现在没有 `Level`，等它有了玩法再调用同一个 `build`。
- 运行时加载模组、第三方模组、模组自己定义的事件。
- 把 `Inventory` 挪到 sim。
- 覆盖所有移除方块的路径：本变更只管 `destroy`、爆炸，以及"拆掉方块"命令。流体冲掉、活塞推掉这些直接改状态的路径，以后按需要再接。

## Decisions

### D1 模组是一个常量描述，不是 trait

```rust
pub struct ModDef {
    pub id: &'static str,              // 命名空间
    pub deps: &'static [&'static str], // 依赖的模组 id
    pub init: fn(&mut Registrar),      // 启动时调用一次
}
// 每个模组 crate：pub const MOD: ModDef = ModDef { id: "incontrol", deps: &[], init };
```

- 模组本身没有需要保存的状态：要处理器带着的东西，在 `init` 里由闭包捕获；以后挂在世界上的数据走数据附件（第二个变更）。所以 `trait Mod` 的 `self` 没有用处，而 trait 对象不能有关联常量，模组列表也就没法写成常量。
- 规矩：`ModDef` 永远只有这三个字段，新能力都加成 `Registrar` 的方法。这样已有的模组一行都不用改。
- 考虑过：`trait Mod`（理由同上）；属性宏自动注册（太隐蔽，审查时看不出装了什么）。

### D2 处理器是闭包

`Registrar::on::<E>(prio, impl Fn(&mut E, &mut Ctx) + Send + Sync + 'static)`。InControl 在 `init` 里读规则，用 `Arc` 交给各个闭包带着，不再用全局变量；每个测试可以建自己的事件总线、用自己的规则，并行跑。考虑过函数指针：带不了状态，只能回到全局变量。

### D3 模组列表在 `crates/modlist`，手写

```rust
pub static ALL: &[&ModDef] = &[&incontrol::MOD];
```

- 列表决定初始化顺序和同一优先级里的处理顺序，所以要能一眼看到，加一个模组就是 diff 里的一行。
- 放在 `crates/` 而不是 `mods/`：`mods/` 下面只放模组；列表负责把模组装进游戏，属于框架。
- 考虑过：`inventory`、`linkme` 这类分布式注册（顺序取决于链接顺序，不确定）；`build.rs` 扫目录（顺序藏在规则里）。
- 启动检查放在 `sim::hooks::build(mods, env) -> Result<Hooks, String>`：id 格式（照 `Identifier.isValidNamespace`：`[a-z0-9_.-]`、非空、不是 `..`）、不是 `minecraft`、不重复、依赖存在而且排在前面。client 在启动最早的地方调用它，替换现在 `main.rs` 里的 `sim::control::load(&paths::rules())`；返回错误时打印信息，以非 0 退出码退出。

### D4 统一开发接口是门面 crate `crates/modapi`

依赖关系：

```
world <--- sim (hooks: Hooks/Registrar/ModDef/events/Ctx/Cmd)
             ^
             |
          modapi  (只重新导出模组能用的)
             ^
             |
       mods/incontrol  (只依赖 modapi)
             ^
             |
          modlist (ALL)
             ^
             |
          client
```

- 模组的 `Cargo.toml` 只依赖 `modapi`，不直接依赖 `sim` / `world`；共用部分也不许依赖 `client` / `gfx` / `audio`，因为服务器没有图形。Cargo 检查不了这两条，由审查守住。
- `modapi` 重新导出的内容以 InControl 实际用到的为准（`ModDef`、`Registrar`、`Prio`、各事件、`Ctx`、`Cmd`、`Actor`、`BlockId`、`reg()`、`id_of`、`Stack`、药水效果的名字解析、生物种类名、`IVec3` / `DVec3` 等）。清单写在 `modapi/src/lib.rs` 的文档里。不够用时往 `modapi` 加，不在模组里绕过。

### D5 事件总线的结构

- `Hooks` 里每种事件一个字段，字段里是排好序的 `Vec<(Prio, 模组序号, 注册序号, Box<dyn Fn>)>`。触发时先看是不是空的，空就直接返回；不按 `TypeId` 查表。这一版的事件都定义在 sim，种类固定，用字段最快。模组自定义事件以后需要时再加 `TypeId` 表。
- 排序键是（优先级，模组在列表里的位置，同一个模组里的注册顺序），建好以后冻结，运行中不能再订阅。
- 框架内的遗留处理器（D11）的模组位置当作 -1，排在所有模组前面。
- `Level` 和 `Mobs` 各持有一份 `Arc<Hooks>`。`Level::new(seed)`、`Mobs::new(seed)` 不变，默认是空的 `Hooks`；另外加 `set_hooks(Arc<Hooks>)`。这样 86 处和 21 处已有的调用都不用改，测试也可以各建各的。
- 优先级五档：`First`、`Early`、`Normal`、`Late`、`Last`。

### D6 处理器只读世界，改动交成命令

```
fire(&mut ev, ctx)
   |  handlers by order; ev.cancel stops the loop
   v
ctx.cmds (按交出顺序)
   +-- SetBlock / Break / Drop          --> sim 在触发处执行（Edits）
   +-- Give / Damage / Fire / Potion /  --> 交给持有玩家数据的一方：
       Message                              sim 里触发的事件 -> lv.events 里的玩家命令 -> client 每刻取出执行
                                            client 里触发的事件 -> 这一刻交互结束时执行
```

- `Ctx` 带：只读的 `View`、从 `Level` 来的世界信息（D9）、随机数（D12）、命令列表、当前嵌套层数。
- 被取消的事件交出的命令照样执行，这是 InControl 的语义（拒绝时动作照做）。
- 执行时机：破坏方块、放置事件没被取消时，交出的命令等挖掉、放下以后再执行（掉落按原来的方块算，和 NeoForge 先记下原状态一致；换上的方块不会被挖掉或盖掉，和改写前在这一刻末尾执行一致。破坏这边和原模组不一样，见 D10 第 5 条）；被取消时当场执行。其他事件在所有处理器跑完后执行。client 里触发的事件，命令放进 `lv.events`，在这一刻交互结束时（`Interact::tick` 末尾）执行。
- 每个 `Edits` 另有命令总数上限（10 万条），防止每层交出大量命令时层数上限挡不住总量；超了同样丢掉、只警告一次。
- 命令执行引起的事件在"层数 + 1"上触发。层数超过 8 时，交出的命令丢掉；每次玩家操作只打印一次警告。
- 玩家命令在 client 只有一个执行函数：由 `client/src/control.rs` 的 `apply` 改写而来，放在 `client/src/hooks.rs`。`Give` 放不下的掉在玩家脚下；`Drop` 从格子中心往上 0.2 扔出；`Damage` 按魔法伤害；`Fire` 取较长的着火时间；`Potion` 是（效果，刻，等级）；`Message` 写进快捷栏上方的提示。

### D7 各事件的触发位置

| 事件 | 位置 | 所在 | 说明 |
|---|---|---|---|
| `BreakBlock` | `Edits::dig`（`uses.rs`） | sim | 从 `interact.rs` `destroy()` 挪进来。`dig` 改为接收 `&Actor`（里面有工具、是否创造模式）；被取消就返回"没挖"，client 不再扣耐久、不加疲劳 |
| `BlockDrops` | `Edits::destroy`（`drop` 为真时）；爆炸算掉落处 | sim | 先算出列表，触发事件，再按列表掉 |
| `BlockBroken` | `Edits::destroy`、爆炸的移除处、`Break` 命令 | sim | 方块改掉以后触发 |
| `PlaceBlock` | `Edits::place`（`place.rs`），`plan` 之后、`put_placed` 之前 | sim | 取消就返回 `None`，调用方照旧不扣物品 |
| `LeftClickBlock` | `interact.rs` `start_destroy()`，条件和现在一样 | client | |
| `UseItemOn` | `interact.rs` 右键流程：Carry On 放下、抱起之后（原模组 Carry On 以 HIGH 优先级订阅 RightClickBlock，搬成了就取消这次事件，InControl 收不到），扳手拉线、拴绳点栅栏和主手副手之前（NeoForge 的 RightClickBlock 在物品 useOn 之前）；指着动物、展示框这些时不触发 | client | |
| `UseItem` | `interact.rs` 没指着方块的右键使用处，主手副手之前 | client | |
| `MobSpawn` | `Mobs::populate`（自然生成）；新的 `Mobs::spawn_egg`（刷怪蛋） | sim | `interact.rs` 里刷怪蛋放生物的代码挪进 `spawn_egg`，取消时返回 `None`，client 不扣刷怪蛋 |
| `MobDrops` | `Mobs::loot` | sim | 改成先收集掉落列表、触发事件，再按列表掉出 |
| `PlayerTick` | `camera.rs` 现在调用 `control::effects` 的位置 | client | 活着、没在睡觉时 |

没接上事件的分支（以后按需要再接）：`dig` 里森罗酒馆桶和黑板的拆除、海龟蛋和鸡蛋减一个、敲活塞头连带的底座，不触发方块被破坏事件或不带玩家；Effortless 建造的批量挖、放走 `dig_quiet` / `place`，不触发事件（改写前 InControl 也不管它们）；Carry On 抱起、放下方块不触发破坏方块、放置事件（原模组 Carry On 会自己发 BreakEvent / EntityPlaceEvent，breakevents、placeevents 能挡住搬运；改写前也不管）。

左键、右键、使用物品和玩家每刻在 client 触发，原因是交互的编排（哪只手、潜行绕过、右键延迟）现在都在 client。这和 NeoForge 一样：`RightClickBlock` 这类事件在客户端和服务器两边都触发。以后服务器有了自己的交互编排，在同样的位置也调用触发。

### D8 玩家信息 `Actor`

`Actor<'a> { player: &'a Player, held: Slot, offhand: Slot, armor: [Slot; 4] }`。借用 `Player`，处理器能读到位置、模式、效果等级（瞬间熔炼要用）；物品栏里的几格单独带上，因为 `Inventory` 在 client。事件因此带生命周期参数。以后要接脚本语言时，在桥接层把它转成纯数据。考虑过把效果拷成列表：要分配内存，而且只能拷出事先想到的字段。

### D9 世界信息从 `Level` 读

- 时间：client 每刻把累计的时刻写进 `Level` 的新字段 `clock`（就是现在传给 `set_world` 的那个值），代替 `set_world`。上下文给出 `clock % 24000` 和 `clock / 24000`。
- 天气：`Level.weather`。
- 方块、光照、能不能看见天空：`View`（`block`、`light`、`roof`）。
- 生物数量：client 每刻开始时，从 `Mobs` 数一遍活着的每种生物，写进 `Level` 的快照 `census`（按生物种类编号的计数数组）。这代替 `interact.rs` 里的 `herd` 和 `control::census`。`MobSpawn` 的上下文不用快照，直接数 `Mobs` 当前的列表，这样同一刻里先生成的也算在内，和现在 `populate` 的行为一样。

### D10 InControl 成为第一个模组

- 文件：`sim/src/control.rs` → `mods/incontrol/src/rules.rs`（规则的解析和匹配）；`client/src/control.rs` 里执行动作的部分改写成 D6 的玩家命令执行，留在 client；其余删掉。移动单独提交，见 tasks.md。
- `init`：从 `Registrar` 拿规则目录（client 传入 `paths::rules()`），读 7 个文件，用 `Arc<Rules>` 订阅 7 个事件，优先级都是 `Normal`。某个文件没有规则（`[]`）时不订阅对应的事件：行为一样，那个事件就没有处理器，事件总线直接跳过（D5）。写坏的文件和规则由 `rules::load` 返回要打印的信息，`init` 打印出来，测试也能直接断言这些信息。
- 动作对应的命令：`message` → `Message`，`give` → `Give`，`drop` → `Drop`，`damage` → `Damage`，`fire` → `Fire`，`potion` → `Potion`，`setblock` → `SetBlock`。`healthset` / `healthmultiply` / `healthadd` / `nodespawn` 改 `MobSpawn` 事件的字段；`item` / `remove` / `removeall` 改 `MobDrops` 的掉落列表。
- 和改写前有意不同的地方。现在 `rules/` 下 7 个文件都是 `[]`，玩家眼下感觉不到这些差别：
  1. 放置规则只在方块真正放下时判断，不再连带挡住方块自己的右键反应。原模组用的是 `BlockEvent.EntityPlaceEvent`，只在放下时触发，所以改写后更接近原模组。
  2. `random` 用上下文给的确定性随机数，不再用全局 xorshift。
  3. 掉落规则里的方块、光照、天空、数量条件按世界的实际情况判断。以前在 `Mobs::loot` 里方块一律当空气、光照当 (15,0)、数量当 0。改写后需要把 `View` 传给 `loot`。
  4. `effects.json` 在玩家睡觉时不生效（玩家每刻事件按规格在死了或睡觉时不触发）。改写前 `camera.rs` 在睡眠分支外面调 `control::effects`，只看活着没有，睡觉时照样生效；原模组挂在 `PlayerTickEvent.Post` 上，睡觉时也触发。所以这一条和改写前、和原模组都不一样，**待用户确认**（9.6 的报告里提出）：接受就保留这条；不接受就改规格 mod-events「玩家每刻事件」和 incontrol-rules 里 effects 的「睡觉时不看」，睡觉时也触发。
  5. breakevents 规则没拒绝时，在被挖的同一格 `setblock` 换上的方块会留下（命令在挖掉之后执行，D6）。改写前也是留下；原模组里 BreakEvent 在 `destroyBlock` 里触发，之后 `removeBlock` 不管这格现在是什么都挖掉，所以换上的方块会被挖掉（带 `blockoffset` 换别的格子的不受影响）。**待用户确认**（9.6 的报告里提出）：接受就保留；不接受就把破坏事件的命令改回挖掉之前执行、并按原方块算掉落。

### D11 瞬间熔炼和草帽是框架内的遗留处理器

- 食物模组还没迁，这两个处理器暂时放在 `sim/src/hooks/legacy.rs`，由 `build` 在所有模组之前注册（D5）。文件开头标注："遗留：属于森罗厨房 / 森罗烧烤，迁食物模组时搬进 `mods/`；别照抄这种注册方式。"
- 删掉 `Edits.smelt`、`Edits.hat` 和 client 给它们赋值的代码。处理器从 `Actor` 自己读效果等级和头盔格。
- 草帽以前是挖完以后另外掉东西，现在改成往 `BlockDrops` 的列表里加。掉出来的东西一样，只是随机数换成了 D12 的那一路。

### D12 处理器的随机数是单独的一路

`Level` 加一个 `hook_rng`，由世界种子派生（和 `Level` 自己的 `rng` 分开）；`Mobs` 同样加一个。触发事件前先把它拷进 `Ctx`，处理器跑完再写回，这样不会和 `&Level` 的只读借用打架。

单独一路的好处是：没有处理器抽随机数时，原有的随机序列一点不受影响，已有测试里依赖具体随机结果的不会变。这一路不进存档（存档格式不变），读档后从种子重新开始。

### D13 测试手段

- **sim 的场景测试**：`crates/sim/tests/scenario_mod_loading.rs`、`scenario_mod_events.rs`、`scenario_kaleidoscope_drops.rs`。照 `machines.rs` 的写法自己实现 `View`，测试用的模组就是测试文件里定义的 `ModDef` 常量，用 `build` 建事件总线再 `set_hooks`。sim 不依赖下面的 `modtest`，免得出现依赖循环、同一个 crate 编出两份类型。
- **`crates/modtest`**（新增，只做 dev-dependency）：给 `mods/*` 的测试用。提供：
  - 测试世界：y < 64 是石头的 `View`，可以写方块；
  - 用一组 `ModDef` 和规则目录建好 `Level` + `Mobs` + `Hooks`；
  - 挖、放、爆炸、刷怪蛋、杀生物的辅助函数（走 `Edits` / `Mobs` 的真实入口）；
  - 直接触发 client 那几个事件（左键、右键、使用物品、玩家每刻）的辅助函数，返回是否取消和交出的命令；
  - 临时规则目录 `rmc-test-<进程号>-<序号>-rules`，放在系统临时目录下，测完自动删除。
- **InControl 的场景测试**：`mods/incontrol/tests/scenario_incontrol_rules.rs`，用 `modtest`。规格里"物品栏多了钻石""快捷栏上方提示"这类结果，在这一层断言交出了对应的玩家命令。命令真的进了物品栏、显示出提示，由 `mod-events` 在 client 层的场景测试负责。
- **client 层的场景测试**：client 没有库，场景测试放在 `crates/client/src/scenario_mod_events.rs`，作为 `#[cfg(test)]` 模块挂进 `main.rs`。这和 `docs/review-and-testing.md` 规定的 `tests/` 位置不同，原因是用不了。先把 `interact.rs` 测试里的 `Flat` 世界和 `nobody()` 抽到 `crates/client/src/testkit.rs`（`#[cfg(test)]`），两边共用。
- **基准**：`crates/bench_hooks`（`cargo run --release -p bench_hooks`），属于端到端这一档，不进 `cargo test`。改前的数字是它还在 `crates/sim/src/bin/bench_hooks.rs` 时跑的；改后要测"InControl 用空规则 / 10 条规则"，得依赖 `incontrol`，而 `incontrol` 经 `modapi` 依赖 `sim`，留在 sim 里会成环，所以搬成单独的 crate（代码路径一样）。测四项：
  1. 在填满的测试世界里用 `Edits::dig` 挖 10 万格，平均每格耗时；
  2. 爆炸 1000 次；
  3. 自然生成跑 1000 刻；
  4. 生物数量快照每刻的耗时。

  改前的数字在动代码之前先跑出来（基准程序先按旧接口写）；改后分三种情况各跑一次：没有处理器、InControl 用空规则、InControl 用 10 条规则。另外 release 客户端 `--bench` 测改前改后的帧时间。
  验收：没有处理器时，挖和爆炸每格的耗时比改前慢不超过 2%；客户端平均帧时间比改前慢不超过 2%，1% 最低帧不变差。

## Risks / Trade-offs

- [左键、右键、使用物品、玩家每刻在 client 触发，以后服务器还得在同样的位置触发一次] → D7 的触发位置表写进计划.md 的"模组接口"一节；做服务器交互的变更必须照这张表接。
- [事件借用 `Player`，带着生命周期，以后接脚本语言不方便] → 到时候在桥接层转成纯数据；本变更不为脚本语言让步。
- [`interact.rs` 改动面大，容易把交互行为改坏] → 交互相关的场景放在 client 层测；另外保留并跑通 `interact.rs` 现有的测试。
- [`Mobs::loot` 改成先收集再掉，掉落的顺序可能变] → 场景测试按"掉了哪些、各几个"断言，不按顺序。
- [每刻数一遍生物有开销] → 用按种类编号的数组计数，不用字符串查找；基准第 4 项给出数字。
- [遗留处理器放在框架里，可能被人照抄] → 文件开头的遗留标注 + 计划.md 里写明；迁食物模组时删掉。
- [`modapi` 门面可能不够用，迫使模组绕过它] → 规定不够用就往 `modapi` 加，由审查检查模组的 `Cargo.toml`。

## Migration Plan

- 存档格式和规则文件的写法都不变，没有数据要迁移。
- 回退：本变更合回 main 时是一个 `--no-ff` 合并提交，回退它即可。
- 合并后，下一个变更按计划.md"模组接口"一节的路线做第二步（注册表、命名空间、行为 trait、数据附件、世界加载事件，加一个试点模组）。
