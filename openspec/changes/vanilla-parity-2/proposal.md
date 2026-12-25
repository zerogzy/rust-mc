# Proposal

## Why

有五处和原版 26.3、NeoForge 26.3 不一样，以前各变更收尾时留给用户定。用户 2026-12-25 定了，原话：“世界最低高度以下，改成原版的虚空，种子位数改成和原版一样，上下文不重叠的两个按键和按 F1 隐藏界面时的 HUD 层事件和"允许作弊"开关，都按照原版开发，相邻区块的地物这个继续和我讨论”。同一天还说过“一切以原版为准”。下面规格里行为反过来的几处，依据都是这句话。

## What Changes

1. **按键的重复标记**：两个模组按键键一样、上下文不重叠时，现在不标重复，改成照标。
2. **隐藏界面（F1）时的 HUD 层事件**：现在只对两层发，改成 24 层都发；原版的层里只有睡觉遮罩还画，细雪的冰霜不画；用新方法插的模组层照样调用。
3. **“允许作弊”开关**：新建世界界面加开关，没动过时创造是开、生存是关；存进存档；玩家有没有命令权限看它。老存档按存档里的游戏模式定。**BREAKING**：生存模式的老存档打开以后不能用原版和模组的命令。
4. **最低高度以下是虚空**：读到空气，不再是基岩。掉到最低高度再往下 64 格：生物和玩家每刻受 4 点虚空伤害（创造也受），别的实体消失。生成出来的基岩层不变。
5. **种子 64 位**：种子框照原版解析，存档、新建世界、生成器都用 64 位有符号数。旧的种子数直接读成 64 位，不另写兼容代码。

### 查到的原件

原版的路径省略 `reference/原版源码-26.3/net/minecraft/`，NeoForge 的省略 `reference/NeoForge-26.3/`。

| 件 | 位置 | 做什么 |
|---|---|---|
| 1 | `patches/net/minecraft/client/KeyMapping.java.patch` 的 `same` | 上下文有重叠时按修饰键判；不重叠时落到最后一行 `return this.key.equals(that.key)`，键一样就算 |
| 1 | `patches/.../screens/options/controls/KeyBindsList.java.patch` 的 `refreshEntry` | `same` 或 `hasKeyModifierConflict` 为真就标，去掉了原版“两个都是默认键时不标” |
| 1 | `src/client/java/.../extensions/IKeyMappingExtension.java:52` | `hasKeyModifierConflict` 仍然要求上下文有重叠 |
| 2 | `src/client/java/.../client/gui/GuiLayerManager.java` 的 `renderInner` | 每一层都发 `RenderGuiLayerEvent.Pre`、调用层、发 `Post`，不看有没有隐藏 |
| 2 | `patches/net/minecraft/client/gui/Hud.java.patch` 的 `registerVanillaLayers` | 原版层登记时带 `shouldRender`：`camera_overlays` 等是 `!isHidden`，`sleep_overlay` 没有条件，`subtitle_overlay` 自己判断 |
| 2 | `src/client/java/.../event/RegisterGuiLayersEvent.java` 的 `register` | 模组的层原样加进去，没有隐藏的判断 |
| 2 | `client/renderer/ScreenEffectRenderer.java:35-63` | 眼前的火不看 `hideGui`，F1 时照画 |
| 3 | `client/gui/screens/worldselection/WorldCreationUiState.java:146-157` 的 `isAllowCommands` | 没动过开关时创造是真，其余是假 |
| 3 | `client/gui/screens/worldselection/CreateWorldScreen.java:640-700` | 开关是游戏页最后一行，210×20，提示是 `selectWorld.allowCommands.info` |
| 3 | `CreateWorldScreen.java:207-214` | 重新创建时带上原来的开关 |
| 3 | `world/level/LevelSettings.java:17` | 存档没有 `allowCommands` 时按游戏模式：创造是真 |
| 3 | `server/players/PlayerList.java:590-594`、`server/MinecraftServer.java:1819`、`client/server/IntegratedServer.java:316-331` | 单人房主是不是 op 看这个开关：是就最高一级，不是就 0 级 |
| 3 | `world/level/storage/LevelSummary.java:165` | 世界列表里开着的加上 `selectWorld.commands` |
| 4 | `world/level/Level.java:353-356`、`world/level/chunk/LevelChunk.java:212-237` | 范围外读到空气 |
| 4 | `world/entity/Entity.java:609-613,684` | `getY() < getMinY() - 64` 时调 `onBelowWorld`，默认是 `discard` |
| 4 | `world/entity/LivingEntity.java:2192` | 活的实体改成 `hurt(fellOutOfWorld(), 4.0F)` |
| 4 | `world/entity/player/Player.java:671-673`、`data/tags/DamageTypeTagsProvider.java:36,56,58` | `out_of_world` 在 `bypasses_invulnerability`、`bypasses_armor`、`bypasses_resistance` 里，创造也受伤；不在 `bypasses_cooldown` 里，所以受伤后的 10 刻里不再扣 |
| 4 | `world/damagesource/DamageTypes.java:79` | 死亡提示 `death.attack.outOfWorld` |
| 5 | `world/level/levelgen/WorldOptions.java` 的 `parseSeed` | `trim`；空的随机；`Long.parseLong`；不行就 `String.hashCode()` |

## Capabilities

### New Capabilities

- `world-seed`：种子是 64 位有符号数，种子框的字怎么变成种子，新旧存档里的种子怎么读写。

### Modified Capabilities

- `mod-client-events`：按键的重复标记、隐藏界面时的层事件。
- `commands-core`：“允许作弊”开关和玩家的命令权限。
- `world-height`：最低高度以下读到空气，掉出世界的实体怎么办。

## Impact

- `crates/client`：`modkeys.rs`、`gui/hudwalk.rs`、`gui/menu/`、`commands.rs`、`save.rs`、`session.rs`、`main.rs`、`ships.rs`、`gui/vitals.rs`；新视图文件 `parity_play.rs`。
- `crates/modapi`：分得出旧方法插的 HUD 层。
- `crates/world`：`Column::get`、网格、光照的读法。`crates/sim`：生物掉出世界；`crates/game`：掉落物、命令权限。
- 存档：`world.json` 加一个可省略的 `allow_commands`，`seed` 从 0～2³²−1 放宽到 64 位有符号数。旧存档照读；新写的大种子、负种子存档，旧版程序读不了。
- 性能：最底下的区段多出朝下的面，每列多一小块网格，收尾时量一次。
- 和 `earth-mod` 都改 `NewWorld`、`GeneratorData`、新建世界界面，后合回的那个适配。
