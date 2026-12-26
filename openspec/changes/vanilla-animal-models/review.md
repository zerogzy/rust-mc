# 自查：vanilla-animal-models

- 七种动物的成体和幼体逐个对着原版 26.3 的 `createBodyLayer` 核过高度，坐姿的最低点按 `setSittingPose` 手算（狼 -1.055 像素、狐狸 -2.27 像素，原版就低过地面一点），画出来的数一致。
- 第一次跑测试败了两条，都是预期写错，代码没改：小牛的角顶在 16 像素（写成了 11）；狼坐下时头不动，不能拿高度判断坐没坐。规格里小牛的数一起改了。
- 接口提交单独能编：`modapi`、`modmobs` 的改动不依赖后面的动物模型。
- 模组登记的渲染器盖过原版的，测试 `mod_models_come_back` 守着；换资源包时换动物贴图由 `jar_pack_replaces_texture` 和 `packs:swap` 视图守着。

## 截图

