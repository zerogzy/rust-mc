# farmers-delight Specification

## Purpose

装上农夫乐事时多出来的炉灶、厨锅、砧板、作物、沃土、派和宴席、刀的掉落，以及滋养和舒适两种效果；默认不装，不装时没有这些方块和物品。

## Requirements

### Requirement: 农夫乐事是可选的模组

农夫乐事的方块、物品、效果和配方 SHALL 由模组 `farmersdelight` 提供，默认不装；不装时引擎 MUST NOT 有它们。

#### Scenario: 默认不装

- **WHEN** 按默认的模组列表启动
- **THEN** 没有 `farmersdelight` 的方块、物品和效果

#### Scenario: 装上

- **WHEN** 带着 `farmersdelight` 启动
- **THEN** 表里的方块和物品都认得，厨锅和砧板的配方里的材料和成品都认得

### Requirement: 炉灶和厨锅

点着的炉灶 SHALL 烤放在上面的六样东西，烤好了弹出来；站在点着的灶面上 SHALL 被烫，潜行不烫。厨锅放在热源上 SHALL 按配方煮，煮好的 SHALL 要有配方要的容器才盛得出来；底下没有热源 SHALL 不煮。

#### Scenario: 炉灶烤肉

- **WHEN** 点着的炉灶上放一块生牛肉，等够时间
- **THEN** 炉灶空了，弹出一块牛排

#### Scenario: 站在灶面上

- **WHEN** 玩家站在点着的炉灶上，再潜行站着
- **THEN** 站着时受伤，潜行时不受伤

#### Scenario: 煮一锅

- **WHEN** 点着的炉灶上的厨锅里放一道菜的料和它要的碗，等够时间
- **THEN** 料用掉了，出口有一份盛好的菜

#### Scenario: 没有热源

- **WHEN** 厨锅底下没有热源，放一样的料，等一样久
- **THEN** 料还在，没有出菜

### Requirement: 砧板

拿对得上配方的工具右键砧板上的东西 SHALL 切开，掉出配方的产物，工具磨损 1；工具不对 SHALL 切不动。

#### Scenario: 切卷心菜

- **WHEN** 砧板上放一颗卷心菜，拿刀右键
- **THEN** 掉出两片卷心菜叶，刀少了耐久，砧板空了

#### Scenario: 工具不对

- **WHEN** 砧板上放一颗卷心菜，拿镐右键
- **THEN** 卷心菜还在砧板上

### Requirement: 作物和沃土

番茄、水稻、卷心菜、洋葱 SHALL 照原模组生长；番茄 SHALL 能顺着绳子往上爬，没了以后绳子留下。有机肥 SHALL 慢慢变成沃土，沃土拿锄头锄 SHALL 变成沃土耕地，沃土耕地干了 SHALL NOT 变回泥土。

#### Scenario: 收番茄

- **WHEN** 右键长满的番茄
- **THEN** 掉出一到两个番茄，植株退回第 0 龄

#### Scenario: 沃土耕地不干

- **WHEN** 旁边没有水的沃土耕地走很多次随机刻
- **THEN** 湿度降到 0 以后还是沃土耕地

#### Scenario: 绳子上的番茄

- **WHEN** 拆掉绳子上的番茄
- **THEN** 那一格变成绳子

### Requirement: 派和宴席

派 SHALL 能一口口吃，拿刀右键 SHALL 切下一块；宴席 SHALL 要拿碗盛，盛一份少一份。拿刀右键蛋糕 SHALL 切下一块蛋糕。

#### Scenario: 切派

- **WHEN** 拿刀右键一整个苹果派
- **THEN** 掉出一块苹果派，派少了一口

#### Scenario: 盛一份

- **WHEN** 空手右键烤鸡，再拿碗右键
- **THEN** 空手时没有变，拿碗时得到一份，烤鸡少了一份

### Requirement: 滋养和舒适

滋养 SHALL 让饥饿不消耗，要拿饱和回血时不起作用；舒适 SHALL 在没有饱和时每 80 刻回 1 点血。

#### Scenario: 舒适回血

- **WHEN** 带着舒适、掉了血、饱和是 0，过 80 刻
- **THEN** 血多了 1 点

#### Scenario: 滋养

- **WHEN** 满血的人带着滋养疾跑很久
- **THEN** 饥饿没有减少

### Requirement: 刀的掉落

拿刀割草、收熟了的小麦和水稻 SHALL 出稻草；拿刀宰的牛 SHALL 多掉一块皮，鸡 SHALL 多掉一根羽毛。

#### Scenario: 收小麦

- **WHEN** 拿刀和空手各拆一株长满的小麦
- **THEN** 拿刀的多出一份稻草，空手的没有

#### Scenario: 宰牛

- **WHEN** 拿刀和空手各打死一头牛，随机数一样
- **THEN** 拿刀的多一块皮
