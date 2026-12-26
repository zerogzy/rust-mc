## 1. 底层回到官方外观

- [x] 1.1 `EXTRA` 去掉 `packs.bin`，删 `crates/assets/data/packs.bin`、`tools/材质包导出/`；`entity.wgsl` 去掉透明度记号（design.md D6）。
- [x] 1.2 `fs_glass` 两处门槛改 0.1（design.md D7）。先查原版着色器里的数再改。
- [x] 1.3 场景测试「一个包也不选」「透明度 252 的像素照常受光」「门槛两侧」；读官方 jar 的登记进本机清单。提交。

## 2. 认包和叠放

- [x] 2.1 `assets/src/packs.rs`：认包、格式范围、叠加层；`Jar::read`、`AssetIndex` 先问选中的包（design.md D1、D2）。
- [x] 2.2 派子代理写场景测试：「认资源包」两个、「叠放的先后」两个，测试包在临时目录里现做。提交。

## 3. 当场换上

- [x] 3.1 外观表、精灵表、粒子表能换，加版本号；全仓搜按层号记的缓存逐个改（design.md D3）。
- [x] 3.2 `gfx`：换地形贴图、材质、四边形、大图、准星。
- [x] 3.3 换包的次序（design.md D4），失败时退回。
- [x] 3.4 场景测试「开着世界换包再换回来」「什么也没改」；变异检查：不等手上的网格收完、版本号不加。提交。

## 4. 界面和设置

- [x] 4.1 `gui/menu/packs.rs`：两列、图标上的箭头、搜索、不兼容确认、打开文件夹、拖文件进来（design.md D5）；设置页的按钮接上。
- [x] 4.2 设置里的 `resourcePacks`、`incompatibleResourcePacks`，启动时读。
- [x] 4.3 场景测试：「选择界面」两个、「重开以后还在」。提交。

## 5. 视图

- [x] 5.1 `packs:screen`（界面）、`packs:swap`（世界里换包前后各一张）；旧的 `texpacks` 视图改成从 `RMC_RESOURCE_PACKS` 指的目录读包，用来看三个原始 zip。release 客户端跑，看截图。提交。

## 6. 收尾

- [x] 6.1 `bench.md`：换一次包多久、一份外观表多大。
- [x] 6.2 展示清单 16 个视图照旧通过（草和花的样子会变回原版，写明）。
- [x] 6.3 `计划.md`、`docs/交接单/材质包交接.md` 里写着"做进游戏本体"的几行改掉。
- [x] 6.4 自查，写 `review.md`、`debt.md`、`summary.md`。
- [ ] 6.5 合 origin/main，推分支跑 CI，本机 `pwsh tools/ci/test.ps1 -Local`，两半在同一个提交上通过；归档、合回。
