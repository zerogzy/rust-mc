# game-mode-switcher Specification

## Purpose

按住 F3 按 F4 切游戏模式的界面，照原版 26.3；要有命令权限。原版没有的快捷键去掉，旧设置照样读得出来。

## Requirements

### Requirement: F3 加 F4 切模式

在世界里没有别的界面开着时，按住 F3 按 F4 MUST 打开切模式的界面，松开 F3 MUST 切到选中的模式并关掉界面。单按 F4 MUST NOT 切模式。界面里 MUST 先选中上一个模式；没有换过模式时，创造模式选中生存，别的选中创造。

#### Scenario: 先选中哪个

- **WHEN** 没换过模式的生存玩家打开界面
- **THEN** 选中的是创造模式

#### Scenario: 换过以后先选中上一个

- **WHEN** 玩家从旁观换到创造，再打开界面
- **THEN** 选中的是旁观模式

#### Scenario: 再按 F4 选下一个

- **WHEN** 界面开着时接着按 F4
- **THEN** 依次选中创造、生存、旁观，再回到创造

#### Scenario: 鼠标指着选

- **WHEN** 界面打开以后移动鼠标指到另一格
- **THEN** 选中那一格；鼠标没动过时不选

### Requirement: 切模式要有命令权限

没有 `gamemode` 命令权限的玩家按 F3 + F4 时 MUST NOT 打开界面，聊天栏里 MUST 提示没有权限。

#### Scenario: 不允许作弊的世界

- **WHEN** 世界不允许作弊，玩家按 F3 + F4
- **THEN** 界面没有打开，聊天栏里多一行没有权限的提示

### Requirement: 原版没有的快捷键去掉

默认键位里 MUST NOT 有停时间和开关自动跳跃的快捷键。旧设置文件里存过它们时 MUST 跳过这几项，别的设置 MUST 照常读出。

#### Scenario: 旧设置文件

- **WHEN** 设置文件里存着这两个操作的键位和别的设置
- **THEN** 别的设置和键位照常读出，J 和 P 没有绑任何操作
