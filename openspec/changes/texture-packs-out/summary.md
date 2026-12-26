# 收尾说明：texture-packs-out

三个材质包（Wild Vanilla、Fresh Ores and Ingots、Saturated Grass）移出底层，不再编进游戏；底层只用官方 jar 的外观。照原版做了资源包。

做了的：

1. **底层回到官方的样子**：花草、高植物、矿物、锭、草的颜色都和官方 26.3 一样。给 Fresh Ores 做的"透明度 252、253、200 当发光记号"也去掉了。
2. **`run\resourcepacks\` 文件夹**：放 zip 或文件夹，默认一个也不开。仓库里没有任何包。
3. **选项 → 资源包**：照原版的界面。左边可用、右边已选，点图标选上、取消、上移、下移；能搜索、能打开文件夹、能把文件拖进窗口。格式不合的底色是红的，选之前问一句。
4. **点"完成"当场换上**，不用重开，世界可以开着；没改就什么也不做。包坏了换不上时退回一个也不选。
5. **记住选了哪些**：`options.json` 里的 `resourcePacks`、`incompatibleResourcePacks`，写法和原版 `options.txt` 一样。
6. **半透明层丢像素的门槛从 0.01 改成原版的 0.1**。

旧存档不受影响。旧设置当成一个包也没选。

## 怎么看

- 三个包：把 `C:\Users\12953\Documents\CraftSim\资源库\{wild_vanilla,fresh_ores,saturated_grass}\原始文件\` 里的 zip 复制到 `run\resourcepacks\`，进 选项 → 资源包 选上。Wild Vanilla 是 1.21.4 的格式，会问一句，点"是"。
- `client.exe --preset 原版 --no-minimap --time 6000 --ui-test packs:screen`：选择界面。
- `… --preset 原版 … --ui-test packs:swap --out x.png`：把泥土换成纯红再换回来，比三张截图的颜色，不对就以退出码 1 退出。
- 环境变量 `RMC_RESOURCE_PACKS` 指一个放着包的文件夹，`--preset 上次 … --ui-test texpacks`（`texpacks:back`、`texpacks:gui`）：全部选上，摆一片花草和矿物。不设这个变量就是官方的样子。

只要官方 26.3 的 jar，不要别的 jar。

## 数字（`bench.md`）

换一次包 2.7～4 秒（在后台，画面照走），换上那一帧停 0.2 秒左右；别的会话在编译时到过 10 秒、1.6 秒。

## 和原版不一样的

1. 换包时不盖全屏的载入画面，只在下面显示一行字。
2. 包里的声音、字体、图集定义、着色器不读；`filter` 不认；没有编程艺术、高对比度两个内置包。
3. 天空贴图、生物、玩家默认皮肤不跟着包换。

## 下一条线要照着改的地方

- 从官方 jar 读东西走 `Jar::read`、`Jar::texture`，就自动跟着资源包；要绕开的用 `jar.with_packs(Default::default())`。
- **按贴图层号、材质编号记东西的静态缓存一律用 `world::swap::PerLook`**，不要用 `OnceLock`、`LazyLock`：换包以后编号全变。
- 自己有后台网格任务的，照 `Ships`、`LodStreamer` 加 `hold`、`idle`、`restart`，在 `packswap.rs` 的 `packs_frame`、`put_on` 里接上。
- 启动时读一次、以后不重读的界面贴图，加进 `Gui::reload`。
