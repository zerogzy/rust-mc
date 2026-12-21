# create:lectern_controller

- 方块：create:lectern_controller
- 渲染器：`com.simibubi.create.content.redstone.link.controller.LecternControllerRenderer`（源码 `com/simibubi/create/content/redstone/link/controller/LecternControllerRenderer.java`）
- 状态：**默认数据就画**

## 标准答案
- `参考数据\ber\lectern_controller.json`：16 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 112 个全部拟合通过，other 顶点 448，没方块实体的状态 / 出错 0

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
| 零件 | 出现帧数 | UV 滚动 | 换贴图 |
|---|---|---|---|
| `create:item/linked_controller/button` | 112 | 是 |  |

## 不走零件的部分（物品、流体、文字等，按贴图名）
- create:item/linked_controller（16 段）
- create:block/redstone_antenna（16 段）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(LecternControllerBlockEntity be, float partialTicks, PoseStack ms,
  		MultiBufferSource buffer, int light, int overlay) {

		ItemStack stack = AllItems.LINKED_CONTROLLER.asStack();
		ItemDisplayContext transformType = ItemDisplayContext.NONE;
		CustomRenderedItemModel mainModel = (CustomRenderedItemModel) Minecraft.getInstance()
			.getItemRenderer()
			.getModel(stack, be.getLevel(), null, 0);
		PartialItemModelRenderer renderer = PartialItemModelRenderer.of(stack, transformType, ms, buffer, overlay);
		boolean active = be.hasUser();
		boolean renderDepression = be.isUsedBy(Minecraft.getInstance().player);

		Direction facing = be.getBlockState().getValue(LecternControllerBlock.FACING);
		var msr = TransformStack.of(ms);

		ms.pushPose();
		msr.translate(0.5, 1.45, 0.5);
		msr.rotateYDegrees(AngleHelper.horizontalAngle(facing) - 90);
		msr.translate(0.28, 0, 0);
		msr.rotateZDegrees(-22.0f);
		LinkedControllerItemRenderer.renderInLectern(stack, mainModel, renderer, transformType, ms, light, active, renderDepression);
		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
