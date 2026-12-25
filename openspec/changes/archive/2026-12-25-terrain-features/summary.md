# 收尾说明：terrain-features

原版世界（`minecraft:normal`）里有树、花草、珊瑚和海草、雪和冰、沙漠水井了，用的是原版 26.3 的地物数据和算法。远景也有树和雪，一直到 30720 格。默认预设没改；真实地球和超平坦不变。去过的旧原版世界里，去过的区块不补树，没去过的有。

## 怎么看

release 客户端，要本机有官方 26.3 的 jar，不要求 `run/mods/` 里有哪个 jar：

```
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:forest --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:jungle --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:snow   --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:reef   --out <png>
target\release\client.exe --offscreen --preset 上次 --ui-test terrain:desert --out <png>
```

- 五个视图各自找地方站，除了截图还数附近的方块（树干和树叶、雪、珊瑚等），不够时退出码 1。截图左边一团灰方块是测试视图自己撒的石头碎屑，不是地形。
- `terrain:plains`、`mountain`、`coast` 和 `terrain-play:vanilla` 照旧能用。
- 自己逛：`client.exe --world-preset minecraft:normal`，或者在菜单里新建。
- 不要地物：预设的生成器设置里写 `"features": false`。

## 等用户定的

1. **相邻区块各自装饰再叠起来**，和原版不完全一样：原版后装饰的区块看得到先装饰的。换来的是结果和走的先后无关、能并行。代价是区块边界上偶尔两棵树的树冠叠在一起。单个区块的装饰和原版逐方块一致（`levelgen-features` 对过）。
2. **可疑的沙子引擎里没有**，沙漠水井的井底是普通沙子。
3. **`vanilla-terrain` 规格「原版主世界的方块」的原文**说每一格等于去掉地物的地形，现在只在 `"features": false` 时成立。我只在新规格里写明了，没改原文，要不要改写等用户定。
4. **地表的树和花草放在底层**，不放进"原版扩展模组"：这是规划会话的推断，没问过用户。

## 性能

完整的在 `bench.md`，和同一台机器上没有地物的 main 比：

- **飞 60 格/秒时最慢 1% 的帧 22～31 ms，main 15 ms，1.4～2.0 倍，超过 1.5 倍的线，没有修**（`debt.md`「性能」）。飞 20 是 1.2 倍。都没有空洞。
- 进世界 0.38～0.44 秒，比 main 快。全部填满 18.2～18.8 秒，1.1 倍。
- 内存峰值多约 520 MB（2.6 GB 对 2.1 GB）。
- 单线程一列 1.95 ms，加地物以前 0.81 ms。

## 做的时候发现并修掉的

- 天然的珊瑚、海泡菜没含水：引擎和原版的默认状态不一样。
- 读官方 jar 从一个个小文件跳着读改成整个读进内存，进原版世界比上个变更还快。
- 飞行时主线程现算蜂巢，一次最多卡 101 ms；细远景的缓存太小，人一动就反复重算。

和原版不一样的、远景近似的、没做的在 `debt.md`。
