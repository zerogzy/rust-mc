# 自查记录

## 场景和测试

| 需求 / 场景 | 测试 |
|---|---|
| shaderpack-loader / 自定义图像和 SSBO 的声明 | `shaderpack` `images_and_buffers_are_read` |
| shaderpack-loader / 还不支持的标出来 | `unsupported_features_are_listed` |
| shaderpack-glsl / 顶点着色器写图像 | `a_vertex_shader_writes_a_custom_image` |
| shaderpack-glsl / 原子操作 | `image_atomics_need_the_right_format`，有官方 shaderc 的一半 `atomics_run_once`（本机） |
| shaderpack-glsl / std430 的块、没声明的 | `std430_blocks_keep_their_layout`、`undeclared_images_and_buffers_are_errors` |
| shaderpack-glsl / 不支持的功能 | `unsupported_features_are_named_per_program` |
| shaderpack-distant / 有一个编不过 | `a_broken_compute_rejects_the_pack`、`unsupported_compute_only_pass_rejects_the_pack` |
| shaderpack-distant / 体素图、留到下一帧 | 视图 `shaderpack:image`、`shaderpack:image:empty` |

`unsupported_compute_only_pass_is_skipped_with_a_note` 断言的"跳过"就是这次照 Iris 反过来的行为，换成上面那条"整个包不用"的。

## 测试查出来的

- SSBO 的块带实例名时，naga 先把整个块读出来，里面有不定长数组就编不过。改成不带实例名。
- `atomic_uint` 原来报"不认识的类型"（算包写错了），改成标不支持。

## 变异检查

- 计算着色器翻不过时跳过不报：`unsupported_compute_only_pass_rejects_the_pack` 失败。

## 视图

- `shaderpack:image`、`shaderpack:image:empty`：退出码 0（像素断言过）。有灯时体素图那一条是橙色，没灯时是黑的，其余三条颜色不变。
- BSL v10.1.10 夜里的石屋，关和开 `MULTICOLORED_BLOCKLIGHT` 各截一张：打开以后海晶灯把附近的墙和地板照成青色，灯笼那边仍是暖色；关着时全是一种暖色。
