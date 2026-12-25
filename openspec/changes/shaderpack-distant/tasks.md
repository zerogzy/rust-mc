# 任务

编译一律 `-j 4`，开 cargo 前看已提交内存（90% 以上等）；同一时间只跑一个 cargo。每组做完跑该 crate 的单项测试再提交。

## 1. 翻译和规划

- [x] 1.1 `dh*` 的取值照 Iris 改准，近平面在有空缺时取 1（D5）。测试：`cargo test -p shaderpack --lib`，「远平面」
- [x] 1.2 远景的取数分支、材质编号位、水的区分（D2、D4）。测试：`scenario_shaderpack_distant`，两个试点包的 `dh_*` 都编得过
- [x] 1.3 片元里逐像素分圈（D3）
- [x] 1.4 规划加远景：没有 `dh_terrain`、阴影开关、`DISTANT_HORIZONS`。测试：`scenario_shaderpack_distant` 对应场景

## 2. 画远景

- [x] 2.1 剔除把远景分成单独一份；遮挡用包的深度（D1、D8）
- [x] 2.2 远景的深度图、投影、绘制，`dhDepthTex*` 的绑定（D5）
- [x] 2.3 客户端：材质 → `dhMaterialId`、远景距离、开关变了重编。测试：client `scenario_shaderpack_choose`「远景的材质编号」
- [x] 2.4 阴影里的远景（D6）
- [x] 2.5 测试包加 `dh_terrain`、`dh_water`，像素断言「远景是包画的」「远处的水」「用深度还原位置」「没有缝」

## 3. 计算着色器

- [ ] 3.1 翻译（D7）。测试：`scenario_shaderpack_distant`、试点包的 `deferred4`、`deferred8`
- [ ] 3.2 规划：先后、组数、读哪张
- [ ] 3.3 建管线、绑定、派发；测试包加一个计算着色器和像素断言

## 4. 四个包

- [ ] 4.1 视图 `shaderpack:<包>:far`，四个包各一张，逐张看
- [ ] 4.2 Complementary、BSL 各拍白天、夜里、水边、室内；通病修掉，只是没做的功能记 `debt.md`

## 5. 收尾

- [ ] 5.1 自查写 `review.md`、`debt.md`；每个场景对上测试
- [ ] 5.2 没选包的 16 个视图和 main 逐张比
- [ ] 5.3 性能数字写 `bench.md`
- [ ] 5.4 合最新的 main，全量测试两半（CI、本机 `tools/ci/test.ps1 -Local`）
- [ ] 5.5 归档、合回、收尾说明
