# 任务

## 1. 读指令

- [ ] 1.1 `image.*`、`bufferObject.*` 读成数据，特性表按显卡给；场景「自定义图像和 SSBO 的声明」

## 2. 翻译

- [ ] 2.1 图像：维数、四种阶段、原子操作、和采样器一起编号
- [ ] 2.2 SSBO：std430 块、没写长度的数组
- [ ] 2.3 场景测试 `cargo test -p shaderpack --test scenario`；原子操作要官方 shaderc，测试 `atomics_run_once` 在本机清单里的 `jar_shaderpack_pilots`。BSL、Complementary 的 zip 不在 `reference/`，翻不翻得过在 4.1 的视图里看

## 3. 画

- [ ] 3.1 建图像和缓冲、每帧清、跟着窗口变、绑定；显卡特性
- [ ] 3.2 计算着色器编不过整个包不用
- [ ] 3.3 测试包「图像包」：阴影的顶点着色器写体素图，`shadowcomp` 扩散，视图 `shaderpack:image`、`shaderpack:image:empty` 断言颜色

## 4. 收尾

- [ ] 4.1 变异检查 1 处；视图：测试包，和 BSL 打开彩色方块光的夜里的灯
- [ ] 4.2 自查写 `review.md`、`debt.md`，归档
