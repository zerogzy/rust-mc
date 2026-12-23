# Spec Delta

## MODIFIED Requirements

### Requirement: 方块状态和模型的写法

方块状态文件 SHALL 支持 `variants` 和 `multipart` 两种写法，以及变体上的 `x`、`y` 旋转和 `uvlock`；模型元素 SHALL 支持 26.3 的旋转（含 ±22.5°、±45°）。

模型的每个面画在哪一层 SHALL 一个面一个面地定，照 26.3 `FaceBakery.computeMaterialTransparency` 和 `ChunkSectionLayer.byTransparency`：看这个面的 uv 盖住的那块贴图区域（动画贴图每一帧都看），里面有半透明像素（透明度不是 0 也不是 255）的进半透明层，否则有全透明像素（透明度 0）的进镂空层，否则进实心层；贴图引用写了 `force_translucent` 的面直接进半透明层。模型里的 `render_type` SHALL NOT 影响分层（NeoForge 26.3 没有读它的代码），写了也不报错。

#### Scenario: 半透明的模型画在半透明层

- **WHEN** 测试模组的模型 `rmc_test_a:block/glass` 没写 `render_type`，六个面用的贴图每个像素的透明度都是 128
- **THEN** 烘焙出来的六个面都在半透明层

#### Scenario: 写了 render_type 也按贴图分层

- **WHEN** 测试模组的模型 `rmc_test_a:block/opaque` 写着 `"render_type": "minecraft:translucent"`，六个面用的贴图每个像素的透明度都是 255
- **THEN** 烘焙出来的六个面都在实心层，不在镂空层，也不在半透明层；日志里没有关于 `render_type` 的警告

#### Scenario: 一个模型里的面各算各的

- **WHEN** 测试模组的一张 16×16 贴图：左半（x 0～7）透明度 255，右上四分之一（x 8～15，y 0～7）透明度 0，右下四分之一（x 8～15，y 8～15）透明度 128；一个模型的四个面都用这张贴图，uv 分别是 `[0,0,8,16]`、`[8,0,16,8]`、`[8,8,16,16]`、`[0,0,16,16]`
- **THEN** 四个面依次在实心层、镂空层、半透明层、半透明层

#### Scenario: force_translucent

- **WHEN** 测试模组的模型里，贴图引用写成 `{"sprite": "rmc_test_a:block/solid", "force_translucent": true}`，这张贴图每个像素的透明度都是 255
- **THEN** 用这个贴图引用的面在半透明层

#### Scenario: 变体旋转

- **WHEN** 烘焙 `mcwwindows:oak_window[facing=north,part=bottom]`（方块状态文件里这个变体是 `oak_top` 加 `x: 180`）
- **THEN** 烘焙结果和把 `oak_top` 绕 x 轴转 180° 的结果一样
