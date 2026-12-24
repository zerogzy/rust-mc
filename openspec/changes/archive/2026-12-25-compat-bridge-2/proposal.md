# Proposal

## Why

兼容桥第一步（`compat-bridge`）让 jar 里的方块能用了，但 `Item` 子类的方法、事件监听、`ModConfigSpec` 都还不起作用：jar 装得上，吃了东西没有效果。这一步把这三样接到引擎已有的接口上，用 Spooky Foods 的原 jar 和手工移植版逐项对照来验收。范围照第三波的 `compat-bridge-2` 小节。

## What Changes

- 事件：桥的 `IEventBus` 真的收下监听（`addListener`、`register` 加 `@SubscribeEvent`、`@EventBusSubscriber`），`NeoForge.EVENT_BUS` 上的对到引擎现有的事件；引擎没有的事件写一条警告，模组其余部分照常。模组事件总线上触发启动阶段的几个事件。
- 物品行为：`Item` 子类重写的 `finishUsingItem`、`use`、`useOn`、`interactLivingEntity`、`appendHoverText` 由引擎回调 Java，`super` 转回引擎的默认结算；没重写的不进 JVM。
- 物品属性：`Item.Properties` 的 `food`、`usingConvertsTo`、`component(CONSUMABLE)`，`FoodProperties`、`Consumable`、`Consumables` 和几种 `ConsumeEffect`。
- Java 里能交出的命令：加、去效果，点燃、冻结、扣血、给物品、提示文字、生成生物、爆炸、粒子；延后执行（MCreator 的 `queueServerWork`）靠每刻事件跑起来。
- 配置：`ModContainer.registerConfig` 的 `ModConfigSpec` 对到 `mod-config`，读写 `run/config/` 里的 toml。
- `--mods` 没带某个有移植版的模组时，它的 jar 走桥。这是 `compat-bridge` 规格和 design.md D2 本来写的，现在的代码没照做，这次改对。
- 试玩视图 `bridge-play:eat`。

不做：带 Mixin 的 jar，Java 写的渲染器和界面，实体，联机。方块实体和菜单来得及再做。

## Capabilities

### New Capabilities

- `compat-bridge-events`：监听的几种写法、对到引擎的哪些事件、取消和改值、引擎没有的事件、出错、启动阶段的事件、每刻和延后执行、配置。
- `compat-bridge-items`：食物属性、物品方法的回调、Java 交出的命令、Spooky Foods 原 jar 和移植版一致。

### Modified Capabilities

没有（`docs/冲刺.md` 临时例外第 6 条）。

## Impact

- 代码：`crates/jvmbridge`（主要）；`crates/sim`（`behavior.rs` 加交命令的方法，`item_use.rs` 加几个取值方法，`hooks/config.rs` 加带校验函数的声明和按名字的枚举）；`crates/world`（`ItemProps` 加"是喝的"）；`crates/client`（`hooks::load_with`、试玩视图）；`tools/ci/test.ps1`。
- 依赖：不加。
- 玩家能感知的变化：jar 走桥的模组，物品效果、事件、配置开始起作用。
- 存档：格式不动。
