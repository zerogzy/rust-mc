# 设计：world-options

## Context

照的是 26.3 的 `WorldOptionsScreen`、`InWorldGameRulesScreen`、`AbstractGameRulesScreen`、`RestrictionsScreen`、`LockIconButton`、`PopupScreen`、`ConfirmScreen`，服务端一侧是 `ServerGamePacketListenerImpl.handle{ChangeDifficulty,LockDifficulty,SetGameRule}` 和 `IntegratedServer.{setWorldAllowCommands,setWorldGameType,setPersonalGameType,updateGameModeBasedOnPermission}`。

难度、规则、默认模式在 `Level` 里，允许命令在 `Game::allow_commands`，都已经随存档。

## Goals / Non-Goals

**Goals**：「常规」一段的每个控件、禁用条件、提示、应用的次序和原版一样；改动经权威一侧的入口。

**Non-Goals**：「多人游戏」一段；极限、演示模式（引擎没有）；冒险模式（引擎没有，两个模式按钮只在生存、创造、旁观之间换）。

## Decisions

### D1 权威一侧

原版难度、锁、规则走网络包，默认模式、个人模式、允许命令由房主的客户端直接调内嵌服务端。照这个分法：

- `Action::ChangeDifficulty { difficulty }`、`LockDifficulty { locked }`、`SetGameRules { entries }`，由 `Game::act` 处理。难度锁着时 `ChangeDifficulty` 不理。`SetGameRules` 要 2 级权限，没有就不理；值不合规则范围的那一条跳过；每条改成的给有权限的玩家发一行 `commands.gamerule.set`（`broadcastGameRuleChangeToOperators`）。难度和锁对单人房主不看权限（`isSingleplayerOwner`）。
- `Game::set_world_allow_commands`、`set_world_game_type`、`set_personal_game_type`，只给房主那一侧调。前两个之后走 `update_game_mode_based_on_permission`：玩家没有 2 级权限时换成默认模式（原版 `forceGameMode` 默认是真，单人时一直是真）。
- `/difficulty` 不看锁（原版传 `ignoreLock = true`），不改。
- `Game::world_options()` 给出界面要的现值：难度、锁、默认模式、个人模式、允许命令、全部规则。

`difficulty_locked` 和难度存在一起，没有这一项的存档是没锁；和默认值一样时不写。

### D2 界面的状态

`Menu` 里放三样：`world`（现值）、`edits`（打开时的值和想要的值，`game::world_options::WorldEdits`）、`rules`（规则页的状态）。打开「世界选项」时从 `world` 抄一份当初值和想要的值；去「游戏规则」「限制」再回来、弹窗里点"否"，攒着的都还在（原版的屏幕对象没换）。`world` 由 `main` 在处理输入前填。交改动的 `WorldEdits::apply` 在 `game` 里，界面只发 `Cmd::World`、`Cmd::GameRules`。

- 按钮左键点一下换下一个值，按着 Shift 是上一个（`CycleButton`）。
- 关掉"允许命令"：想要的默认模式退回初值，想要的个人模式变成那个默认模式，两个按钮变灰；再打开只恢复能点，值不恢复。
- 「游戏规则」按钮看的是现在的权限，不看还没应用的"允许命令"（原版 `affectGameRulesButton = false`）。
- 锁：点一下把想要的锁翻过来。应用时要是和初值不同，先弹窗问 `difficulty.lock.question`，"是"才应用。
- 应用的次序：难度、锁、允许命令、默认模式、个人模式；然后回暂停菜单。

### D3 游戏规则界面

打开时从现值抄一份。类别按 `gamerule.category.minecraft.<类>`、规则按 `gamerule.minecraft.<名>` 的键排（不是译名）。搜索在名字、译名、类别名、说明里找，不分大小写。布尔是只写值的按钮，整数是输入框；读不成数或者超出范围时字变红、"完成"变灰。改回原来的值不算改动。有改动时按"取消"或 Esc 弹确认页。

规则的类别直接查 `data/gamerules.txt` 的第 6 列（`Rule::category`），不在表里再抄一份。

规则的译名在 26.3 的语言文件里还是旧键（`gamerule.keepInventory`），原版读完以后套 `lang/deprecated.json` 改名。这一步以前没做，补在 `Gui::load_lang`，顺带把 `/setworldspawn`、`/spawnpoint` 那几句重写过的反馈也换对了。

### D4 弹窗

`PopupScreen` 画在原来那一页上面：原来那一页的控件照画但点不到，盖一层半透明，再画 `popup/background` 和里面的控件。做成 `Page::LockDifficulty`，布局时先摆世界选项那一页再摆弹窗，弹窗的控件单独记。

## Risks / Trade-offs

- [「多人游戏」一段空着] → 联机的会话接着往这一页加；值都在 `WorldEdits`，布局在 `world_page` 一个函数里，接在「常规」后面。
- [游戏规则在加载动画之后才出现（原版要等服务端回话）] → 单进程里现值当场就有，不画加载动画。
