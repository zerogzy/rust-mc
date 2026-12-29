# player-state Specification

## Purpose

玩家自己的血量、饥饿、模式、能力、效果、击退、死亡和重生怎样从服务端发到本人那里，客户端收到以后怎样。

## Requirements

### Requirement: 氧气的增减

玩家的氧气 SHALL 照 `LivingEntity.baseTick`：眼睛在水里（气泡柱除外）、会受伤又没有水下呼吸时每刻少 1（氧气加成可能免掉这一刻），到 -20 溺水一次；别的时候没满就每刻加 4，最多 300。眼睛在水里但有水下呼吸的、创造模式的也 SHALL 加。

#### Scenario: 水下呼吸在水里回氧气

- **WHEN** 生存模式的玩家在水里把氧气用到 100，再得到水下呼吸，在水里过 10 刻，再过 60 刻
- **THEN** 10 刻时是 140；之后是 300，不超过

#### Scenario: 创造模式在水里回氧气

- **WHEN** 氧气是 100 的玩家在水里换成创造模式，过 10 刻
- **THEN** 氧气是 140

#### Scenario: 效果没了又开始少

- **WHEN** 在水里去掉水下呼吸，过 10 刻
- **THEN** 氧气少 10

### Requirement: 血量和饥饿发给本人

服务端 SHALL 照 26.3 `ServerPlayer.doTick`：血量、饥饿值变了，或者饱和度变成 0、不再是 0 时，发 `set_health` 给本人；没变时不发。本人受伤时 SHALL 发 `hurt_animation`，带打来的方向。

#### Scenario: 变了才发

- **WHEN** 生存模式的玩家进来，之后几刻里血量不变、饱和度降了但没到 0，再受一次伤
- **THEN** 进来时发一次 `set_health`，中间不发，受伤那一刻发 `set_health` 和 `hurt_animation`

### Requirement: 身上的状态和效果发给本人

黄心、氧气、冰冻、着没着火变了，SHALL 发给本人。身上的效果多了、少了、换了等级或续了时间，SHALL 发全部效果；两边各自往下数剩下的刻数，平常不重发。

#### Scenario: 效果往下数

- **WHEN** 玩家身上有速度效果，过了 60 刻，然后续到 500 刻
- **THEN** 得到效果时发一次，60 刻里不发，续上时再发一次

### Requirement: 物品栏旁边的效果

开着背包或创造物品栏时，窗口右边 SHALL 列出身上的每个效果：图标、名字（二级到十级写出等级）、剩下的时间，快结束的在前，照原版 `EffectsInInventory`。右边不到 120 像素时只画图标，鼠标停上去提示名字和时间；连图标都放不下（不到 32 像素）时不列。列着的时候，画面右上角的效果图标 SHALL 不画。

#### Scenario: 摆法

- **WHEN** 身上有剩 100 刻的中毒和剩 2000 刻的二级速度，打开背包
- **THEN** 中毒在上、速度在下隔 33 像素，都写着名字和时间，速度写出等级；窗口窄时只有图标，停上去才有字

#### Scenario: 时间

- **WHEN** 效果分别剩 59 秒、8 分钟、2 小时 1 分 5 秒、无限
- **THEN** 写的是 00:59、08:00、02:01:05、∞

### Requirement: 经验发给本人

等级、这一级的进度或总数变了，SHALL 发 `set_experience` 给本人；没变时不发。

#### Scenario: 得到经验

- **WHEN** 玩家得到 30 点经验
- **THEN** 影子玩家的等级、进度和总数和服务端的一样

### Requirement: 游戏模式和能力

进来时的模式客户端 SHALL 从 `login` 读，不另发。服务端 SHALL 在玩家的模式变了时发 `game_event`（换模式），能不能飞、在不在飞、会不会受伤、是不是创造变了时发 `player_abilities`。玩家自己开始飞、落下来时客户端 SHALL 发上行的 `player_abilities`；服务端只在他能飞时认，不能飞的 SHALL 发回来让他落下。

#### Scenario: 进来时的模式

- **WHEN** 收到的 `login` 写着旁观模式
- **THEN** 影子玩家是旁观模式

#### Scenario: 换模式

- **WHEN** 生存模式的玩家被换成创造模式
- **THEN** 本人收到换模式的事件和能飞、不会受伤的 `player_abilities`

#### Scenario: 自己开始飞

- **WHEN** 创造模式的玩家说自己开始飞
- **THEN** 服务端上他在飞，不再发 `player_abilities` 告诉他

#### Scenario: 不许飞

- **WHEN** 生存模式的玩家说自己开始飞
- **THEN** 服务端上他没有飞，本人收到不在飞的 `player_abilities`

### Requirement: 击退发给本人

玩家被生物、爆炸、带电的裸线或 `damage` 命令打飞时，服务端 SHALL 把打飞后的速度经可靠的通道发给本人，每次都发；自己走动、下落时 SHALL NOT 发。

#### Scenario: 连着两次一样的击退

- **WHEN** 玩家两刻里被打飞两次，速度一样
- **THEN** 本人两刻各收到一次

### Requirement: 死亡

玩家死的那一刻，服务端 SHALL 照 `ServerPlayer.die` 发 `player_combat_kill`。规则 `show_death_messages` 开着时带死亡消息，写玩家和凶手的名字，并在聊天栏说给所有人（他在队伍里时照队伍的 `deathMessageVisibility`）；关着时消息是空的，聊天栏不说。客户端 SHALL 在收到时关掉开着的界面，出死亡界面，写收到的那句话。

#### Scenario: 被僵尸打死

- **WHEN** 玩家被僵尸打死，规则是默认的
- **THEN** 死亡界面和聊天栏里是同一句话，写着玩家的名字和僵尸；只说一次

#### Scenario: 不说死亡消息

- **WHEN** 规则 `show_death_messages` 是 `false`，玩家淹死
- **THEN** 有死亡界面，上面没有死因，聊天栏里没有新的一行

#### Scenario: 队伍里的死亡消息

- **WHEN** Alice、Bob 在一个队，Carol 不在；`deathMessageVisibility` 是 `hideForOtherTeams` 时 Alice 死了，改成 `hideForOwnTeam` 以后 Bob 死了，改成 `never`、Carol 也进队以后 Carol 死了
- **THEN** 第一次只有 Bob 听到，第二次只有 Carol 听到，第三次谁也没听到

#### Scenario: 进来时已经死了

- **WHEN** 玩家退出时是死的，再进来
- **THEN** 出死亡界面，聊天栏里不再说一遍

### Requirement: 重生

死亡界面上点重生 SHALL 发 `client_command`；服务端只在玩家死了时让他重生，发 `respawn`，再把新身体的状态全部发一遍。规则 `immediate_respawn` 开着时，服务端 SHALL 用 `game_event` 告诉客户端，客户端不出死亡界面，收到死亡就要求重生。

#### Scenario: 点重生

- **WHEN** 玩家死了，点重生
- **THEN** 收到 `respawn`，之后是满血的 `set_health`；手、挖掘进度和枪都重新来

#### Scenario: 活着时要重生

- **WHEN** 活着的玩家发来重生的请求
- **THEN** 什么都不变

#### Scenario: 立即重生

- **WHEN** 规则 `immediate_respawn` 是 `true`，玩家死了
- **THEN** 没有死亡界面，玩家重生

### Requirement: 影子玩家照收到的状态

客户端连着别人的服务器时，本地的 `Game` 是影子。收到的血量、饥饿、模式、能力、效果、受伤和击退 SHALL 写进影子的玩家，界面照旧读它；影子自己算出来的血量和饥饿 SHALL NOT 留下来。位置和朝向不归这里。

#### Scenario: 和服务端一样

- **WHEN** 服务端上的玩家受伤、换模式、得到效果、被打飞
- **THEN** 影子玩家的这些值和服务端的一样；影子自己改掉的血量下一刻变回来

#### Scenario: 影子重生

- **WHEN** 服务端上的玩家死了又重生
- **THEN** 影子玩家先死，再换成新的身体，还在原来的位置，等服务端发落脚的地方

### Requirement: 本人的属性
玩家的属性被改了基础值，或者加上、去掉了修饰符时，服务端 MUST 告诉他的客户端，客户端 MUST 照新的值算移动、触及距离和血量上限。没变的 MUST NOT 重发。原版不同步的属性（攻击伤害这些）MUST NOT 发。

#### Scenario: 改了移动速度
- **WHEN** 服务端把玩家的移动速度改成两倍，玩家往前走 40 刻
- **THEN** 客户端走到的地方，和单人里改成同样的速度走到的一样

#### Scenario: 改了又还原
- **WHEN** 给触及距离加一个修饰符，再去掉
- **THEN** 客户端够得着的距离跟着变长，再回到原来的

#### Scenario: 进来以前就改过
- **WHEN** 玩家的血量上限早已改成 30，这时才进来，或者死了重生
- **THEN** 客户端的血量上限是 30

#### Scenario: 不该发的不发
- **WHEN** 只改了攻击伤害，或者什么也没改
- **THEN** 不发属性的包

### Requirement: 睡觉由服务端说
躺在哪张床上 SHALL 随本人的身体状态一起发，没变不发。客户端 SHALL 照它躺下、起来，屏幕变黑按自己数的刻数。点起床 SHALL 发 `ServerboundPlayerCommand` 的 `StopSleeping`，服务端办了才起来。

#### Scenario: 躺下，点起床
- **WHEN** 服务端让玩家夜里躺在床上，几刻以后他点了起床
- **THEN** 客户端先躺下、屏幕变黑，点了以后等服务端说了才起来，两边站在同一个地方

### Requirement: 烟花的推力
推着本人的烟花有几枚 SHALL 随本人的身体状态一起发，客户端预测滑翔时 SHALL 按这个数算推力。

#### Scenario: 两枚
- **WHEN** 服务端那边两枚烟花连在玩家身上，然后烧完
- **THEN** 客户端先按 2 枚算，再按 0 枚算
