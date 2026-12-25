"""生成 world 的结构测试数据包（openspec 变更 terrain-structures，tasks.md 3.3）：自己写的小模板，不含原版内容。

用法：python make_world_pack.py <输出目录>（crates/world/tests/data/structures-pack）

- 输出逐字节固定，可以重跑。
- 只动输出目录下的三样：`data/`（整个删掉重写）、`pack.mcmeta`、`说明.md`（都是覆盖）。别的文件不碰。
- 写 NBT 的办法和 `make_pack.py` 是同一份（从它 import）。
- `说明.md` 里的数字都是从这里的数据算出来的，改了模板重跑就跟着变。
"""
import json
import os
import shutil
import sys

sys.dont_write_bytecode = True  # 不在 tools/ 里留 __pycache__
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from make_pack import B, F, Template  # noqa: E402

NS = "ws"
PACK_FORMAT = 121  # 26.3 SharedConstants.DATA_PACK_FORMAT_MAJOR

# crates/levelgen/src/overworld_biomes.rs（照抄 26.3 OverworldBiomeBuilder）里出现的全部群系
OVERWORLD_BIOMES = """badlands bamboo_jungle beach birch_forest cherry_grove cold_ocean dappled_forest dark_forest deep_cold_ocean deep_dark
deep_frozen_ocean deep_lukewarm_ocean deep_ocean desert dripstone_caves eroded_badlands flower_forest forest frozen_ocean frozen_peaks
frozen_river grove ice_spikes jagged_peaks jungle lukewarm_ocean lush_caves mangrove_swamp meadow mushroom_fields ocean
old_growth_birch_forest old_growth_pine_taiga old_growth_spruce_taiga pale_garden plains river savanna savanna_plateau snowy_beach
snowy_plains snowy_slopes snowy_taiga sparse_jungle stony_peaks stony_shore sulfur_caves sunflower_plains swamp taiga warm_ocean
windswept_forest windswept_gravelly_hills windswept_hills windswept_savanna wooded_badlands""".split()

# 原版 26.3 有（crates/structure/src/blocks.txt）、引擎的方块表（crates/world/data/blocks.bin）里没有的三种，都在
# docs/总纲/内容取舍.md「下界」那一项里
MISSING = ["minecraft:netherrack", "minecraft:glowstone", "minecraft:quartz_block"]

PLANKS = "minecraft:oak_planks"
COBBLE = "minecraft:cobblestone"
GLASS = "minecraft:glass"
LOG = "minecraft:oak_log[axis=y]"
BRICKS = "minecraft:stone_bricks"
SLAB = "minecraft:oak_slab[type=bottom,waterlogged=false]"
CHEST = "minecraft:chest[facing=south,type=single,waterlogged=false]"
AIR = "minecraft:air"


def jigsaw(t, x, y, z, orientation, name, target, pool, final):
    """拼图方块；字段照 make_pack.py 的写法（name、target、pool、final_state、joint）。"""
    nbt = {"id": "minecraft:jigsaw", "name": name, "target": target, "pool": pool, "final_state": final, "joint": "aligned"}
    t.set(x, y, z, f"minecraft:jigsaw[orientation={orientation}]", nbt)


def templates():
    t = {}

    # 带屋顶的小屋：木地板、圆石墙（四角是原木，三面各一块玻璃窗）、半砖屋顶，里面是空气
    r = t["hut"] = Template(7, 5, 7)
    r.box(0, 0, 0, 6, 0, 6, PLANKS)
    for y in (1, 2, 3):
        for x in range(7):
            for z in range(7):
                if x in (0, 6) or z in (0, 6):
                    r.set(x, y, z, LOG if x in (0, 6) and z in (0, 6) else COBBLE)
                else:
                    r.set(x, y, z, AIR)
    for x, y, z in ((3, 2, 0), (3, 2, 6), (0, 2, 3)):
        r.set(x, y, z, GLASS)
    r.box(0, 4, 0, 6, 4, 6, SLAB)
    jigsaw(r, 6, 1, 3, "east_up", "ws:hut_door", "ws:annex_door", "ws:hut/annex", COBBLE)
    r.set(1, 1, 1, CHEST, {"id": "minecraft:chest", "Items": [{"Slot": B(0), "id": "minecraft:bread", "count": 3}]})
    r.entities.append({"pos": [3.5, 1.0, 3.5], "blockPos": [3, 1, 3], "nbt": {"id": "minecraft:cat", "Health": F(10.0)}})
    r.entities.append({"pos": [4.5, 1.0, 2.5], "blockPos": [4, 1, 2], "nbt": {"id": "minecraft:villager", "Health": F(20.0)}})

    # 小间：石砖地板、木板墙、玻璃顶；接在小屋东墙外面
    r = t["annex"] = Template(5, 4, 5)
    r.box(0, 0, 0, 4, 0, 4, BRICKS)
    for y in (1, 2):
        for x in range(5):
            for z in range(5):
                r.set(x, y, z, PLANKS if x in (0, 4) or z in (0, 4) else AIR)
    r.box(0, 3, 0, 4, 3, 4, GLASS)
    jigsaw(r, 0, 1, 2, "west_up", "ws:annex_door", "ws:hut_door", "minecraft:empty", PLANKS)

    # 平台：一片一定跨区块；四根两格高的柱子。平台上面别的格子模板里没有（不是空气），放的时候不动
    r = t["wide"] = Template(20, 3, 20)
    r.box(0, 0, 0, 19, 0, 19, BRICKS)
    for x in (5, 14):
        for z in (5, 14):
            r.box(x, 1, z, x, 2, z, LOG)

    # 带引擎没有的方块的小台子
    r = t["odd"] = Template(5, 3, 5)
    r.box(0, 0, 0, 4, 0, 4, COBBLE)
    for x in (0, 4):
        for z in (0, 4):
            r.set(x, 1, z, MISSING[0])
    for z in (1, 3):
        r.set(2, 1, z, MISSING[1])
    for x in (1, 2, 3):
        r.set(x, 1, 2, MISSING[2])
    r.set(2, 2, 2, PLANKS)
    return t


def pool(location):
    element = {"element_type": "minecraft:single_pool_element", "location": f"{NS}:{location}", "processors": "minecraft:empty", "projection": "rigid"}
    # 后备池、处理器列表都是官方 jar 里的 minecraft:empty，这个包里不带
    return {"fallback": "minecraft:empty", "elements": [{"element": element, "weight": 1}]}


POOLS = {"hut": "hut", "hut/annex": "annex", "wide": "wide", "odd": "odd"}

# 结构：名字 → (起始池, terrain_adaptation, 群系)
STRUCTURES = {
    "thin": ("hut", "beard_thin", "#ws:anywhere"),
    "box": ("hut", "beard_box", "#ws:anywhere"),
    "bury": ("hut", "bury", "#ws:anywhere"),
    "capsule": ("hut", "encapsulate", "#ws:anywhere"),
    "plain": ("wide", "none", "#ws:anywhere"),
    "odd": ("odd", "none", "#ws:anywhere"),
    "desert_only": ("hut", "none", ["minecraft:desert"]),
    "twice": ("hut", "none", "#ws:anywhere"),
    "mix_a": ("hut", "none", "#ws:anywhere"),
    "mix_b": ("wide", "none", "#ws:anywhere"),
}
SIZE = 3
MAX_DISTANCE = 80


def structure(start, adaptation, biomes):
    return {
        "type": "minecraft:jigsaw",
        "biomes": biomes,
        "spawn_overrides": {},
        "step": "surface_structures",
        "terrain_adaptation": adaptation,
        "start_pool": f"{NS}:{start}",
        "size": SIZE,
        "start_height": {"absolute": 0},
        "project_start_to_heightmap": "WORLD_SURFACE_WG",
        "use_expansion_hack": False,
        "max_distance_from_center": MAX_DISTANCE,
    }


# 结构集：名字 → ([(结构, 权重)], spacing, separation, 盐)
SETS = {
    "thin": ([("thin", 1)], 24, 12, 1001),
    "box": ([("box", 1)], 24, 12, 1002),
    "bury": ([("bury", 1)], 24, 12, 1003),
    "capsule": ([("capsule", 1)], 24, 12, 1004),
    "plain": ([("plain", 1)], 24, 12, 1005),
    "odd": ([("odd", 1)], 24, 12, 1006),
    "twice_a": ([("twice", 1)], 24, 12, 1007),
    "twice_b": ([("twice", 1)], 24, 12, 1007),
    "mixed": ([("mix_a", 3), ("mix_b", 1)], 24, 12, 1008),
    "desert_only": ([("desert_only", 1)], 6, 3, 1009),
    "broken": ([("broken", 1)], 24, 12, 1010),
}

# 故意写坏的结构：不是合法的 JSON（缺右括号）
BROKEN = '{\n "type": "minecraft:jigsaw",\n "biomes": "#ws:anywhere",\n "step": \n'

TAGS = {
    "worldgen/biome/anywhere": [f"minecraft:{b}" for b in OVERWORLD_BIOMES],
    "worldgen/structure/houses": ["ws:thin", "ws:box"],
}


def structure_set(members, spacing, separation, salt):
    return {
        "structures": [{"structure": f"{NS}:{s}", "weight": w} for s, w in members],
        "placement": {"type": "minecraft:random_spread", "spacing": spacing, "separation": separation, "salt": salt, "spread_type": "linear"},
    }


def registry_order(names):
    """crates/structure/src/registry.rs 的 registry_order：先比文件路径（带 .json），再比命名空间；这里命名空间都一样。"""
    return sorted(names, key=lambda n: (n + ".json").encode())


def describe(tpls):
    """说明.md 的全文。"""
    o = []
    w = o.append
    w("# world 的结构测试数据包\n")
    w("openspec 变更 terrain-structures 的测试数据（tasks.md 3.3）。内容全部自己写，不含原版内容。命名空间 `ws`，目录式数据包（带 `pack.mcmeta`，可以整个复制进世界的 `datapacks/`）。\n")
    w("**这份说明、`pack.mcmeta` 和 `data/` 都是 `tools/结构导出/make_world_pack.py` 生成的，不要手改**；数字是从脚本里的数据算出来的。重新生成（在仓库根目录）：\n")
    w("```\npython tools/结构导出/make_world_pack.py crates/world/tests/data/structures-pack\n```\n")
    w("输出逐字节固定，重跑以后 `git status` 应当是干净的。\n")

    w("## 用的时候要知道的\n")
    w("- 这个包**不带** `minecraft:empty` 模板池和 `minecraft:empty` 处理器列表，四个模板池的 `fallback`、`processors` 和拼图方块的 `pool` 引用的是官方 jar 里的。所以要和官方 jar 一起读（`world` 里官方 jar 排第 0 个包、这个包排后面）；单独读这个包时四个池都会因为后备池不存在被跳过，结构也跟着没有。规格「数据包引用的官方模板池 `minecraft:empty` 读得到」查的就是这个。")
    w("- 包里固定有一个写坏的文件（`ws:broken`），所以读这个包**总有**两条警告，见「故意写坏的」。")
    w("- 片的旋转是随机的（四种）；下面模板里的坐标都是模板自己的（没转的）坐标，x、y、z 从 0 起。")
    w("- 结构都是 `start_height` 绝对 0 加 `project_start_to_heightmap: WORLD_SURFACE_WG`：起始片 y=0 那一层落在中心那一列「第一个空的高度 − 1」，也就是盖掉地面最上面那一层。\n")

    w("## 模板\n")
    for name, t in tpls.items():
        sx, sy, sz = t.size
        counts = {}
        for state, _ in t.blocks.values():
            counts[state] = counts.get(state, 0) + 1
        total = len(t.blocks)
        air = counts.get(AIR, 0)
        jig = [(p, s, n) for p, (s, n) in t.blocks.items() if s.startswith("minecraft:jigsaw")]
        data = [(p, s, n) for p, (s, n) in t.blocks.items() if n is not None and not s.startswith("minecraft:jigsaw")]
        w(f"### `ws:{name}`（{sx}×{sy}×{sz}）\n")
        w(f"模板里存了 {total} 格（整个盒子是 {sx * sy * sz} 格），其中空气 {air} 格、拼图方块 {len(jig)} 格。\n")
        w("| 方块状态 | 格数 |\n|---|---|")
        for state in sorted(counts, key=lambda s: (-counts[s], s)):
            w(f"| `{state}` | {counts[state]} |")
        w("")
        # 放下去以后：拼图方块换成 final_state
        placed = dict(counts)
        for _, s, n in jig:
            placed[s] -= 1
            placed[n["final_state"]] = placed.get(n["final_state"], 0) + 1
        placed = {s: c for s, c in placed.items() if c}
        missing = sum(c for s, c in placed.items() if s in MISSING)
        solid = total - air - missing
        if jig:
            w("放下去以后（拼图方块换成 `final_state`）：" + "、".join(f"`{s}` {placed[s]}" for s in sorted(placed, key=lambda s: (-placed[s], s))) + "。\n")
        w(f"整片放下去写 {total - missing} 格（含空气 {air} 格），不是空气的 {solid} 格" + (f"；另有 {missing} 格是引擎没有的方块，不写。\n" if missing else "。\n"))
        for (x, y, z), s, n in jig:
            w(f"- 拼图方块在 ({x}, {y}, {z})，`{s}`：`name` `{n['name']}`、`target` `{n['target']}`、`pool` `{n['pool']}`、`final_state` `{n['final_state']}`、`joint` `{n['joint']}`。")
        for (x, y, z), s, n in data:
            w(f"- 方块实体在 ({x}, {y}, {z})，`{s}`，数据 `{json.dumps(n, ensure_ascii=False)}`（引擎只放方块，不带数据）。")
        for e in t.entities:
            w(f"- 实体 `{e['nbt']['id']}`：`pos` {e['pos']}，`blockPos` {e['blockPos']}。")
        if name == "hut":
            w("- 形状：y=0 整层木板；y=1～3 四周一圈墙（四个角是原木，其余圆石），里面 5×3×5 是空气（箱子占掉一格）；玻璃在 (3, 2, 0)、(3, 2, 6)、(0, 2, 3)；y=4 整层半砖。没有门。")
        if name == "annex":
            w("- 形状：y=0 整层石砖；y=1～2 四周一圈木板墙，里面 3×2×3 是空气；y=3 整层玻璃。")
            w("- 和 `ws:hut` 对接：小屋的拼图方块朝东（`east_up`），小间的朝西（`west_up`）、紧贴在它东边一格。没转的时候小间占小屋坐标系里 x 7～11、y 0～3、z 1～5，和小屋的盒子（x 0～6）不相交。所以用 hut 当起始池的结构都是**两片**：第 0 片 hut、第 1 片 annex，hut 那一片有一个接口（junction）。")
        if name == "wide":
            w("- 形状：y=0 整层石砖；柱子（y=1～2）在 (5, 5)、(5, 14)、(14, 5)、(14, 14)。平台上面别的格子模板里没存，放的时候不动。边长 20，不管起点在哪、怎么转都跨区块。没有拼图方块，只有一片。")
        if name == "odd":
            w(f"- 形状：y=0 整层圆石；y=1：`{MISSING[0]}` 在四个角 (0|4, 1, 0|4)，`{MISSING[1]}` 在 (2, 1, 1)、(2, 1, 3)，`{MISSING[2]}` 在 (1, 1, 2)、(2, 1, 2)、(3, 1, 2)；y=2：木板在 (2, 2, 2)。只有一片。")
        w("")

    w("## 引擎没有的方块\n")
    w("`ws:odd` 里用了三种：" + "、".join(f"`{m}`" for m in MISSING) + "。\n")
    w("依据：把 `crates/world/data/blocks.bin`（`world::reg()` 的原版部分，1121 种方块）里的方块名逐个读出来，和 `crates/structure/src/blocks.txt`（原版 26.3 的 1286 种）比，差 165 种，这三种都在里面；它们也都列在 `docs/总纲/内容取舍.md`「下界」那一项里；在 `crates/world/src` 里搜这三个名字没有结果（老模块追加的方块、`vanilla.rs` 的 `INSTEAD` 表里都没有）。三种都确认过，不是候选。装了会注册这些方块的模组时这条不成立。\n")
    w("另外 `minecraft:jigsaw`、`minecraft:structure_void` 引擎里也没有，但它们放之前就被处理器换掉、去掉了，不会计数。小屋和小间的 `final_state`（圆石、木板）引擎都有。\n")
    w("别的方块（`oak_planks`、`cobblestone`、`glass`、`oak_log`、`stone_bricks`、`oak_slab`、`chest`、`air`）引擎都有。实体：`minecraft:cat` 引擎有，`minecraft:villager` 没有（规格「放一次」）。\n")

    w("## 模板池\n")
    w("| 池 | 元素（都是 `single_pool_element`、权重 1、`rigid`、处理器 `minecraft:empty`） | 后备 |\n|---|---|---|")
    for name, location in POOLS.items():
        w(f"| `ws:{name}` | 模板 `ws:{location}` | `minecraft:empty`（官方） |")
    w("")

    w("## 结构\n")
    w(f"都是 `minecraft:jigsaw`、`step` `surface_structures`、`size` {SIZE}、`max_distance_from_center` {MAX_DISTANCE}、`use_expansion_hack` false、`start_height` 绝对 0、`project_start_to_heightmap` `WORLD_SURFACE_WG`。注册表次序（先比路径）：" + "、".join(f"`ws:{s}`" for s in registry_order(STRUCTURES)) + "。\n")
    w("| 结构 | 起始池 | `terrain_adaptation` | 群系 | 片 |\n|---|---|---|---|---|")
    for name, (start, adaptation, biomes) in STRUCTURES.items():
        pieces = "hut + annex" if start == "hut" else start
        w(f"| `ws:{name}` | `ws:{start}` | `{adaptation}` | `{biomes if isinstance(biomes, str) else '、'.join(biomes)}` | {pieces} |")
    w("")

    w("## 结构集\n")
    enabled = registry_order(s for s in SETS if s != "broken")
    w(f"都是 `minecraft:random_spread`、`spread_type` `linear`，没有 `frequency`、排斥区。读进来以后启用的是 {len(enabled)} 个（`ws:broken` 读不了），注册表次序：" + "、".join(f"`ws:{s}`" for s in enabled) + "。\n")
    w("| 结构集 | 结构（权重） | spacing | separation | 盐 |\n|---|---|---|---|---|")
    for name, (members, spacing, separation, salt) in SETS.items():
        w(f"| `ws:{name}` | " + "、".join(f"`ws:{s}`（{wt}）" for s, wt in members) + f" | {spacing} | {separation} | {salt} |")
    w("")
    w("- `ws:twice_a` 和 `ws:twice_b` 的选址参数完全相同，候选区块是同一批；`ws:twice_a` 次序在前，`ws:twice` 的起点都该是它放的。")
    w("- 线性的随机分布里，候选区块 = 格子 × spacing + [0, spacing − separation) 里的一个数，每个格子正好一个。spacing 24、separation 12 时，区块 0～63 的 64×64 这一片在每个轴上碰到格子 0、1、2（候选落在 0～11、24～35、48～59，都在片里），所以**每个集正好 9 个候选区块**，和种子、盐无关；取 −32～31 那一片则是 4 到 9 个。群系是 `#ws:anywhere` 的结构在候选区块上照算都有起点：启用的十个集里九个放的是这种结构，其中 `ws:twice_b` 的被 `ws:twice_a` 挡掉，剩八个，所以区块 0～63 这一片里起点照算是 8 × 9 = 72 个，再加沙漠里的 `ws:desert_only`（这个数是从选址的算法推的，没在引擎里跑过，写断言前先打出来看一眼）。")
    w("- `ws:desert_only` spacing 6、separation 3：同一片里每个轴 11 个格子（最后一个格子的候选 60～62），共 121 个候选区块，不在沙漠里的都不该有起点。")
    w("- `ws:mixed` 的 9 个候选里照权重 3 比 1 抽 `ws:mix_a`、`ws:mix_b`。\n")

    w("## 标签\n")
    w(f"- 群系标签 `#ws:anywhere`（`data/ws/tags/worldgen/biome/anywhere.json`）：{len(OVERWORLD_BIOMES)} 个，是 `crates/levelgen/src/overworld_biomes.rs`（照抄 26.3 `OverworldBiomeBuilder`）里出现的全部群系，含 `minecraft:desert`。")
    w("- 结构标签 `#ws:houses`（`data/ws/tags/worldgen/structure/houses.json`）：`ws:thin`、`ws:box` 两种（给 `/locate structure #ws:houses` 用）。\n")

    w("## 故意写坏的\n")
    w("- `data/ws/worldgen/structure/broken.json`：内容不是合法的 JSON（写到一半断了）。")
    w("- `data/ws/worldgen/structure_set/broken.json`：合法，只引用 `ws:broken`。")
    w("- 读的时候该有两条警告：一条是结构文件读不了（里面有 `data/ws/worldgen/structure/broken.json`），一条是 `结构集 ws:broken 读不了，跳过（…）：没有结构 ws:broken`。`ws:broken` 不在启用的结构集里，别的照常。\n")

    w("## 规格的场景用哪份数据\n")
    w("规格（`openspec/changes/terrain-structures/specs/vanilla-structures/spec.md`）里写的 `t:` 名字是提案时的占位，对应到这个包见下表。\n")
    rows = [
        ("数据包的结构集启用，官方的不启用", f"启用的正好是上面 {len(enabled)} 个（规格里写的「两个」是占位）；`minecraft:villages` 不在里面；`data.pool(\"minecraft:empty\")` 有（来自官方 jar），`ws:hut` 等四个池都读得进来"),
        ("坏文件不挡住世界", "`ws:broken` 的结构和结构集，见「故意写坏的」"),
        ("没有包时不读", "不用这个包"),
        ("起点和直接拼出来的一致", "整个包、种子 12345；区块 0～63 那一片的起点数见「结构集」"),
        ("同一个结构不放两次", "`ws:twice_a`、`ws:twice_b`、结构 `ws:twice`"),
        ("群系不对的没有起点", "`ws:desert_only`（集和结构同名）"),
        ("和算的先后无关", "整个包"),
        ("方块和模板一致", "`ws:twice` 或 `ws:mix_a`（`none`，hut + annex 两片，地形不改，最好比）；hut 一片写 245 格、annex 一片写 100 格；拼图方块的位置上是圆石（hut）、木板（annex）"),
        ("引擎没有的方块", f"`ws:odd`：一片里 {MISSING[0]} 4 格、{MISSING[1]} 2 格、{MISSING[2]} 3 格不写；计数等于放下的 `ws:odd` 片数乘这几个数"),
        ("跨区块的片不断开", "`ws:plain`（模板 `ws:wide`，边长 20）"),
        ("四种都改了地形", "`ws:thin`（`beard_thin`）、`ws:box`（`beard_box`）、`ws:bury`（`bury`）、`ws:capsule`（`encapsulate`）；片的底面（y=0）hut 是整层木板、annex 是整层石砖"),
        ("none 不改地形", "`ws:plain`、`ws:twice`、`ws:odd`"),
        ("远处不受影响", "整个包，找离所有起点都远的列"),
        ("树不长进屋里", "森林里的 `ws:twice`（或别的 hut 结构）：hut 带屋顶，不能被替换的是木板、圆石、原木、玻璃、半砖、箱子；模板里有 12 格 `oak_log`（四角），数原木时要去掉它们"),
        ("老世界装包、卸包、玩家的改动优先", "整个包；任取一个 hut 结构"),
        ("放一次（生物）", "模板 `ws:hut`：一只 `minecraft:cat`（引擎有）、一个 `minecraft:villager`（引擎没有，计数 1）"),
        ("换次序和线程", "整个包"),
        ("没有结构集时不变", "不用这个包：测试里临时建一个不含结构集的包（`rmc-test-` 前缀，比如只有一个标签文件）"),
        ("`/locate`：找到最近的", "`/locate structure ws:thin`（规格里的 `t:house`）"),
        ("`/locate`：标签", "`/locate structure #ws:houses`（规格里的 `#t:houses`），名字显示成 `#ws:houses (ws:thin)` 或 `#ws:houses (ws:box)`"),
        ("`/locate`：找不到和不存在", "`minecraft:village_plains`（官方，没启用）、`ws:nope`（不存在）"),
        ("`/place structure`", "`/place structure ws:twice ~ ~ ~`（规格里的 `t:house`）"),
        ("`/place jigsaw`", "`/place jigsaw ws:hut ws:hut_door 3 ~ ~ ~`（规格里的 `t:start t:street`）：池 `ws:hut`、中心片里叫 `ws:hut_door` 的接口；放下的不少于 hut 的 245 格"),
        ("`/place template`", "`/place template ws:hut ~ ~ ~ clockwise_90`、`... none none 0.5 7`：模板存了 245 格（`/place template` 没有默认处理器，空气和拼图方块原样算在里面）"),
        ("远景：细的两级有结构", "任取一个 hut 结构，最高处是屋顶 y=4 那一层"),
        ("看得见结构（视图 `structure:test`）", "最近的 `ws:thin`；引擎没有的方块的计数用 `ws:odd`"),
    ]
    w("| 场景 | 数据 |\n|---|---|")
    for a, b in rows:
        w(f"| {a} | {b} |")
    w("")
    return "\n".join(o)


def main(out):
    data_root = os.path.join(out, "data")
    if os.path.isdir(data_root):
        shutil.rmtree(data_root)
    data = os.path.join(data_root, NS)
    tpls = templates()
    for name, tpl in tpls.items():
        tpl.write(os.path.join(data, "structure", name + ".nbt"))

    def dump(path, value):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            json.dump(value, f, ensure_ascii=False, indent=1)
            f.write("\n")

    def text(path, value):
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w", encoding="utf-8", newline="\n") as f:
            f.write(value)

    dump(os.path.join(out, "pack.mcmeta"), {"pack": {"description": "rmc world structure tests", "min_format": PACK_FORMAT, "max_format": PACK_FORMAT}})
    for name, location in POOLS.items():
        dump(os.path.join(data, "worldgen", "template_pool", name + ".json"), pool(location))
    for name, args in STRUCTURES.items():
        dump(os.path.join(data, "worldgen", "structure", name + ".json"), structure(*args))
    text(os.path.join(data, "worldgen", "structure", "broken.json"), BROKEN)
    for name, args in SETS.items():
        dump(os.path.join(data, "worldgen", "structure_set", name + ".json"), structure_set(*args))
    for path, values in TAGS.items():
        dump(os.path.join(data, "tags", path + ".json"), {"values": values})
    text(os.path.join(out, "说明.md"), describe(tpls))


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("用法：python make_world_pack.py <输出目录>")
    main(sys.argv[1])
