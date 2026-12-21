# create:nixie_tube

- 方块：create:nixie_tube, create:white_nixie_tube, create:magenta_nixie_tube, create:light_blue_nixie_tube, create:yellow_nixie_tube, create:lime_nixie_tube, create:pink_nixie_tube, create:gray_nixie_tube, create:light_gray_nixie_tube, create:cyan_nixie_tube, create:purple_nixie_tube, create:blue_nixie_tube, create:brown_nixie_tube, create:green_nixie_tube, create:red_nixie_tube, create:black_nixie_tube
- 渲染器：`com.simibubi.create.content.redstone.nixieTube.NixieTubeRenderer`（源码 `com/simibubi/create/content/redstone/nixieTube/NixieTubeRenderer.java`）
- 状态：**要数据才画**

## 标准答案
- `参考数据\ber\nixie_tube.json`：128 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 0 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- `参考数据\scenario\nixie_redstone.json`：真实运转逐刻录制

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
（默认数据下没画零件）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(NixieTubeBlockEntity be, float partialTicks, PoseStack ms, MultiBufferSource buffer,
		int light, int overlay) {
		ms.pushPose();
		BlockState blockState = be.getBlockState();
		DoubleAttachFace face = blockState.getValue(NixieTubeBlock.FACE);
		float yRot = AngleHelper.horizontalAngle(blockState.getValue(NixieTubeBlock.FACING)) - 90
			+ (face == DoubleAttachFace.WALL_REVERSED ? 180 : 0);
		float xRot = face == DoubleAttachFace.WALL ? -90 : face == DoubleAttachFace.WALL_REVERSED ? 90 : 0;

		var msr = TransformStack.of(ms);
		msr.center()
			.rotateYDegrees(yRot)
			.rotateZDegrees(xRot)
			.uncenter();

		if (be.signalState != null || be.computerSignal != null) {
			renderAsSignal(be, partialTicks, ms, buffer, light, overlay);
			ms.popPose();
			return;
		}

		msr.center();

		float height = face == DoubleAttachFace.CEILING ? 5 : 3;
		float scale = 1 / 20f;

		Couple<String> s = be.getDisplayedStrings();
		DyeColor color = NixieTubeBlock.colorOf(be.getBlockState());
		RandomSource random = be.getLevel().getRandom();

		ms.pushPose();
		ms.translate(-4 / 16f, 0, 0);
		ms.scale(scale, -scale, scale);
		drawTube(ms, buffer, s.getFirst(), height, color, random);
		ms.popPose();

		ms.pushPose();
		ms.translate(4 / 16f, 0, 0);
		ms.scale(scale, -scale, scale);
		drawTube(ms, buffer, s.getSecond(), height, color, random);
		ms.popPose();

		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
