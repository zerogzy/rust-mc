## MODIFIED Requirements

### Requirement: 模组的内容挂在自己的命名空间下

模组在初始化时注册的方块和物品，SHALL 用这个模组的 id 作命名空间，模组只给出路径。模组 SHALL 能指明另一个命名空间来注册（照 NeoForge `DeferredRegister.create(注册表, 命名空间)`，补原版缺的内容用 `minecraft`）；和已有的全名重复时照「重复注册报错」。同一个方块可以同时注册一个同名的方块物品。路径不合法时 SHALL 启动失败，报错里含有模组 id 和那个路径。

#### Scenario: 注册方块和方块物品

- **WHEN** 模组 `rmc_test_a` 注册方块 `widget`，并给它注册方块物品
- **THEN** 能按 `rmc_test_a:widget` 查到这个方块，也能按 `rmc_test_a:widget` 查到这个物品，物品放下去是这个方块；`minecraft:widget` 查不到

#### Scenario: 路径不合法

- **WHEN** 模组 `rmc_test_a` 注册方块 `Widget`
- **THEN** 启动失败，报错信息里同时含有 `rmc_test_a` 和 `Widget`

#### Scenario: 指明原版的命名空间

- **WHEN** 模组 `rmc_test_a` 指明 `minecraft` 注册物品 `widget`，出来以后再注册物品 `gadget`
- **THEN** 查得到 `minecraft:widget` 和 `rmc_test_a:gadget`，查不到 `rmc_test_a:widget`

#### Scenario: 和原版的物品重名

- **WHEN** 模组 `rmc_test_a` 指明 `minecraft` 注册物品 `diamond`
- **THEN** 启动失败，报错里有 `rmc_test_a` 和 `minecraft:diamond`
