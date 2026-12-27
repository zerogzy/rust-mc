## ADDED Requirements

### Requirement: 算镜头角度的事件

照 NeoForge `ViewportEvent.ComputeCameraAngles` 和 `CalculatePlayerTurnEvent`，模组 SHALL 能改这一帧镜头的俯仰、偏航、歪头，和鼠标转视角的快慢。

#### Scenario: 歪头

- **WHEN** 模组把歪头加 10 度，把鼠标灵敏度减半
- **THEN** 画面歪 10 度，同样的鼠标移动转过的角度变小；玩家自己的朝向不因歪头而变

### Requirement: 换快捷栏格子可以拦

模组 SHALL 能在按数字键、滚滚轮换快捷栏格子之前拦下来，之后自己换过去。

#### Scenario: 收好再换

- **WHEN** 模组拦下换到第 3 格，过几刻自己换过去
- **THEN** 这几刻里选中的还是原来那格，之后是第 3 格

### Requirement: 世界里每帧能做的事

世界里每帧 SHALL 发一次事件，在输入和这一帧的几刻都走完以后、摆镜头之前，带着按着的移动键、这一帧走完的几刻、画面上的眼睛和画面显示的是服务端第几刻；模组 SHALL 能在里面换格子、对调两手、按一下使用键、不让疾跑、转朝向、把收到就处理的消息现在就送走。模组 SHALL 能改最终的视野、藏起准星或让它张开。

#### Scenario: 不让疾跑

- **WHEN** 玩家在疾跑，模组每帧都说不许疾跑，之后不再说
- **THEN** 说的时候跑不起来，不说以后又能跑

#### Scenario: 最终的视野

- **WHEN** 模组把第一人称的最终视野乘四分之一
- **THEN** 第一人称的画面放大四倍，第三人称不变

### Requirement: 物品图标上能多画一层

照 NeoForge `RegisterItemDecorationsEvent`，模组 SHALL 能给某种物品的图标上面、耐久条下面加画一层，拿得到这一叠和图标的位置。

#### Scenario: 角标

- **WHEN** 模组给石头登记了一层，画石头和泥土的图标
- **THEN** 石头的图标上多出模组画的，泥土没有
