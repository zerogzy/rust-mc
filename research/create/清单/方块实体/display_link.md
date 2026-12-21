# create:display_link

- 方块：create:display_link
- 渲染器：`com.simibubi.create.content.redstone.displayLink.LinkBulbRenderer`（源码 `com/simibubi/create/content/redstone/displayLink/LinkBulbRenderer.java`）
- 状态：**要数据才画**

## 标准答案
- `参考数据\ber\display_link.json`：12 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 0 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- **还没有场景录制**（默认数据下不画，要物品/流体/文字/结构才画）

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
（默认数据下没画零件）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(LinkWithBulbBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		float glow = be.getGlow(partialTicks);
		if (glow < .125f)
			return;

		glow = (float) (1 - (2 * Math.pow(glow - .75f, 2)));
		glow = Mth.clamp(glow, -1, 1);

		int color = (int) (200 * glow);

		BlockState blockState = be.getBlockState();
		var msr = TransformStack.of(ms);

		Direction face = be.getBulbFacing(blockState);

		ms.pushPose();

		msr.center()
			.rotateYDegrees(AngleHelper.horizontalAngle(face) + 180)
			.rotateXDegrees(-AngleHelper.verticalAngle(face) - 90)
			.uncenter();

		CachedBuffers.partial(AllPartialModels.DISPLAY_LINK_TUBE, blockState)
			.translate(be.getBulbOffset(blockState))
			.light(LightTexture.FULL_BRIGHT)
			.renderInto(ms, buffer.getBuffer(RenderType.translucent()));

		CachedBuffers.partial(AllPartialModels.DISPLAY_LINK_GLOW, blockState)
			.translate(be.getBulbOffset(blockState))
			.light(LightTexture.FULL_BRIGHT)
			.color(color, color, color, 255)
			.disableDiffuse()
			.renderInto(ms, buffer.getBuffer(RenderTypes.additive()));

		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
