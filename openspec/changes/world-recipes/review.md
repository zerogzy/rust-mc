# 世界配方审查

## 场景对照

第一组在 crates/sim/tests/scenario/world_recipes.rs。存档互不影响对应 saves_are_isolated，包顺序和重载对应 pack_order_reload_and_toggle，精确覆盖对应 overrides_only_the_full_recipe_id 和 replacing_smelting_keeps_smoking，坏配方对应 malformed_recipe_is_reported_without_losing_valid_recipe。

第二组在 crates/game/tests/scenario/world_recipes.rs。合成和自动合成对应「物品栏合成跟随世界重载」「工作台合成跟随世界重载」「自动合成器按触发时生效的世界配方结算」。炉子和营火对应「熔炉和营火分别按世界配方的炉种数量和时间结算」「长时燃料和中途换配方」「点火时才按速度提供器计算总时长」。两种切石界面对应「切石机拒绝重载前和停包前的选中结果」和 mods/sophisticatedbackpacks/tests/scenario/backpacks.rs 的「背包切石拒绝同序号替换和停包后的旧结果」。

第三组在 crates/client/src/scenario_world_recipes.rs。进服和换服对应「进服摆料后换服不留旧配方」和 mods/jei/src/view.rs 的「世界配方按原料和产物都能查到同一个摆放下标」。在线更新对应「单人开着切石界面时重载和停包」「专服开着切石界面时重载和停包」。分片顺序和确认见 crates/server/src/sync/recipes.rs 的 partial_and_late，表的往返和坏数据见 crates/sim/src/rules/sync.rs 的 round_trip。

## 第一组源码对照

对照 4f9f3f1b9 到 e7014238b，检查 26.3 的 RecipeManager、RecipeMap、SimpleJsonResourceReloadListener 和炉子取燃料的顺序。

1. 采纳。命令原来单独读文件，模组配方解析失败也可能学会。7d45bbbb0 改用成功解析的名字。
2. 采纳。原来加无关标签也可能切换熔炼查询的优先级。7d45bbbb0 让战利品熔炼和炉子查同一张表，同名模组资源取最后一条。
3. 采纳。20ca0a28c 给错误日志补包名，场景核对同一行有包名和资源名。
4. 采纳。08c4be8ea 把高炉和烟熏炉的资源名分开导出，补普通熔炉和烟熏炉分别覆盖的测试。老模块内置的无资源名配方没有同名资源可覆盖。

原来烧炼要求 cookingtime 并截取到 1～65535，缺少未移植物品时跳过配方，均沿用 mod-recipes。炉子实际耗时、菜单和同步分别由第二、三组验证。

## 第二组

对照 08c4be8ea 到 91fe36fde 和 26.3 的 CraftingMenu、CrafterBlock、AbstractFurnaceBlockEntity、CampfireBlockEntity、StonecutterMenu。

1. 采纳。7cb28c42b 清掉收起的精妙背包切石页的旧序号，增加关页再开场景。
2. 采纳。887c6953d 背包手动和自动熔炼都查当前表，按成品数量检查空位。
3. 采纳。按 1 月 2 日规划答复，eeb23a4dd 把炉子四项计时、存档、命令改为整数，显示沿用短整数。补超长时间存取、实际高炉和烟熏炉、重载中途换配方场景。换燃料按完成比例重算，配方缺失时保留进度。正在走刻的实体已登记，无需再次插入走刻集合。
4. 采纳。eeb23a4dd 按组件有无判断燃料入槽，摆料检查炉种，成品合并检查组件。燃料提供器错误记日志。后续继续检查点火求值，额外上下文按规划答复另列待办。
5. 原有的学习限制、合成器吐出顺序、叠放燃料剩余物和桶规则不属于本次数据包切换，单列跟踪。网络旧操作归第三组。
6. a19ec7e88 补点火时求燃料和倍率，按 Item 和 ContextFloatProviders 的规则给快速炉种还原未折半的烧制时间。存档保留倍率，界面仍按短整数显示。

## 第三组

53177550572 复现三项客户端场景缺少同步。53183238994、53189208534 暴露场景用到未登记的物品，改用已经在合成和炉子场景中验证的砂砾和燧石，保留同下标替换和停包后的完整物品栏断言。53194054176 两项通过，工作区全目标检查通过。
