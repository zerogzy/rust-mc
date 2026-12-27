## Purpose

规定命令做出来的画面（展示实体、对话框、旁观附身、路径点、后处理效果）和闪电照亮天空怎样同步给联机的玩家。

## ADDED Requirements

### Requirement: 展示实体同步
`text_display`、`item_display`、`block_display` 和 `interaction` SHALL 用实体包发给看得到的玩家，数据变了 SHALL 重发，删掉 SHALL 通知。`marker` SHALL NOT 发。

#### Scenario: 召唤和改
- **WHEN** 联机的玩家身边 `/summon text_display ~ ~ ~ {text:"hi"}`，再用 `/data merge` 把字改成 `yo`
- **THEN** 他的副本里先有一个写着 `hi` 的展示实体，之后写着 `yo`，位置和服务端一样

#### Scenario: 删掉
- **WHEN** `/kill` 掉这个展示实体
- **THEN** 他的副本里没有它了

#### Scenario: 标记不发
- **WHEN** 在他身边 `/summon marker`
- **THEN** 他没有收到这个实体

### Requirement: 对话框同步
`/dialog show`、`/dialog clear` SHALL 发给选到的玩家。服务端载入了的对话框和标签 SHALL 在他进来时和数据包重载以后发给他，对话框里提到的别的对话框、暂停菜单和快捷操作里加的 SHALL 从这一份里找。

#### Scenario: 打开和关掉
- **WHEN** 控制台对 Bob 执行 `/dialog show Bob <数据包里的对话框>`，再执行 `/dialog clear Bob`
- **THEN** Bob 的客户端打开这个对话框，标题一样，之后关掉；别的玩家没有反应

#### Scenario: 点到另一个对话框
- **WHEN** 打开的对话框里有一个按钮，指向数据包里的另一个对话框
- **THEN** 客户端手里有那一个，不用再问服务端

#### Scenario: 读不懂的对话框
- **WHEN** 客户端收到读不懂的对话框数据
- **THEN** 记一条警告，不打开，不断开

### Requirement: 旁观附身同步
旁观的玩家附到别的实体上、看回自己 SHALL 用 `set_camera` 告诉他。客户端 SHALL 从副本里那个实体的眼睛看，视角跟着它转。

#### Scenario: 附上去
- **WHEN** 旁观的玩家执行 `/spectate` 附到一头牛上，牛转身
- **THEN** 他的镜头在牛的眼睛那里，跟着牛转，鼠标转不动

#### Scenario: 对象没了
- **WHEN** 那头牛死了
- **THEN** 他看回自己

### Requirement: 路径点同步
玩家定位栏上的点 SHALL 用 `waypoint` 发给他，新增、变了、没了各发一次，不变的 SHALL NOT 每刻重发。

#### Scenario: 出现和改颜色
- **WHEN** 一只生物有了发信号的范围，玩家在范围里，再用 `/waypoint modify` 改它的颜色
- **THEN** 他的定位栏上出现这个点，颜色跟着变，方向和服务端算的一样

#### Scenario: 走出范围
- **WHEN** 他走出范围
- **THEN** 这个点没了

### Requirement: 后处理效果同步
玩家身上的后处理效果 SHALL 在变了的时候按次序整份发给他，进来时有的 SHALL 发一次。

#### Scenario: 加上和清掉
- **WHEN** 对他执行 `/posteffect` 加上 `minecraft:invert`，再清掉
- **THEN** 他的副本里先有这一个，之后没有

### Requirement: 闪电照亮天空
客户端 SHALL 在收到的闪电亮着时自己照亮天空，照 26.3 `LightningBolt.tick` 两刻后暗下来。

#### Scenario: 亮一下
- **WHEN** 联机的玩家身边落下一道闪电
- **THEN** 他的天空照亮的计数是 2，闪电没了以后两刻归零
