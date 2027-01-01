# 世界配方审查

## 场景对照

第一组在 crates/sim/tests/scenario/world_recipes.rs。存档互不影响对应 saves_are_isolated，包顺序和重载对应 pack_order_reload_and_toggle，精确覆盖对应 overrides_only_the_full_recipe_id 和 replacing_smelting_keeps_smoking，坏配方对应 malformed_recipe_is_reported_without_losing_valid_recipe。

## 第一组源码对照

对照 4f9f3f1b9 到 e7014238b，检查 26.3 的 RecipeManager、RecipeMap、SimpleJsonResourceReloadListener 和炉子取燃料的顺序。

1. 采纳。命令原来单独读文件，模组配方解析失败也可能学会。7d45bbbb0 改用成功解析的名字。
2. 采纳。原来加无关标签也可能切换熔炼查询的优先级。7d45bbbb0 让战利品熔炼和炉子查同一张表，同名模组资源取最后一条。
3. 采纳。20ca0a28c 给错误日志补包名，场景核对同一行有包名和资源名。
4. 采纳。08c4be8ea 把高炉和烟熏炉的资源名分开导出，补普通熔炉和烟熏炉分别覆盖的测试。老模块内置的无资源名配方没有同名资源可覆盖。

原来烧炼要求 cookingtime 并截取到 1～65535，缺少未移植物品时跳过配方，均沿用 mod-recipes。炉子实际耗时、菜单和同步分别由第二、三组验证。
