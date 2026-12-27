# 设计：earth-ores

## D1 `BandOres`

`world::worldgen::bands` 里一个两个方法的接口：`rows_of(原版放置名)` 说这个名字对应自己的哪几种矿（按位），`fill` 往一列的几个区段里放。`BandFeatures::new` 的第一个参数就是它，经 `modapi::generator` 给模组。

规则表（`Table`）原来直接记"去掉了哪几行"，要先认得那张矿表。现在只记去掉的原版放置名；建世界时 `Rules::by_band` 拿 `rows_of` 换成按位的。存档里记的地物名单 `!minecraft:ore_…` 写法不变，只记真有对应的，和原来一样。

## D2 找不到的放置地物的警告

`remove_features` 写了谁都没有的名字时会警告。规则表建的时候还不知道是哪个生成器，所以 `minecraft:ore_` 开头的一律当作认得，别的照旧警告。
