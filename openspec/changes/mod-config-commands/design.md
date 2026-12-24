# Design

## Context

- 事件总线在 `crates/sim/src/hooks/`。模组的 `init(&mut Registrar)` 在启动时跑一次；扩展槽 `Registrar::ext::<T>()`、`Hooks::ext::<T>()` 按类型存任意数据。`Env` 只有规则目录，很多测试用字面量构造它。
- 客户端启动：`hooks::load` 扫 jar、`modlist::start` 跑所有 `init`、存下 `Hooks`。
- 聊天栏：`App::say_line` 按第一个词 `match` 写死的指令，`essentials::hints` 给补全候选，`chat.rs` 的 `hint` 按最后一个空格切词、按前缀筛。单人游戏，没有"允许作弊"的开关，写死的作弊指令谁都能用。
- Carry On 的搬运逻辑在引擎里（`sim/src/haul.rs`、`client/src/interact.rs`、`camera.rs` 的 `drop_carry`），模组只有画法。

对照的资料：`reference/NeoForge-26.3` 的 `ModConfigSpec.java`、`RegisterCommandsEvent.java`；`reference/原版源码-26.3` 的 `Commands.java`、`EntityArgument.java`、`EntitySelectorParser.java`、`BrigadierExceptions.java`；FML loader 12.0.17 的 `ConfigTracker`、`ModConfig`；night-config 3.9.0 的 `TomlWriter`、`TomlParser`；brigadier 1.3.10、四个试点 jar 的字节码；`测试服/config/` 里原件真实写出来的文件（只读，用来核对格式）。

## Goals / Non-Goals

**Goals:** 见 proposal.md。默认配置下，四个模组和搬运的行为和现在完全一样。

**Non-Goals**（逐条记进 `debt.md`）：

1. 文件改了自动重读（`ConfigWatcher`）、`ModConfigEvent`、运行中改值再保存（`ConfigValue.set/save`）、配置界面。改了文件重启生效。
2. `STARTUP` 类型（注册时立即加载）；`SYNCED` 按世界覆盖和联机同步（能注册，按普通文件读）；`defaultconfigs/`；`worldRestart`、`gameRestart` 标记。
3. Brigadier 的重定向、分叉、单条建议的提示文字；选择器的条件 `[...]`（报错）；除 D6 列的以外的参数类型。
4. Carry On 里引擎没有对应逻辑的配置项：写进文件、照常校验，改了没有效果。清单见 D5。
5. Waddles 的 `dropExp`：引擎的动物不掉经验，改了没有效果。

## Decisions

### D1 声明和加载分开，不改 `Env`

`init` 里声明配置时只登记，建好以后由客户端调一次 `Hooks::load_configs(&Path) -> Result<(), String>`。没调过时配置值是默认值，所以现有测试和工具不会碰磁盘。这和 NeoForge 的先后一致（注册在构造时，加载在之后的加载阶段）。有意的偏差：NeoForge 在加载之前 `get()` 会抛异常，这里给默认值。

`load_configs` 先 CLIENT、再 LOCAL、再 SYNCED，同类型按注册顺序；然后按注册顺序调"配置目录好了"的回调。再调第二次，值不变。

另一种做法是给 `Env` 加配置目录字段、在 `init` 里直接读。没选：要改所有构造 `Env` 的地方（别的会话也在改），测试还会顺带写文件。

### D2 接口

```rust
let mut b = ConfigSpec::builder();
b.push("general");
let drop_fish: ConfigValue<bool> = b.comment("Enable that ...").define("dropFish", false);
let alpha: ConfigValue<f64> = b.comment("...").define_in_range("alpha", 0.65, 0.0, 1.0);
b.pop();
r.register_config(ConfigType::Client, b);              // appleskin-client.toml
r.register_config_as(ConfigType::Local, b, "carryon-common.toml");
r.on_config_dir(|dir: &Path| { ... });                 // 自己的格式
```

- `ConfigValue<T>` 是 `Arc` 里的 `OnceLock<T>` 加默认值，`get(&self) -> &T`，能克隆进闭包。每次 `build` 各有一份，不用全局变量，测试之间互不影响；读一次只是一次原子读，界面每帧读没有负担。
- 构建器方法照 `ModConfigSpec.Builder`：`comment`（可多行）、`push`、`pop`、`define`、`define_in_range`（`i32`、`i64`、`f64`）、`define_in_list`、`define_list`、`define_list_allow_empty`、`define_enum`。名字里带 `.` 的分成多级。
- 声明错误（重名、空白注释、`push` 或结束时有没用掉的注释、默认值过不了自己的校验、范围反了、`pop` 多了）收在构建器里，注册时变成启动错误，写明模组 id 和配置项。NeoForge 在这些地方抛异常，效果一样是起不来（重名是例外：原件后一个盖掉前一个，这里也算错误）。
- 两个模组登记了同一个文件名：启动失败，报错含文件名和两个模组 id（照 `ConfigTracker` 的 "Detected config file conflict"）。

### D3 文件的读、改正、写

照 `ConfigTracker.loadConfig` 和 `ModConfigSpec.correct`：

- 没有文件：建目录，写默认值。
- 能解析但不正确（缺项、值过不了校验、注释不一样、有多余的项）：写警告，备份，改正，写回。
- 解析不了：写警告，备份，按默认值重建。
- 建不了、写不了：启动失败，报错含文件名（原件抛 `RuntimeException`）。

改正的规则：有范围的数字超出时夹到边界；别的不合法的值换成默认值；列表去掉不合格的元素，去完空了又不许空、或者根本不是列表时用默认值；子表不是表时换成新的；多余的项删掉。改正后保留文件里已有的先后，缺的项加在后面。

备份名照 `backUpConfig`：`appleskin-client-1.toml.bak`，最多 5 份，旧的往后挪。写文件先写同目录的临时文件再改名。

toml 解析用 `toml_edit`（只开 `parse`；`Cargo.lock` 里已有这个版本）。写出自己写（`config/toml.rs`），照 night-config 的 `TomlWriter`：表内缩进一个 tab，注释是 `#` 直接接原文，子表之前空一行，双精度数照 Java `Double.toString`，换行用系统的（Windows 是 CRLF）。没用 `toml_edit` 写，是因为格式要和原件逐字节一样，调它的装饰比直接写还长。

### D4 AppleSkin、Waddles、Mouse Tweaks

- 每个模组的 `config.rs` 从常量改成一个装着 `ConfigValue` 的结构，`init` 里建好、克隆进各个处理器。
- Waddles 的 `dropFish` 在原件里是企鹅死的时候才读：`EntityClass::should_drop_loot` 之外加 `should_drop_loot_by(Fn() -> bool)`。引擎不读模组实体的战利品表（现状，写警告），而且 jar 里的战利品表放错了目录、原件里打开它也不掉东西，所以打开以后只是多一条启动警告。这条警告在注册时按值判断，改成加载配置之后判断。
- `darkostoDefault` 打开后没有名字的企鹅用 `darkosto` 贴图。
- Mouse Tweaks 用 `on_config_dir`，照 `Config.read`、`save`：Java `Properties` 的键值，没有文件时按固定顺序写 8 行（换行是 LF）；读不懂的数字用默认值；已有的文件不改写。

### D5 Carry On 的配置

模组把 `settings` 里引擎有对应逻辑的项交给引擎：`r.legacy_haul_rules(Fn() -> haul::Rules)`，存在扩展槽里；`haul::rules(&Hooks) -> Rules`，没登记过时是默认值（等于现在的常量）。这是遗留衔接，Carry On 的逻辑迁成模组以后删。

| 配置项 | 引擎里的作用 |
| --- | --- |
| `maxDistance` | `haul::REACH` |
| `maxEntityWidth`、`maxEntityHeight` | `Mobs::liftable` 的 1.5、2.5 |
| `maxEntityStackLimit`、`stackableEntities`、`entitySizeMattersStacking` | `Mobs::heap` |
| `heavyTiles`、`heavyEntities`、`blockSlownessMultiplier`、`entitySlownessMultiplier`、`slownessInCreative` | `Load::burden` |
| `pickupUnbreakableBlocks`、`pickupAllBlocks` | `haul::movable` |
| `hitWhileCarrying` | 搬着时能不能挖、打 |
| `facePlayer`、`rotateEntitiesSideways`、`renderArms`（client） | 模组的画法 |

没有对应逻辑、改了没效果的：`scaleDistance`、`relativePlayerScale`（引擎没有这两个属性）、`pickupHostileMobs`（引擎现在本来就能搬敌对生物，和 jar 的默认值不一致，是早就有的偏差，这次不改行为）、`allowBabies`、`useWhitelist*`、`dropCarriedWhenHit`、`useScripts`、`placementStateExceptions`、`pickupPlayers`、`modelOverrides`，以及白名单、黑名单、自定义条件三个分类。

照搬的原件现象：分类的说明文字落在这个分类第一个配置项的注释上面（原件先 `push` 再 `comment`）；`fileName` 不带类型，文件名是 `carryon-client.toml`、`carryon-common.toml`。

### D6 指令

`r.register_commands(|d: &mut CommandDispatcher| d.register(literal("carryon").then(...)))`。NeoForge 在每次加载数据时触发事件，这里在 `init` 时直接调一次。

- 节点：`literal(name)`、`argument(name, ArgumentType)`，方法 `then`、`requires(Fn(&CommandSource) -> bool)`、`executes(Fn(&mut CommandContext) -> Result<i32, CommandError>)`、`suggests`。同名节点合并照 `CommandNode.addChild`：后来的执行函数盖掉旧的，子节点合并，权限条件保留先注册的。
- 参数类型：`Bool`、`Integer{min,max}`、`Long`、`Float`、`Double`、`String`（`Word`、`Phrase`、`Greedy`）、`Player`、`Players`。
- 解析照 `CommandDispatcher.parseNodes`：没权限的节点当作不存在；有同名字面量就只走它，否则试各参数；多条路取读得最远、没有错误的。错误和位置照 `Commands.finishParsing`，文字用原版的语言键。
- 玩家选择器：名字、`@s`、`@p`、`@a`、`@r`。单人游戏里它们都是执行者。`@e`、`@n` 报"只允许玩家"；带条件 `[...]` 报错说明还不支持；别的名字报"未找到玩家"；UUID 照原版报"只允许玩家"。执行者的名字固定是 `Player`。
- 执行函数拿到 `CommandContext`：取参数、`source`（名字、权限等级、位置）、只读世界 `Ctx`（能交 `Cmd`）、`send_success`、`send_failure`、`legacy_carry`。
- 执行函数恐慌不接住，和别的处理器一样。

### D7 权限等级

`PermissionLevel` 照原版 5 级（`All`、`Moderators`、`Gamemasters`、`Admins`、`Owners`）。单人玩家按 `Owners`：引擎没有"允许作弊"的开关，现有的作弊指令也都没有限制。原版单人世界没开作弊时是 0 级，所以这里比原版宽。要不要加开关是用户要定的事，在收尾说明里提。

### D8 接进聊天栏

- `say_line` 最后的 `_` 分支里：第一个词是某个模组指令的根，就交给分发器，否则照旧报未知指令。写死的指令因此天然优先；重名时启动写一条警告。死着的时候照现状，除了 `/help` 都不执行。
- 反馈按行进聊天栏：成功白色，失败红色。错误的第二行是出错位置之前最多 10 个字、剩下的、`<--[此处]`，整行红色（聊天栏一行只有一种颜色，和写死的指令报错一样）。
- 补全：根指令加进第一个词的候选；第一个词是模组指令时，候选由分发器给。沿用 `chat.rs` 按最后一个空格切词的做法，所以带空格的建议补不了。
- 执行之后的 `Cmd` 走 `crate::hooks::apply`，和事件处理器交的一样。

### D9 `/carryon` 和两个遗留命令

照 `CommandCarryOn` 的字节码注册四棵树。文字是写死的英文字面量，照搬（`Cleared 1 Item!`、`Placed 0 Items!`；只有数量等于 1 时用单数）。计数数的是目标玩家人数，不看有没有搬着东西，照搬：空手执行 `/carryon clear` 也说 `Cleared 1 Item!`。

- `clear`：搬着东西时去掉缓慢效果（`Cmd::RemoveEffect`），然后 `Cmd::LegacyCarryClear` 把手上的清掉，东西直接没了（照原件）。
- `place`：`Cmd::LegacyCarryPlace` 放一个记号，下一刻由 `camera.rs` 用死亡时就近放下的同一个函数放下来（要用到生物表，执行命令的地方拿不到）。同时去掉缓慢效果。
- `drop_carry` 找不到空位时现在会把东西弄丢。原件 `dropAsItem` 把方块掉成物品；这里改成掉出方块物品和里面的东西，指令和死亡都受益。
- `debug`：搬着方块时三行（方块、状态、NBT），搬着动物时三行（动物、种类、NBT）。引擎没有 NBT，写内部数据的调试文字。原件取到模型替换、自定义条件时才各多一行，取不到不写；这两样没有实现，所以没有这两行。原件还把同样的文字写进日志，引擎的日志只有警告，不写。

### D10 测试手段

- `modtest::ConfigDir`：系统临时目录下的 `rmc-test-<进程号>-<序号>-config`，drop 时删掉。所有配置测试只写这里。
- `--config <目录>`：端到端测试用临时目录，不碰 `run/config/`。
- 新测试视图 `--ui-test config-commands`：真实的 App 走真实按键，打开聊天栏输入 `/carryon ` 看补全、搬起箱子、执行 `place` 和 `clear`，存截图；另用一份改过的 AppleSkin 和 Waddles 配置各拍一张对照。

## Risks / Trade-offs

- [用户手改的配置被改正时覆盖] → 照原件先备份，最多留 5 份；测试守住备份内容和改之前一样。
- [配置让搬运数值变得离谱，比如摞的上限很大] → `follow` 的循环上限改成生物数量，不随配置无限走。
- [别的会话也在改 `hooks/mod.rs`、`interact.rs`、`main.rs`] → 这些文件只加几行，每组开始前合 main。
- [每帧读配置拖慢 HUD] → 一次原子读；收尾和 main 对照跑一次。

## 砍线

2026-12-25 00:00 还没开始的组不再开始，记进 `debt.md`，直接去收尾。从后往前砍：第 7 组（`/carryon`）先砍 `place` 和 `debug`，再整组砍；然后第 4 组。第 2、5、6 组不砍。

## Migration Plan

旧存档不受影响。第一次启动会在 `run/config/` 生成 5 个文件，内容是默认值。整个变更要撤掉时回退合并提交，留下的配置文件没有副作用。

## Open Questions

- 单人玩家的权限等级要不要受"允许作弊"开关限制（D7）。先按最高级做，收尾时提给用户。
