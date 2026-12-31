# 设计

### D1 方块

照 26.3 `Blocks.SOUL_SOIL`：`Properties.of().mapColor(COLOR_BROWN).strength(0.5F).sound(SoundType.SOUL_SOIL)`，没有自己的类，不写行为；模组登记的整格方块要写 `full_support()`，不写就没有窒息、挡移动这两条。登记在灵魂沙旁边（`mods/vanilla_extra/src/nether_wart.rs`），创造页的次序照 `CreativeModeTabs`：灵魂沙、灵魂土插在骨块前面，同一个函数登记的地狱疣插在睡莲前面（原来都加在页尾）。`SoundType.SOUL_SOIL` 加在 `crates/world/src/blocks/builder.rs`。

标签（`soul_speed_blocks`、`mineable/shovel` 等 11 个）在仓库的 `crates/world/data/vanilla_tags.json` 里本来就有灵魂土；战利品表、模型、贴图、名字从官方 jar 读。都不另写。

挖的刻数照 `BlockBehaviour.getDestroyProgress`：空手 1 / 0.5 / 30，15 刻；石锹 4 / 0.5 / 30，4 刻。

### D2 测试

`enchantment_ground_jar.rs` 里用安山岩当灵魂土的都换成真的灵魂土，断言不改。「灵魂疾行」那条在真的灵魂沙、灵魂土上测（不装数据包），蜂蜜块、安山岩加数据包的四种照旧，守着"数据包能往标签里加"。

### D3 联机和性能

没有新的包，协议版本不动。热路径没有改动，只多一种方块，不跑分。
