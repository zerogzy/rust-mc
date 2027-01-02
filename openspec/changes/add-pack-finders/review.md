# 审查记录

## 1.3 包的位置和 jar 所有权

在 `crates`、`mods` 核对了包列表、生成器上下文、地形指纹、`Pack::open`、`ModJar` 和 `.jars` 的调用。旧测试依赖的是构造参数的类型，没有需要替换的断言或期望值。

### 产品和基准调用处

- `structure/src/{lib,pack}.rs` 定义并导出包来源，`world/src/lib.rs` 转导出。`structure/src/pack.rs`、`modjar/src/pack.rs`、`assets/src/packs.rs` 保留路径入口，另接文件来源。
- `world/src/generator.rs` 的 `GeneratorContext.packs`、`world/src/vanilla/structures.rs` 的 `load` 和缓存键改用 `PackAt`。`world/src/vanilla.rs` 原样转交。`world/src/bin/bench_structures.rs` 的 `normal` 筛掉结构集参数后再转。
- `sim/src/commands/packs.rs` 的 `paths` 按原顺序包装路径，`load` 解引用后调用 `Pack::of_mod`。`client/src/replica/generator.rs` 的 `installed` 直接接收新列表，写法不变。
- `server/src/world/session.rs` 的 `prepare`、`client/src/bench_view.rs` 在传入地形前转换命令行路径。`server/src/world/save.rs` 的两个 `terrain`、`stems.rs` 的 `stems` 和 `build`、`recipe.rs` 的 `Here.packs`、`fingerprint` 和 `files` 接新列表。官方 jar 仍传路径。
- `modjar/src/lib.rs` 的 `Jars.jars`、`scan`、`add_bundled` 和 `by_mod`，以及 `modload/src/lib.rs` 启动时的改名。其余遍历、筛选和字段访问可自动解引用，包括 `jvmbridge/src/lib.rs`、`assets/src/{resource,packs}.rs`、`audio/src/events.rs`、`sim/src/{hooks/entity,rules/jar}.rs`。

### 旧测试和测试辅助

- `sim/tests/scenario/commands_structure.rs` 两处路径数组（保留检查 pack.mcmeta 的原断言），`commands_terrain_edit.rs` 的 `build`。
- `world/tests/integration/jar_vanilla_structures.rs` 的 `build`，`world/tests/scenario/vanilla_structures.rs` 的 `build`、`build_past`，`vanilla_structures_data.rs` 的 `build`，`vanilla_structures_save.rs` 的可选包列表，`structure_search.rs` 的双包数组。
- `game/tests/scenario/vanilla_spawn.rs` 的 `terrain_from`，`mods/vanilla_extra/tests/scenario/jar_structure_sets.rs` 的包数组和 `villages_jar.rs` 的 `build_with`。
- `server/src/world/stems.rs` 的 `later_pack_wins_and_order_is_vanilla`，`server/src/world/recipe.rs` 的 `print` 和「同样的东西」。
- `sim/tests/jar_recipes_loot.rs` 的 `retain`，`modlist/tests/scenario/{mod_loading,bundled_refs}.rs`、`modjar/tests/scenario/{mod_resources,bundled_resources}.rs`、`jvmbridge/tests/scenario_compat_bridge.rs` 的遍历、长度和空表检查都无需改写。只传空切片或只调用路径入口的测试也保持原样。
