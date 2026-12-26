# 设计：ftb-essentials-mod

## Context

FTB 的 26 条指令写死在 `crates/game/src/essentials.rs`：抢在命令树前面、不看权限，数据（家、路径点、套件、冷却、历史、飞行、无敌、速度）是 `Game::ess`，随存档的 `ess` 一项。
用户 2026-12-26 09:30 定：搬成 `mods/` 下的模组，照 jar 的行为和权限等级，走模组接口注册命令。10:40 定：原版没有的默认不装。

照的是 FTB Essentials 2101.1.10 的反编译源码和它的默认配置（整合包里的数值相同）。接口的名字照 NeoForge 26.3。

## Goals / Non-Goals

**Goals**：引擎里不剩 FTB 的指令、数据、文字；模组只依赖 `modapi`；单人里有意义的指令，结果、反馈、权限和 jar 一样。

**Non-Goals**：
1. 要第二个玩家或引擎没有的系统才有意义的指令不注册，写进 `debt.md`：tpa 一类、mute、unmute、nickname、nicknamefor、invsee、near、kickme、leaderboard、recording、streaming、tp_offline、teleport_last、tpx、`listhomes <player>`、`open smithing`。
2. 不读 `ftbessentials.snbt`，数值写在模组里。
3. 聊天里的点击和悬停事件引擎没有，写进 `debt.md`。

## Decisions

### D1 数据放附件

| 数据 | 持有者 | 存档 | 死后 | jar 里在哪 |
|---|---|---|---|---|
| 家、历史、套件领取时间、飞行、无敌 | 玩家 | 存 | 留 | `FTBEPlayerData` 的 snbt |
| 传送冷却 | 玩家 | 不存 | 留 | `WarmupCooldownTeleporter.lastRun`，开服时清空 |
| 速度 | 玩家 | 存 | 不留 | 移动速度属性上的永久修饰符 |
| 路径点、套件 | 世界 | 存 | — | `FTBEWorldData` |

NeoForge 不许"死后保留"的附件不存档，所以传送冷却在 `PlayerClone` 里从旧玩家身上抄过来。

时间用墙上时钟的毫秒。`Actor` 只读，改数据一律交 `Cmd::set_data`；一条指令里先读出来改好，最后交一次。

### D2 模组接口加什么

- 事件 `PlayerLoggedIn { actor }`（NeoForge `PlayerEvent.PlayerLoggedInEvent`）：进世界后玩家走第一刻时触发一次，重生不触发。发自动套件用。
- `Text::Styled { color, text }`，用 `Text::color(ChatFormatting)` 建。聊天栏一行只有一种颜色，取最外面那层的；里面几段的颜色存着但不画，写进 `debt.md`。反馈没有颜色时照旧：成功白、失败红。
- `CommandSource::server: &dyn ServerView`：物品栏（主栏 36 格、盔甲、副手）、世界出生点和朝向、重生点和朝向、视距、某一列的地面（`surface`）和群系（不要求区块加载过）。宿主执行时当场给，模组不能留着；没有宿主的地方（`modtest`、补全）是 `NoServer`，要看结果的测试走 `game::Game::command`。
- `CommandSource::level_data(key)`、`player_data(key)`：补全时读附件用，补全拿不到 `Ctx`。
- `Ctx::pick_block`、`has_collision`、`is_suffocating`：看着的方块、挡不挡人、闷不闷人，照 `Level.clip`、`getCollisionShape`、`isSuffocating`。
- `CommandContext::with_level(f)`：要当场改世界、反馈又取决于结果的一步（往箱子里放套件）。执行函数返回、交出的命令执行完以后，宿主马上走这一步；里面用 `LevelCtx` 的 `items`、`insert`、`level_data`、`cmd`。
- `SavedStacks(Vec<Stack>)`：能存进附件的物品，写法和存档里的一样（烟花、枪、染色都留着），由客户端启动时装上。
- `ArgumentType::Uuid`、`Text::TranslatableWith`（参数本身要翻译）、`Text::ItemName`、`Cmd::Overlay`（快捷栏上方、要翻译的一行）。
- 玩家命令（`Cmd`）：`Teleport { pos, rot }`、`OpenMenu { menu, title }`、`SetHealth(f32)`、`Eat { food, saturation }`、`ClearFire`、`RemoveAllEffects`、`SetAbilities(Abilities)`、`SetSpeedModifier { id, amount }`、`SetInventorySlot { slot, stack }`。名字照原版的方法：`teleportTo`、`openMenu`、`setHealth`、`FoodData.eat`、`clearFire`、`removeAllEffects`、`Abilities`。
- `Registrar::language(code, json)`：模组自带的文字。以前文字只能从 `run/mods` 的 jar 读，移植的模组是 1.21.1 的，不该要求玩家放那个 jar。

`Teleport`、`OpenMenu` 要动 `Game`，`Overlay` 要翻译，`bus::apply` 只拿得到玩家和物品栏：这三种交进 `Level` 的待办列表，由拿着 `Game` 的一方在 `apply` 之后当场取走执行。指令返回时位置已经变了。

### D3 飞行、无敌、速度

`Player` 的 `wings`、`god`、`quick` 不再每刻从 `Game::ess` 抄，改由 `SetAbilities`、`SetSpeedModifier` 改。照 jar 的 `playerTickPost`，模组在玩家每刻事件里发现附件说该有而玩家没有，就补一次；登录、重生后都靠它，不用另外处理。速度也这样补，死后附件没了就不补，和 jar 一样。

### D4 传送

- 落在方块中心：x、z 加 0.5，y 加 0.1，速度清零。冷却没到时报 `teleport.on_cooldown`，`<剩余>` 用 `TimeUtils.prettyTimeString`（英文的 "9 seconds"，jar 就是写死的英文）。
- **创造模式不免冷却**：现在写死的实现免，和 jar 不一样，照 jar 改。
- `spawn`、`playerspawn` 共用一份冷却。`/back` 弹出一步，别的传送往历史里加一步；`/jump` 两样都不做，返回 0。
- 死亡的位置在重生时记（jar 在 `PLAYER_CLONE` 里），不带朝向。
- `/back` 的落点照 `safeForPlayer`：从那里往外螺旋 16 格，每格先往上 0～3、再往下 1～3，找两格都不闷人的；两个方向都找不到就用原处。
- `/rtp` 找地面用 `ServerView::surface`，不生成区块；不看区块里长出来的树和建筑，写进 `debt.md`。

### D5 底层去掉以后

- 模组指令和原版指令之间照旧模组在前。`Host::more_usage` 只剩模组的指令。
- 存档不再写 `ess`；旧存档里的那一项不读。
- `death` 记历史、登录发套件这两处客户端里的调用去掉。
- 通用的聊天栏入口、随身界面留在客户端，改名 `chat_commands.rs`，不再叫 essentials。

## Risks / Trade-offs

- [默认不装，玩家手上的指令少了] → 用户定的；收尾说明里写清怎么装（`--mods` 加 `ftbessentials`）。
- [命令乙这三天管 `commands-core`] → 我只改一条需求里的一句，先在留言板说过；合回前看他的增量有没有动同一条。
- [联机甲的 game-mods 同时在改 `crates/game`] → 新文件尽量单独放，冲突由后合的解。

## Migration Plan

三步，每步都能编译：先加接口，写死的指令照旧；再写模组和测试；最后删底层的。撤回就回退合并提交。
