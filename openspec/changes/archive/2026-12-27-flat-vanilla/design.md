# 设计

### D1 按设置铺层

照 `FlatLevelSource`、`FlatLevelGeneratorSettings.updateLayers`：设置的形状照 `world_preset/flat.json`，`layers` 从下往上写，铺到世界最低一层上面。每一列都一样，只造一份共用。层数超过世界高度、方块名不认识时报错，世界打不开。

原版层数超过世界高度时是截掉多的，这里报错：设置只会来自自带的预设和手改的存档，截掉不容易发现。

### D2 旧存档不变

旧的超平坦存档不写 `generator`，读出来是「0 到 2047、设置是空的」。生成器看到设置里没有 `settings` 就照旧给厚平地，所以旧世界打开以后地形不变，再存也还是旧写法。新的超平坦高度不是 0 到 2047，走已有的 `generator` 字段。

### D3 厚平地留给测试

一百多条测试和自测视图把东西摆在 y = 64 的草面上，挪一遍没有好处。`Registry` 加一份不列出的预设（照原版：不进 `#minecraft:normal`、`#minecraft:extended` 标签的预设在界面上选不到），`rmc:thick_flat` 放在里面；按名字找得到，存档能记，界面不出现。测试里原来用 `minecraft:flat`、又靠草面高度的，改用它；断言不动。

### D4 出生点

`ChunkGenerator.getOrigin` 默认是区块 (0, 0)，超平坦没有改它，所以照 `setInitialSpawn` 得到 (0, −60, 0)。
