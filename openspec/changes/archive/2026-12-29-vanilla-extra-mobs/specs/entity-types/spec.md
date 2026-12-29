## MODIFIED Requirements

### Requirement: 注册实体类型

模组在初始化时 SHALL 能注册实体类型，全名是 `<模组 id>:<路径>`，指明了别的命名空间时用那个（见 `content-registry`「模组的内容挂在自己的命名空间下」），写法照 `EntityType.Builder`：`of(实体类, 分类)`、`sized(宽, 高)`、`eye_height`、`client_tracking_range`、`update_interval`、`can_spawn_far_from_player`；不写尺寸时是 0.6×1.8。注册返回的键里有全名和种类编号，编号接在原有 8 种后面，按模组列表的顺序和注册的先后排。全名同时是这种生物的存档名和按名字查种类用的名字。路径不合法、同一个全名注册两次、和原有种类重名时启动 SHALL 失败，报错里有模组 id 和这个名字。

#### Scenario: 注册后按全名查得到

- **WHEN** 测试模组 `rmc_test_e` 注册 `critter`（分类 `Creature`，`sized(0.4, 0.95)`）
- **THEN** 按名字 `rmc_test_e:critter` 查到这个种类，它的存档名是 `rmc_test_e:critter`，宽 0.4 高 0.95；按 `critter` 查不到

#### Scenario: 编号接在原有的后面

- **WHEN** 测试模组先注册 `critter` 再注册 `beast`，模组列表里它前面没有别的模组注册实体类型
- **THEN** `critter` 的编号是 8，`beast` 是 9，生物种类一共 10 种

#### Scenario: 不写尺寸取默认值

- **WHEN** 测试模组注册一个类型，只写了分类
- **THEN** 这个种类宽 0.6 高 1.8

#### Scenario: 同名注册两次

- **WHEN** 测试模组把 `critter` 注册了两次
- **THEN** 启动失败，报错里有 `rmc_test_e:critter`

#### Scenario: 路径不合法

- **WHEN** 测试模组注册路径 `Bad Name`
- **THEN** 启动失败，报错里有 `rmc_test_e` 和 `Bad Name`

#### Scenario: 注册到原版的命名空间

- **WHEN** 测试模组指明 `minecraft` 注册 `critter`
- **THEN** 按 `minecraft:critter` 查到它，存档名是 `minecraft:critter`；群系名单里的 `minecraft:critter` 抽中时放的是它

#### Scenario: 和原有的种类重名

- **WHEN** 测试模组指明 `minecraft` 注册 `cow`
- **THEN** 启动失败，报错里有 `rmc_test_e` 和 `minecraft:cow`
