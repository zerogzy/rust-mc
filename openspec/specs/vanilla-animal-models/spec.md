# vanilla-animal-models Specification

## Purpose

牛、猪、羊、鸡、狼、狐狸、猫照原版 26.3 的模型、贴图和动作画，羊毛和项圈是外加的层；模组可以登记自己的渲染器换掉它们。

## Requirements

### Requirement: 照原版的模型画

没装 `betteranimalmodels` 时，牛、猪、羊、鸡、狼、狐狸、猫的成体和幼体 SHALL 用原版 26.3 的模型、走路动作和贴图画。贴图 SHALL 从本机的官方 jar 读。

#### Scenario: 站着的样子

- **WHEN** 画站着的各种动物，成体和幼体各一只
- **THEN** 脚踩在地面上，高度和原版模型一样：牛 25 像素、小牛 16 像素、猪 16 像素、鸡 15 像素；猫缩成原模型的八成

#### Scenario: 走路

- **WHEN** 画一头步幅 0.5、腿摆到头的牛
- **THEN** 每条腿转了 0.7 弧度，对角的两条往同一边，另两条往另一边

#### Scenario: 贴图都有

- **WHEN** 从本机的官方 jar 读每种动物用到的全部贴图
- **THEN** 都读得到，大小和模型定义的一样

### Requirement: 羊毛和项圈

羊毛、染色羊的底毛、驯服的狼和猫的项圈 SHALL 照原版作为外加的层，按染料的颜色画。

#### Scenario: 染过色的羊

- **WHEN** 画白羊、红羊、剪了毛的红羊、红色的小羊
- **THEN** 白羊是身体加 E6E6E6 的羊毛；红羊多一层同色的底毛；剪了毛的红羊只剩身体和底毛；小羊有羊毛没有底毛

#### Scenario: 项圈

- **WHEN** 画野的和驯服了的狼、猫，项圈是红色
- **THEN** 野的只有身体，驯服的多一层红色染料颜色的项圈

### Requirement: 坐、睡、躺、吃草

狼、狐狸、猫坐下，狐狸睡觉，猫躺下，羊低头吃草时 SHALL 照原版摆姿势。

#### Scenario: 各种姿势

- **WHEN** 画坐着的狼、狐狸、猫，睡着的狐狸，躺着的猫，低头吃草的羊
- **THEN** 坐着的和站着的高度不同，也不陷进地里；睡着的狐狸更矮；躺着的猫侧倒，宽过站着时的一倍半；吃草的羊头低下去

### Requirement: 装上 Better Animal Models

装了 `betteranimalmodels` 时，这七种动物 SHALL 用它的模型和贴图，和这个变更以前一样。

#### Scenario: 用它的模型

- **WHEN** 只装 `betteranimalmodels`，加载动物的模型
- **THEN** 不登记原版的渲染器，画的是 Better Animal Models 的

### Requirement: 换资源包时动物跟着换

游戏开着换资源包时，动物的贴图 SHALL 和方块贴图在同一帧换成新选的包里的，不用重启。

#### Scenario: 换上带动物贴图的包

- **WHEN** 选一个带 `textures/entity/cow/cow_temperate.png` 的资源包，点完成
- **THEN** 换好以后牛用包里的贴图，别的动物照旧
