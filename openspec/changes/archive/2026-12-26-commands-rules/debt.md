# 没做的和已知的差别

## 只存值、还不起作用的规则（26 条）

`/gamerule` 能查能改、随存档保存，引擎里还没有对应的功能：

| 规则 | 缺什么 |
|---|---|
| `allow_entering_nether_using_portals`、`players_nether_portal_creative_delay`、`players_nether_portal_default_delay` | 下界传送门 |
| `command_blocks_work`、`command_block_output` | 命令方块 |
| `spawner_blocks_work` | 刷怪笼 |
| `raids`、`spawn_patrols`、`spawn_phantoms`、`spawn_wandering_traders`、`spawn_wardens` | 袭击、巡逻队、幻翼、流浪商人、监守者 |
| `ender_pearls_vanish_on_death` | 末影珍珠 |
| `elytra_movement_check`、`player_movement_check`、`pvp`、`log_admin_commands`、`locator_bar` | 联机（服务端检查移动、玩家互打、管理员日志、定位栏） |
| `forgive_dead_players`、`universal_anger` | 引擎的中立生物有自己的记仇规则，没有照 `NeutralMob` |
| `global_sound_events` | 全图都听得见的声音（末影龙、凋灵） |
| `limited_crafting`、`show_advancement_messages` | 配方解锁、进度（命令乙在做） |
| `max_entity_cramming` | 生物挤在一起受伤 |
| `projectiles_can_break_blocks` | 弹射物打碎方块（紫颂花、饰纹陶罐） |
| `reduced_debug_info` | F3 少显示几行 |
| `spectators_generate_chunks` | 旁观者不生成区块 |

## 和原版不一样的

- 刻速高于 20 或冲刺时，玩家身上按刻算的东西（饥饿、效果、溺水）还是每秒 20 刻；原版服务端这部分跟着快（design.md D5）。拆开服务端以后由服务端的循环接。
- 每帧补跑世界最多 15 毫秒，机器跑不动设的刻速时不追，欠的最多记 1 秒；原版服务端会一直追到落后 2 秒才放弃。
- `mob_drops` 关着时鞍、拴绳也不掉；原版的拴绳看 `entity_drops`。
- `defaultgamemode` 改的默认模式存下来了，单人里没有新玩家进来，还没有地方读它；联机进服时用。
- `seed` 的反馈里种子在原版能点一下复制，聊天栏还不支持点击。
- 冒险模式引擎没有，`defaultgamemode adventure` 照引擎现在 `gamemode adventure` 的处理。
- 原版岩浆块烫脚（`hot_floor`）引擎里没有做，`fire_damage` 管得到这种伤害，但现在只有模组的方块会造成它。
- 模组（`mods/`）里自己掉东西、自己炸的，照原模组写，没有逐个加这些规则的判断。
- 家畜吃干草块、小麦（`mob/farm.rs` 的 `nibble`）不看 `mob_griefing`；这是模组的玩法，原版没有，等迁移那个模组时再看。
- 难度锁定、极限模式、编辑游戏规则的界面没有做。

## 性能

- 见 `bench.md`。
