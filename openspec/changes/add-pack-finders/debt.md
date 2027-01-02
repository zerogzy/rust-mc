# add-pack-finders 欠下的

每条写现在是什么样、以后要做什么。归档后并进 `docs/待办.md`。

## 1. 启动时的表改成每个世界一份（原版对齐）

规划会话定，2027-01-02：这次只让一直启用的数据包进这些表，能停用的写警告；改成每个世界一份以后作为原版对齐的一项做。

- 现在：下面这些一个进程只建一次，建完冻住，全部世界共用。世界 `datapacks` 目录里的包、模组加的能停用的包都进不去，`datapack enable`、`disable` 和 `/reload` 对它们不起作用。
  - 方块、物品、兴趣点、群系、实体类型标签；
  - 配方；
  - 方块和实体的战利品表、战利品修改器；
  - 群系修改器和生成名单；
  - 地物、放置地物。
- 26.3：每次打开世界都按这个世界启用的包重读（`WorldLoader.load`）。标签走 `TagLoader.loadTagsForExistingRegistries`，地物这些走 `RegistryDataLoader.WORLD_REGISTRIES`，配方和战利品表走 `RELOADABLE_REGISTRIES`。`/reload`（`MinecraftServer.reloadResources`）再换标签和 `RELOADABLE_REGISTRIES`，`WORLD_REGISTRIES` 要重开世界。
- 以后：读法换成按世界，`modjar::Data` 的三层换成这个世界的名单，连同联机同步。配方那部分先看 `world-recipes` 做到哪。
- 一起改的：模组加的数据包坏了，现在客户端启动就失败（design.md D9「和 NeoForge 不一样的」第 1 条）。表按世界读以后，挪到新建、打开世界时报。

## 2. 资源包里的声音、字体、图集、着色器

规划会话定，2027-01-02：这次不做。

- 现在：所有资源包里的 `sounds.json` 和声音文件、`font/`、`atlases/`、`shaders/`、`post_effect/` 都不读，只用官方的，声音另外读模组 jar 的（`resource-packs`「叠放的先后」、design.md「读取路径」）。模组加的资源包也一样。
- 以后：文件夹里的包和模组加的包一起做，不只给其中一种做。

## 3. 包里写错的注册表文件

查坏包怎么失败时发现的，原来就有的差别，不是这次引入的，和包是谁加的无关。

- 现在：数据包里写错的配方、战利品表、进度、附魔、结构等，引擎写警告、跳过那一个文件。写错的维度，打不开世界。
- 26.3：这些都是注册表（`RegistryDataLoader` 的 `WORLD_REGISTRIES`、`DIMENSION_REGISTRIES`、`RELOADABLE_REGISTRIES`），有一个读不出来就整个失败：打不开世界，`/reload` 报 `commands.reload.failure`、留着原来的。玩家放的包也一样。只有标签和函数是跳过那一个。
- 以后：先定要不要照 26.3 整个失败，还没有人定过。玩家的包现在坏一个文件还能玩，改了就打不开世界。
