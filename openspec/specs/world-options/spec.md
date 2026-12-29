# world-options Specification

## Purpose

暂停菜单里的「世界选项」「游戏规则」「限制」三个界面和难度锁：控件、禁用条件、什么时候生效都照原版 26.3，让玩家在世界里改允不允许命令、游戏模式、难度和规则。

## Requirements

### Requirement: 世界选项页
暂停菜单的「世界选项」SHALL 照 26.3 `WorldOptionsScreen` 的「常规」一段，依次有：默认游戏模式、个人游戏模式、允许命令、难度（带锁）、游戏规则、限制。前五项 SHALL 显示现在的值。改动 SHALL 先攒着，点「应用更改」（`menu.multiplayerOptions.applyChanges`）才生效并回到暂停菜单；没有改动时这个按钮 SHALL 是灰的；「取消」和 Esc SHALL 丢掉改动。按着 Shift 点 SHALL 换成上一个值。

#### Scenario: 没改动时
- **WHEN** 打开世界选项
- **THEN** 「应用更改」点不了；改一项以后能点；再改回原来的值又点不了

#### Scenario: 应用
- **WHEN** 把难度从普通点成困难，点「应用更改」
- **THEN** 世界的难度是困难，回到暂停菜单

#### Scenario: 取消
- **WHEN** 把难度点成困难，点「取消」，再打开世界选项
- **THEN** 世界的难度没变，按钮上是原来的难度

#### Scenario: 按着 Shift 点
- **WHEN** 难度是普通，按着 Shift 点一次难度按钮
- **THEN** 按钮上是简单

#### Scenario: 去别的页再回来
- **WHEN** 把难度点成困难，点「限制」，再点「完成」
- **THEN** 按钮上还是困难，「应用更改」能点

### Requirement: 允许命令的开关
「允许命令」（`selectWorld.allowCommands`）SHALL 照原版：应用以后玩家的命令权限马上按新的值算，并随存档。在页面上关掉时，默认游戏模式的按钮 SHALL 退回原来的值，个人游戏模式的按钮 SHALL 变成那个默认模式，两个按钮 SHALL 变灰，提示是 `options.worldOptions.game_mode.disabled.operator.tooltip`。应用"关"以后，玩家 SHALL 换成默认游戏模式。

#### Scenario: 打开
- **WHEN** 不允许命令的世界里打开开关并应用，发 `/time set day`
- **THEN** 命令照常执行

#### Scenario: 关掉时换回默认模式
- **WHEN** 默认游戏模式是生存、玩家是创造、允许命令，关掉开关并应用
- **THEN** 玩家是生存模式，发 `/time set day` 报 `command.unknown.command`

#### Scenario: 页面上关掉
- **WHEN** 允许命令，把默认游戏模式从生存点成创造，再关掉「允许命令」
- **THEN** 两个模式按钮都是灰的，都写着生存

#### Scenario: 随存档
- **WHEN** 打开开关并应用，存档、关掉、再打开这个世界
- **THEN** 仍然允许命令

### Requirement: 游戏模式的按钮
默认游戏模式 SHALL 改世界的默认模式，不动在场的有权限的玩家；个人游戏模式 SHALL 只改自己。没有打开「允许命令」时两个按钮 SHALL 是灰的。两个按钮 SHALL 按生存、创造、旁观的次序换。

#### Scenario: 改默认模式
- **WHEN** 允许命令，玩家是创造，把默认游戏模式改成旁观并应用
- **THEN** 世界的默认模式是旁观，玩家还是创造

#### Scenario: 改个人模式
- **WHEN** 允许命令，把个人游戏模式从生存改成创造并应用
- **THEN** 玩家是创造，世界的默认模式没变

#### Scenario: 一起改
- **WHEN** 不允许命令的生存世界里，打开「允许命令」，把个人游戏模式点成创造，应用
- **THEN** 允许命令，玩家是创造

### Requirement: 新建世界的难度
新建世界界面的游戏页 SHALL 在游戏模式和“允许作弊”中间有难度按钮，照 26.3 `CreateWorldScreen`：刚打开时是普通，点一次依次换成困难、和平、简单，按着 Shift 点换成上一个，提示是 `options.difficulty.<难度>.info`。新世界 SHALL 是选的难度。重新创建世界时 SHALL 带上原来那个世界的难度。

#### Scenario: 依次换
- **WHEN** 打开新建世界界面，点四次难度
- **THEN** 依次是普通、困难、和平、简单、普通；按钮在游戏模式下面、“允许作弊”上面

#### Scenario: 建出来的世界
- **WHEN** 难度点成困难，点“创建新的世界”，存了再打开
- **THEN** 两次世界的难度都是困难

#### Scenario: 重新创建
- **WHEN** 选中一个困难的世界，点“重新创建”
- **THEN** 难度是困难

### Requirement: 难度锁
世界 SHALL 记着难度锁了没有，随存档；没有这一项的存档是没锁。难度按钮旁边 SHALL 有锁的按钮。改了锁再点「应用更改」时 SHALL 先弹窗问 `difficulty.lock.question`，点「是」才应用。锁上以后，难度按钮和锁 SHALL 是灰的，难度按钮的提示是 `options.worldOptions.difficulty.disabled.locked.tooltip`，改难度的请求 SHALL 不理。`/difficulty` SHALL 不看锁。

#### Scenario: 锁上
- **WHEN** 把难度点成困难，点锁，点「应用更改」，在弹窗里点「是」
- **THEN** 难度是困难，锁上了；再打开世界选项，难度按钮和锁都点不了

#### Scenario: 弹窗里点否
- **WHEN** 点锁，点「应用更改」，在弹窗里点「否」
- **THEN** 回到世界选项，没有锁上，锁的按钮还是锁着的样子，「应用更改」能点

#### Scenario: 锁了以后用命令改
- **WHEN** 难度锁着，发 `/difficulty peaceful`
- **THEN** 难度是和平，仍然锁着

#### Scenario: 随存档
- **WHEN** 锁上难度，存档，再读回
- **THEN** 仍然锁着

### Requirement: 游戏规则页
「游戏规则」（`editGamerule.inGame.button`）SHALL 只在玩家有 2 级权限时能点，不看还没应用的「允许命令」。页面 SHALL 照 `InWorldGameRulesScreen`：按类别列出全部规则，类别和规则都按语言键的次序排；布尔是写着开关的按钮，整数是输入框；悬停提示有规则的名字、说明、默认值。上面的搜索框 SHALL 按名字、译名、类别名、说明筛选，不分大小写。整数写错或超出范围时字 SHALL 变红，「完成」SHALL 变灰。点「完成」SHALL 只改动过的规则，每条在聊天栏写一行 `commands.gamerule.set`。

#### Scenario: 改两条
- **WHEN** 把 `keep_inventory` 点成开，把 `random_tick_speed` 改成 7，点「完成」
- **THEN** 两条规则变了，其余没变；聊天栏有两行 `commands.gamerule.set`；回到世界选项

#### Scenario: 写错
- **WHEN** 把 `max_snow_accumulation_height` 的框改成 `9`
- **THEN** 字是红的，「完成」点不了；改成 `8` 以后恢复

#### Scenario: 搜索
- **WHEN** 在搜索框里写 `KEEP_INV`
- **THEN** 只剩 `keep_inventory` 一条和它的类别标题

#### Scenario: 不允许命令
- **WHEN** 不允许命令的世界里打开世界选项，再打开「允许命令」但没有应用
- **THEN** 「游戏规则」一直是灰的，提示是 `editGamerule.inGame.disabled.tooltip`

### Requirement: 丢弃规则改动要确认
游戏规则页有改动时，点「取消」或按 Esc SHALL 先问 `editGamerule.inGame.discardChanges.title`：点「是」丢掉改动回到世界选项，点「否」回来接着改。没有改动时 SHALL 直接回去。

#### Scenario: 确认丢弃
- **WHEN** 把 `keep_inventory` 点成开，按 Esc，点「是」
- **THEN** 回到世界选项，规则没变，聊天栏没有新的行

#### Scenario: 接着改
- **WHEN** 把 `keep_inventory` 点成开，按 Esc，点「否」
- **THEN** 回到游戏规则页，这一条还是开

#### Scenario: 改回去了
- **WHEN** 把 `keep_inventory` 点两次，按 Esc
- **THEN** 直接回到世界选项

### Requirement: 限制页
「限制」（`restrictions_screen.button`）SHALL 列出四项聊天权限：发消息、发命令、收系统消息、收玩家消息。单人游戏里 SHALL 都是允许的（绿字）。

#### Scenario: 单人
- **WHEN** 打开限制页
- **THEN** 四行分别是 `restrictions_screen.permission.` 加 `send_messages`、`send_commands`、`receive_system_messages`、`receive_player_messages` 再加 `.allowed`

### Requirement: 改过名的译文
读完语言文件后 SHALL 照 26.3 `DeprecatedTranslationsInfo.applyToMap` 套用 jar 里的 `lang/deprecated.json`：`removed` 里的键去掉，`renamed` 里旧键的译文换到新键上；旧键不存在时新键也去掉。没有这个文件时不改。

#### Scenario: 规则的译名
- **WHEN** 语言文件里只有 `gamerule.keepInventory`，改名表把它改成 `gamerule.minecraft.keep_inventory`
- **THEN** 用新键查得到译名，旧键查不到
