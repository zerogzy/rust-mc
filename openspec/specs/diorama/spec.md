# diorama Specification

## Purpose

立体地图模组（`mods/diorama`，默认不装）：世界地图、小地图和路标。不装时没有地图、没有它的五个按键和设置，和原版一样。

## Requirements

### Requirement: 世界地图

装了 `diorama` 时，在世界里按 M SHALL 打开世界地图，再按一次或按 Esc SHALL 关掉；开着时世界 MUST NOT 暂停。Esc SHALL 先关掉里面开着的输入框、菜单、面板，都没有时才关地图。没装时 MUST NOT 有这些按键和界面。

#### Scenario: 按 M 开关

- **WHEN** 在标题画面按一次 M，进世界再按一次，开着地图时又按一次
- **THEN** 标题画面上没反应，世界里打开地图，最后关掉

### Requirement: 小地图

右上角 SHALL 画以玩家为中心的小地图，按 = 和 − 缩放；大地图开着、藏起界面时 MUST NOT 画。设置 SHALL 存在模组的配置文件里。

#### Scenario: 缩放存得住

- **WHEN** 按一次放大，重新加载配置，再按两次缩小
- **THEN** 配置里的缩放先是 1，后是 −1

### Requirement: 路标

路标 SHALL 存在这个世界的 `waypoints.json`，在地图、小地图和世界里画出来；换世界时 MUST NOT 带过去。玩家死亡时 SHALL 自动加一个死亡点，最多留最近的 5 个。

#### Scenario: 死亡点

- **WHEN** 玩家在七个地方各死一次，每次死亡画面开着好几帧
- **THEN** 文件里是最近五次的位置，一次一个

#### Scenario: 世界里看得到

- **WHEN** 玩家正对着 100 格外的路标，身后还有一个
- **THEN** 正对着的写着名字和 100 格，身后的不画；回标题画面再进一个没有路标的世界，什么都不画
