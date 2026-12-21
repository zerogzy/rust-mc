# create:package_postbox

- 方块：create:white_postbox, create:orange_postbox, create:magenta_postbox, create:light_blue_postbox, create:yellow_postbox, create:lime_postbox, create:pink_postbox, create:gray_postbox, create:light_gray_postbox, create:cyan_postbox, create:purple_postbox, create:blue_postbox, create:brown_postbox, create:green_postbox, create:red_postbox, create:black_postbox
- 渲染器：`com.simibubi.create.content.logistics.packagePort.postbox.PostboxRenderer`（源码 `com/simibubi/create/content/logistics/packagePort/postbox/PostboxRenderer.java`）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\package_postbox.json`：256 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 256 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:block/package_postbox/flag` | 256 |  |  |

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(PostboxBlockEntity blockEntity, float partialTicks, PoseStack ms,
		MultiBufferSource buffer, int light, int overlay) {

		if (blockEntity.addressFilter != null && !blockEntity.addressFilter.isBlank()) {
            renderNameplateOnHover(blockEntity, Component.literal(blockEntity.addressFilter), 1, ms, buffer, light);
        }

		SuperByteBuffer sbb = CachedBuffers.partial(AllPartialModels.POSTBOX_FLAG, blockEntity.getBlockState());

		sbb.light(light)
			.overlay(overlay)
			.rotateCentered(Mth.DEG_TO_RAD * (180 - blockEntity.getBlockState()
				.getValue(PostboxBlock.FACING)
				.toYRot()), Axis.YP);

		transformFlag(sbb, blockEntity, partialTicks);

		sbb.renderInto(ms, buffer.getBuffer(RenderType.cutout()));
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
