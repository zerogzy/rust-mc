# create:table_cloth

- 方块：create:white_table_cloth, create:orange_table_cloth, create:magenta_table_cloth, create:light_blue_table_cloth, create:yellow_table_cloth, create:lime_table_cloth, create:pink_table_cloth, create:gray_table_cloth, create:light_gray_table_cloth, create:cyan_table_cloth, create:purple_table_cloth, create:blue_table_cloth, create:brown_table_cloth, create:green_table_cloth, create:red_table_cloth, create:black_table_cloth, create:andesite_table_cloth, create:brass_table_cloth, create:copper_table_cloth
- 渲染器：`com.simibubi.create.content.logistics.tableCloth.TableClothRenderer`（源码 `com/simibubi/create/content/logistics/tableCloth/TableClothRenderer.java`）
- 状态：**要数据才画**

## 标准答案
- `参考数据\ber\table_cloth.json`：38 帧（状态 × 转速 {0, 32, -96} × 时刻 {(0,0), (13,0.5)}），零件 0 个全部拟合通过，other 顶点 0，没方块实体的状态 / 出错 0
- **还没有场景录制**（默认数据下不画，要物品/流体/文字/结构才画）

## 用到的零件（名字 = 缓存键；`create:block/...` 是零件模型，已烘进 create.bin，模型名 create/block/...）
（默认数据下没画零件）

## 原版渲染代码（照抄，名字也照抄）
```java
	@Override
	protected void renderSafe(TableClothBlockEntity blockEntity, float partialTicks, PoseStack ms,
		MultiBufferSource buffer, int light, int overlay) {
		super.renderSafe(blockEntity, partialTicks, ms, buffer, light, overlay);
		List<ItemStack> stacks = blockEntity.getItemsForRender();
		float rotationInRadians = Mth.DEG_TO_RAD * (180 - blockEntity.facing.toYRot());

		if (blockEntity.isShop()) {
			CachedBuffers
				.partial(blockEntity.sideOccluded ? AllPartialModels.TABLE_CLOTH_PRICE_TOP
					: AllPartialModels.TABLE_CLOTH_PRICE_SIDE, blockEntity.getBlockState())
				.rotateCentered(rotationInRadians, Direction.UP)
				.light(light)
				.overlay(overlay)
				.renderInto(ms, buffer.getBuffer(RenderType.cutout()));
		}

		ms.pushPose();
		TransformStack.of(ms)
			.rotateCentered(rotationInRadians, Direction.UP);
		for (int i = 0; i < stacks.size(); i++) {
			ItemStack entry = stacks.get(i);
			ms.pushPose();
			ms.translate(0.5f, 3 / 16f, 0.5f);

			if (stacks.size() > 1) {
				ms.mulPose(Axis.YP.rotationDegrees(i * (360f / stacks.size()) + 45f));
				ms.translate(0, i % 2 == 0 ? -0.005 : 0, 5 / 16f);
				ms.mulPose(Axis.YP.rotationDegrees(-i * (360f / stacks.size()) - 45f));
			}

			BakedModel bakedModel = Minecraft.getInstance()
				.getItemRenderer()
				.getModel(entry, null, null, 0);
			boolean blockItem = bakedModel.isGui3d();
			if (!blockItem)
				TransformStack.of(ms)
					.rotate(-rotationInRadians + Mth.PI, Direction.UP);

			DepotRenderer.renderItem(ms, buffer, light, OverlayTexture.NO_OVERLAY, entry, 0,
				null, Vec3.atCenterOf(blockEntity.getBlockPos()), true);
			ms.popPose();
		}

		ms.popPose();
	}
```

## 接入时要勾的
- [ ] 零件、顺序、矩阵和参考帧一致（比对工具按零件比，容差 1e-4 格）
- [ ] 贴图滚动 / 换图一致
- [ ] 转速、时间、partialTick 的来源照 AnimationTickHolder
- [ ] 引擎坑清单（research\引擎坑清单.md）第 9–16 条
