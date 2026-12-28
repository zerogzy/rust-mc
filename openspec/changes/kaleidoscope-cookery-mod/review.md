# 自查

- 引擎里搜过两个模组的方块种类、效果、物品名、`world::food`、`sim::food`，没有剩下的分支；注释里还提到森罗的只有酒馆的那几处和座位没有坐姿那一条。
- `kaleidoscope-drops` 的场景都在两个模组的 `tests/` 里；烧烤草帽的三样和数字没变，厨房自己的八样是新的（原来没做）。
- 即时熔炼认矿石从“名字以 `_ore` 结尾”改成照 jar 看 `c:ores`。
- 引擎的测试里拿两个模组的东西举例的换成了还在引擎里的，断言没有减少；`没有东西可收` 换成了 `原料不够的配方`，仍然是一人看到、另一人没收到。
- 原来的 `lunch_bag_then_dig`、`thread_beef_skewer`、`grilling_pepper_and_houttuynia` 搬进了两个模组。
