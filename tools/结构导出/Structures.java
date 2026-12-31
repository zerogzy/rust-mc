// 在原版 26.3 的世界生成里开五个结构集（村庄、废弃营地、远古城市、沉船、埋藏的宝藏）真跑一遍，导出沉船、宝藏、
// 营地、远古城市的对照数据和 /locate 的结果（openspec 变更 vanilla-structures，design.md D6）。
// 只导出事实数据：坐标、方块状态名、哈希、包围盒、战利品表的名字和种子、计数；不导出模板内容。
// 输出在 mods/vanilla_extra/tests/data/structures-vanilla/。村庄另有 Villages.java 导出的对照数据。
//
// 重新导出（在仓库根目录；要官方 26.3 jar 和 libraries、JDK 25）：
//   pwsh tools/结构导出/导出结构.ps1 -Jdk <JDK 25 目录>
// 和同目录的 Terrain.java、Villages.java、tools/地形导出/Gen.java、tools/地物导出/Region.java、tools/地物导出/Dump.java 一起编。
//
// 种子 12345，主世界，噪声设置和 Terrain.java 一样（minecraft:overworld 的底层取法），不装任何数据包。
//
// 照的是 26.3 的哪几段（地形、结构那一段用 Terrain.java、Villages.java 的写法，见它们的文件头）：
// - 起点：真的调 ChunkGenerator.createStructures。
// - 方块：ChunkGenerator.applyBiomeDecoration 里结构那一段，每个步骤都跑，不放群系的地物。结构在步骤里的 index 按
//   结构注册表的次序（包括没启用的结构），和原版一样，战利品种子跟它有关。
// - 一个结构"全部装饰完"：它盖到的区块照先后一个接一个装饰在同一份地形上，中间不放回原样（run）。
//   先后默认是起点区块最先、从里往外。
// - 沉船的片记着自己调过高度没有，所以换一种先后之前要重新算起点（fresh）。
// - /locate：调原版自己的 ChunkGenerator.findNearestMapStructure。它要一个 ServerLevel，这里用 Unsafe 造一个子类（Locator），
//   填上它会用到的几样：server（只有 worldGenSettings）、chunkSource（只有生成器状态）、structureManager（带原版的
//   StructureCheck，读盘一律答没有）、getChunk（给 createStructures 算过的区块）。搜索本身一行没有重写。
import java.io.*;
import java.lang.reflect.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.function.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.resources.Identifier;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.*;
import net.minecraft.tags.TagKey;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.storage.ChunkScanAccess;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.pools.*;

public class Structures {
    static final long SEED = Terrain.SEED;
    static final List<String> SETS = List.of("villages", "abandoned_camp", "ancient_cities", "shipwrecks", "buried_treasures");
    /** 一个结构的区块往外多算几圈起点：Villages.chunk 装饰周围 5×5，地形再要一圈，引用看周围 8 个区块。 */
    static final int AROUND = 12;
    /** 找起点最多找几圈（每圈一个放置片）。 */
    static final int FAR = 400;

    // ---------- 起点 ----------

    /** 这个区块里有效的起点，按结构 id 排。 */
    static List<Terrain.Start> at(int cx, int cz) {
        List<Terrain.Start> out = new ArrayList<>();
        for (var e : Villages.starts(cx, cz).getAllStarts().entrySet())
            if (e.getValue().isValid()) out.add(new Terrain.Start(Terrain.id(e.getKey()), cx, cz, e.getValue()));
        out.sort(Comparator.comparing(Terrain.Start::id));
        return out;
    }

    static long far(Terrain.Start s) { return (long) s.cx() * s.cx() + (long) s.cz() * s.cz(); }

    static final Comparator<Terrain.Start> NEAREST = Comparator.<Terrain.Start>comparingLong(Structures::far).thenComparingInt(Terrain.Start::cx).thenComparingInt(Terrain.Start::cz);

    /** 离原点（按区块距离）最近的 want 个 wanted 的起点；distinct 时每个结构 id 只要一个。 */
    static List<Terrain.Start> nearest(String set, Predicate<String> wanted, int want, boolean distinct) {
        var placement = (RandomSpreadStructurePlacement) Gen.<StructureSet>get(Registries.STRUCTURE_SET, set).value().placement();
        List<Terrain.Start> found = new ArrayList<>();
        for (int r = 0; r <= FAR; r++) {
            for (int rx = -r; rx <= r; rx++) for (int rz = -r; rz <= r; rz++) {
                if (Math.max(Math.abs(rx), Math.abs(rz)) != r) continue;
                ChunkPos c = placement.getPotentialStructureChunk(SEED, rx * placement.spacing(), rz * placement.spacing());
                for (var s : at(c.x(), c.z())) if (wanted.test(s.id())) found.add(s);
            }
            found.sort(NEAREST);
            Set<String> ids = new HashSet<>();
            List<Terrain.Start> chosen = found.stream().filter(s -> !distinct || ids.add(s.id())).limit(want).toList();
            long sure = (long) r * placement.spacing();
            if (chosen.size() == want && far(chosen.get(want - 1)) <= sure * sure) return chosen;
        }
        throw new IllegalStateException(set + " 找了 " + FAR + " 圈只有 " + found.size() + " 个");
    }

    /** 各片包围盒的并。StructureStart.getBoundingBox 改地形的结构会往外撑 12 格，沉船、宝藏的是调高度之前算的。 */
    static BoundingBox pieces(Terrain.Start s) {
        return BoundingBox.encapsulatingBoxes(s.start().getPieces().stream().map(StructurePiece::getBoundingBox).toList()).orElseThrow();
    }

    /** 片碰到的区块（往外 extra 个区块），起点区块最先，从里往外。 */
    static List<int[]> chunks(Terrain.Start s, int extra) {
        BoundingBox b = pieces(s);
        List<int[]> out = new ArrayList<>();
        for (int cz = (b.minZ() >> 4) - extra; cz <= (b.maxZ() >> 4) + extra; cz++)
            for (int cx = (b.minX() >> 4) - extra; cx <= (b.maxX() >> 4) + extra; cx++) out.add(new int[]{cx, cz});
        out.sort(Comparator.<int[]>comparingInt(c -> Math.max(Math.abs(c[0] - s.cx()), Math.abs(c[1] - s.cz()))).thenComparingInt(c -> c[1]).thenComparingInt(c -> c[0]));
        return out;
    }

    static void around(Terrain.Start s) {
        BoundingBox b = s.start().getBoundingBox();
        for (int cz = (b.minZ() >> 4) - AROUND; cz <= (b.maxZ() >> 4) + AROUND; cz++)
            for (int cx = (b.minX() >> 4) - AROUND; cx <= (b.maxX() >> 4) + AROUND; cx++) Villages.starts(cx, cz);
    }

    /** 重新算这个起点：片回到刚生成、还没装饰过的样子。 */
    static Terrain.Start fresh(Terrain.Start s) {
        long k = ChunkPos.pack(s.cx(), s.cz());
        Terrain.holders.remove(k);
        Terrain.referenced.remove(k);
        Villages.starts(s.cx(), s.cz());
        Terrain.reference(s.cx(), s.cz());
        return at(s.cx(), s.cz()).stream().filter(x -> x.id().equals(s.id())).findFirst().orElseThrow();
    }

    // ---------- 装饰 ----------

    /**
     * Villages.Land，另给 Region 补上原版 FEATURES 这一步的几样（正在生成的步骤、中心区块、写入半径）：
     * 远古城市的幽匿地物会调 WorldGenRegion.findBlocksIn，它要读这几个字段。
     */
    static class Land extends Villages.Land {
        @Override Region run(int cx, int cz) throws Exception {
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) chunk(cx + dx, cz + dz);
            Region level = Terrain.region(chunks, cx, cz);
            var step = ChunkPyramid.GENERATION_PYRAMID.getStepTo(ChunkStatus.FEATURES);
            Region.set(WorldGenRegion.class, level, "generatingStep", step);
            number(level, "centerChunkX", cx);
            number(level, "centerChunkZ", cz);
            number(level, "writeRadius", step.blockStateWriteRadius());
            level.before = new Villages.Writes();
            WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            long seed = Terrain.decorationSeed(random, cx, cz);
            for (int i = 0; i < GenerationStep.Decoration.values().length; i++) Terrain.placeStructures(level, chunk(cx, cz), random, seed, i, null);
            return level;
        }

        static void number(Region level, String field, int value) throws ReflectiveOperationException {
            Region.UNSAFE.putInt(level, Region.UNSAFE.objectFieldOffset(WorldGenRegion.class.getDeclaredField(field)), value);
        }
    }

    /** 照一种先后全部装饰完：写过的格子最后是什么；每个区块刚装饰完时它里面的容器。 */
    record Run(Map<BlockPos, BlockState> cells, List<Loot> loot) {}
    record Loot(int cx, int cz, Villages.Box box) {}

    /** 照 order 装饰，done 在放回原样之前看一眼地形。 */
    static Run run(Villages.Land land, List<int[]> order, Consumer<Villages.Land> done) throws Exception {
        List<Region> regions = new ArrayList<>();
        List<Loot> loot = new ArrayList<>();
        for (int[] c : order) {
            Region r = land.run(c[0], c[1]);
            regions.add(r);
            for (var b : Villages.boxes(r, c[0], c[1])) loot.add(new Loot(c[0], c[1], b));
        }
        Map<BlockPos, BlockState> cells = new TreeMap<>();
        for (Region r : regions) for (BlockPos p : r.before.keySet()) cells.put(p, land.block(p));
        loot.sort(Comparator.<Loot>comparingInt(Loot::cx).thenComparingInt(Loot::cz).thenComparing(l -> l.box().pos()));
        if (done != null) done.accept(land);
        for (int i = regions.size() - 1; i >= 0; i--) land.undo(regions.get(i));
        return new Run(cells, loot);
    }

    // ---------- 文本 ----------

    static String element(StructurePoolElement e) {
        if (e instanceof LegacySinglePoolElement l) return "legacy:" + l.getTemplateLocation();
        if (e instanceof SinglePoolElement s) return "single:" + s.getTemplateLocation();
        if (e instanceof FeaturePoolElement f) return "feature:" + Villages.feature(f);
        if (e instanceof EmptyPoolElement) return "empty";
        if (e instanceof ListPoolElement l) {
            try {
                Field f = ListPoolElement.class.getDeclaredField("elements");
                f.setAccessible(true);
                return "list[" + ((List<?>) f.get(l)).stream().map(x -> element((StructurePoolElement) x)).collect(Collectors.joining(";")) + "]";
            } catch (ReflectiveOperationException x) {
                throw new IllegalStateException(x);
            }
        }
        throw new IllegalStateException("没想到会有的元素：" + e);
    }

    static String template(TemplateStructurePiece p) {
        try {
            Field f = TemplateStructurePiece.class.getDeclaredField("templateName");
            f.setAccessible(true);
            return Identifier.parse((String) f.get(p)).toString();
        } catch (ReflectiveOperationException x) {
            throw new IllegalStateException(x);
        }
    }

    static String piece(StructurePiece p) {
        if (p instanceof PoolElementStructurePiece q) {
            StringBuilder b = new StringBuilder(element(q.getElement()) + "|" + Terrain.p3(q.getPosition()) + "|" + q.getRotation().getSerializedName() + "|" + Terrain.box(q.getBoundingBox()) + "|" + q.getGroundLevelDelta() + "|");
            for (var j : q.getJunctions()) b.append(j.getSourceX() + "," + j.getSourceGroundY() + "," + j.getSourceZ() + "," + j.getDeltaY() + "," + j.getDestProjection().getName() + ";");
            return b.toString();
        }
        if (p instanceof TemplateStructurePiece t)
            return "template:" + template(t) + "|" + Terrain.p3(t.templatePosition()) + "|" + t.getRotation().getSerializedName() + "|" + Terrain.box(t.getBoundingBox());
        BoundingBox b = p.getBoundingBox();
        return "piece:" + BuiltInRegistries.STRUCTURE_PIECE.getKey(p.getType()) + "|" + b.minX() + "," + b.minY() + "," + b.minZ() + "|none|" + Terrain.box(b);
    }

    /** 起点和全部片。包围盒是装饰完以后各片的并（StructureStart 自己记的那个是装饰前算的，沉船、宝藏的高度还没调）。 */
    static List<String> start(Terrain.Start s) {
        List<StructurePiece> pieces = s.start().getPieces();
        BoundingBox all = pieces(s);
        List<String> out = new ArrayList<>();
        out.add("@" + s.id() + "|" + s.cx() + "," + s.cz() + "|" + Terrain.box(all) + "|" + pieces.size());
        for (var p : pieces) out.add(piece(p));
        return out;
    }

    static String name(Terrain.Start s) { return s.id() + "@" + s.cx() + "," + s.cz(); }

    /** 一个结构的容器，一行一个；others 是别的先后跑出来的，种子不一样的接在后面。 */
    static List<String> loot(Terrain.Start s, Run run, Run... others) {
        List<String> out = new ArrayList<>();
        for (int i = 0; i < run.loot().size(); i++) {
            Loot l = run.loot().get(i);
            Set<Long> seeds = new LinkedHashSet<>();
            seeds.add(l.box().seed());
            for (Run o : others) {
                if (o.loot().size() != run.loot().size() || !o.loot().get(i).box().pos().equals(l.box().pos())) throw new IllegalStateException("容器和先后有关：" + name(s));
                seeds.add(o.loot().get(i).box().seed());
            }
            out.add(name(s) + " " + l.cx() + " " + l.cz() + " " + Villages.words(l.box().pos()) + " " + l.box().what() + seeds.stream().map(x -> " " + x).collect(Collectors.joining()));
        }
        return out;
    }

    /** 引擎里的替身（crates/world/src/vanilla.rs 的 block_for）：哈希之前换掉。 */
    static String canonical(BlockState s) {
        String id = BuiltInRegistries.BLOCK.getKey(s.getBlock()).toString();
        return switch (id) {
            case "minecraft:deepslate" -> "minecraft:stone";
            case "minecraft:cave_air", "minecraft:void_air" -> "minecraft:air";
            case "minecraft:suspicious_sand" -> "minecraft:sand";
            default -> Terrain.text(s);
        };
    }

    /** 一批区块各段的哈希：`cx cz 段号` → FNV-1a 64，段里按 y、z、x 的次序，每格的 canonical 加一个 '\n'。 */
    static Map<String, String> hashes(Villages.Land land, List<int[]> chunks, int low, int high, Set<String> palette) {
        List<int[]> sorted = new ArrayList<>(chunks);
        sorted.sort(Comparator.<int[]>comparingInt(c -> c[0]).thenComparingInt(c -> c[1]));
        Map<String, String> out = new LinkedHashMap<>();
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        Map<BlockState, byte[]> bytes = new IdentityHashMap<>();
        for (int[] c : sorted) {
            ProtoChunk chunk = land.chunk(c[0], c[1]);
            for (int sy = low; sy <= high; sy++) {
                long h = 0xcbf29ce484222325L;
                for (int y = 0; y < 16; y++) for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) {
                    BlockState state = chunk.getBlockState(p.set(c[0] * 16 + x, sy * 16 + y, c[1] * 16 + z));
                    byte[] text = bytes.computeIfAbsent(state, k -> {
                        String t = canonical(k);
                        palette.add(t);
                        return (t + "\n").getBytes(StandardCharsets.UTF_8);
                    });
                    for (byte v : text) h = (h ^ (v & 0xff)) * 0x100000001b3L;
                }
                out.put(c[0] + " " + c[1] + " " + sy, String.format("%016x", h));
            }
        }
        return out;
    }

    // ---------- 沉船换先后 ----------

    static final String[] ORDERS = {"起点最先、从里往外", "倒过来（起点最后）", "按 z、x 从小到大", "按 x、z 从大到小"};

    static List<int[]> order(List<int[]> from, int which) {
        List<int[]> l = new ArrayList<>(from);
        switch (which) {
            case 0 -> {}
            case 1 -> Collections.reverse(l);
            case 2 -> l.sort(Comparator.<int[]>comparingInt(c -> c[1]).thenComparingInt(c -> c[0]));
            default -> l.sort(Comparator.<int[]>comparingInt(c -> c[0]).thenComparingInt(c -> c[1]).reversed());
        }
        return l;
    }

    static List<String> compare(Villages.Land land, Terrain.Start s, List<int[]> chunks) throws Exception {
        List<Run> runs = new ArrayList<>();
        List<String> boxes = new ArrayList<>();
        for (int i = 0; i < ORDERS.length; i++) {
            Terrain.Start again = fresh(s);
            runs.add(run(land, order(chunks, i), null));
            boxes.add(Terrain.box(again.start().getPieces().get(0).getBoundingBox()));
        }
        Run first = runs.get(0);
        List<String> out = new ArrayList<>();
        out.add("@" + name(s) + " 区块 " + chunks.size() + " 个，容器 " + first.loot().size() + " 个，片的包围盒 " + boxes.get(0));
        for (int i = 0; i < ORDERS.length; i++) {
            Run r = runs.get(i);
            Set<BlockPos> written = new TreeSet<>(first.cells().keySet());
            written.addAll(r.cells().keySet());
            long cells = written.stream().filter(p -> first.cells().getOrDefault(p, land.block(p)) != r.cells().getOrDefault(p, land.block(p))).count();
            Map<String, Long> seeds = new HashMap<>();
            for (Loot l : r.loot()) seeds.put(l.box().pos().getX() + " " + l.box().pos().getZ(), l.box().seed());
            long differ = first.loot().stream().filter(l -> !Objects.equals(seeds.get(l.box().pos().getX() + " " + l.box().pos().getZ()), l.box().seed())).count();
            out.add((i + 1) + " " + ORDERS[i] + "：第一个区块 " + order(chunks, i).get(0)[0] + "," + order(chunks, i).get(0)[1] + "，包围盒 " + boxes.get(i)
                + "，和第 1 种不一样的格子 " + cells + "，种子不一样的容器 " + differ);
        }
        return out;
    }

    // ---------- /locate ----------

    static class Locator extends ServerLevel {
        private Locator() { super(null, null, null, null, null, null, false, 0L, null, false); }

        @Override public ChunkAccess getChunk(int x, int z, ChunkStatus status, boolean load) {
            if (status != ChunkStatus.STRUCTURE_STARTS) throw new IllegalStateException("locate 要了 " + status);
            return Villages.starts(x, z);
        }
    }

    static Locator locator() throws Exception {
        Locator level = (Locator) Region.UNSAFE.allocateInstance(Locator.class);
        Object server = Region.UNSAFE.allocateInstance(net.minecraft.server.dedicated.DedicatedServer.class);
        Object settings = Region.UNSAFE.allocateInstance(WorldGenSettings.class);
        Region.set(WorldGenSettings.class, settings, "options", new WorldOptions(SEED, true, false));
        Region.set(MinecraftServer.class, server, "worldGenSettings", settings);
        Region.set(ServerLevel.class, level, "server", server);
        Object map = Region.UNSAFE.allocateInstance(ChunkMap.class);
        Region.set(ChunkMap.class, map, "chunkGeneratorState", Villages.state);
        Object source = Region.UNSAFE.allocateInstance(ServerChunkCache.class);
        Region.set(ServerChunkCache.class, source, "chunkMap", map);
        Region.set(ServerLevel.class, level, "chunkSource", source);
        ChunkScanAccess nothing = (pos, visitor) -> CompletableFuture.completedFuture(null);
        StructureCheck check = new StructureCheck(nothing, Gen.world, Terrain.templates, Level.OVERWORLD, Terrain.gen.generator, Terrain.gen.state,
            Terrain.gen.height, Terrain.gen.generator.getBiomeSource(), SEED, DataFixers.getDataFixer());
        Region.set(ServerLevel.class, level, "structureManager", new StructureManager(level, new WorldOptions(SEED, true, false), check));
        return level;
    }

    static final int[][] FROM = {{0, 0}, {6000, 0}, {0, 6000}, {-6000, 0}, {0, -6000}, {3000, 3000}, {-3000, -3000}, {12000, -9000}};
    static final List<String> QUERIES = List.of("#minecraft:village", "minecraft:ancient_city", "#minecraft:shipwreck", "minecraft:buried_treasure");

    static List<String> locate() throws Exception {
        var structures = Gen.world.lookupOrThrow(Registries.STRUCTURE);
        List<String> out = new ArrayList<>();
        for (int[] from : FROM) for (String q : QUERIES) {
            HolderSet<Structure> wanted = q.startsWith("#")
                ? structures.getOrThrow(TagKey.create(Registries.STRUCTURE, Identifier.parse(q.substring(1))))
                : HolderSet.direct(Gen.<Structure>get(Registries.STRUCTURE, q.substring("minecraft:".length())));
            var found = Terrain.gen.generator.findNearestMapStructure(locator(), wanted, new BlockPos(from[0], 64, from[1]), 100, false);
            out.add(from[0] + " 64 " + from[1] + " " + q + " " + (found == null ? "-" : found.getSecond().unwrapKey().orElseThrow().identifier() + " " + Villages.words(found.getFirst())));
            System.err.println("locate " + out.getLast());
        }
        return out;
    }

    // ---------- ----------

    static final String README = """
        # 原版 26.3 沉船、埋藏的宝藏、废弃营地、远古城市和 /locate 的对照数据

        `tools/结构导出/Structures.java` 导出的，不要手改。在原版 26.3 的世界生成里开 `villages`、`abandoned_camp`、`ancient_cities`、
        `shipwrecks`、`buried_treasures` 五个结构集真跑出来的结果。只有事实数据（坐标、方块状态名、哈希、包围盒、战利品表的名字和种子、计数）。

        - 原版版本 26.3，种子 12345，主世界，噪声设置是 `minecraft:overworld` 的底层取法（去掉洞穴、含水层、矿脉），不装数据包；地形没有地物、没有雕刻。
        - 重新导出（仓库根目录，要官方 26.3 jar 和 libraries、JDK 25）：`pwsh tools/结构导出/导出结构.ps1 -Jdk <JDK 25 目录>`。
        - 照的是原版哪几段代码，见 `Structures.java` 的文件头。村庄的对照数据在 `../villages-vanilla/`。

        挑的是离原点（按区块距离）最近的：沉船、搁浅沉船各 3 个，宝藏 6 个，营地 3 个（群系两两不同），远古城市 1 个。
        "全部装饰完"指这个结构盖到的区块一个接一个装饰在同一份地形上，起点区块最先、从里往外。

        方块状态的写法同 `../villages-vanilla/说明.md`。

        ## starts.txt

        ```
        @结构 id|起点区块 x,z|包围盒 minX,minY,minZ,maxX,maxY,maxZ|片数
        template:模板 id|模板位置 x,y,z|旋转|包围盒                        沉船（装饰完以后的高度）
        piece:片的类型|包围盒最小角 x,y,z|none|包围盒                      宝藏（装饰完以后，包围盒就是箱子那一格）
        元素|位置 x,y,z|旋转|包围盒|地面高差|接口;接口;                     营地、远古城市（写法同村庄的）
        ```

        第一行的包围盒是装饰完以后各片的并。

        ## blocks.txt

        一个区块一段，写法和 `../villages-vanilla/blocks.txt` 完全一样（同一段代码写的），区块名是 `结构 id@起点区块`。
        沉船和营地导出包围盒碰到的全部区块，宝藏导出箱子所在的区块，远古城市挑三个（起点区块、容器最多的、地物片写得最多的），
        其余看 city.txt。沉船的高度是起点区块先装饰定下来的。

        ## treasure.txt

        ```
        @结构 id|起点区块 x,z
        chest <x> <y> <z> <朝向> <战利品表> <LootTableSeed>
        <x> <y> <z> <状态>          （27 行）以箱子为中心的 3×3×3，按 y、z、x 的次序
        ```

        ## city.txt

        远古城市全部装饰完以后，包围盒外扩一个区块的全部区块，按 16×16×16 的段取哈希。

        ```
        @结构 id|起点区块 x,z
        palette <状态> …            段里出现过的全部状态（换过替身的），空格隔开
        <区块 x> <区块 z> <段号 = y >> 4> <哈希> [<倒过来装饰时的哈希>]
        ```

        哈希是 FNV-1a 64：段里按 y、z、x 的次序，每格一行状态文本的 UTF-8 加一个 `\\n`。状态文本先换成引擎的替身：深板岩 → `minecraft:stone`，
        `cave_air`、`void_air` → `minecraft:air`，可疑的沙子 → `minecraft:sand`，别的照原样。引擎多出来、少掉的属性没有处理，读的一方要自己对上 palette。
        只有一个哈希的段两种先后一样。
        幽匿会跨区块蔓延，有两个哈希的段随先后变：blocks.txt 里单个区块的结果（只跑它周围 3×3）在这些段上可能两个哈希都对不上，
        比哈希时只能要求只有一个哈希的段一字不差。地形没有含水层，城市掏出来的地下空间里有水。

        ## loot.txt

        ```
        <结构 id@起点区块> <区块 x> <区块 z> <x> <y> <z> <方块实体种类> <战利品表> <在后面> <LootTableSeed> [<倒过来装饰时的种子>]
        ```

        方块实体上最后读到的（沉船的数据标记后写的值盖掉模板的）。"在后面"同村庄的。营地、远古城市还照倒过来的先后跑一遍，种子不一样时接在后面。

        ## locate.txt

        ```
        <起点 x> <y> <z> <要找的> <找到的结构 id> <x> <y> <z>       找不到是 `-`
        ```

        `ChunkGenerator.findNearestMapStructure`，半径 100，`skipKnownStructures` 是 false。

        ## order.txt

        每艘沉船照四种区块先后各装饰一遍（每次重新算起点），和第一种比：不一样的格子数、种子不一样的容器数（按 x、z 对箱子）。
        """;

    static void write(Path file, String head, List<String> lines) throws IOException {
        try (PrintWriter w = Terrain.open(file)) {
            w.println(head);
            lines.forEach(w::println);
        }
    }

    static void export(Path out) throws Exception {
        long begin = System.nanoTime();
        List<Terrain.Start> ships = new ArrayList<>(nearest("shipwrecks", id -> id.equals("minecraft:shipwreck"), 3, false));
        ships.addAll(nearest("shipwrecks", id -> id.equals("minecraft:shipwreck_beached"), 3, false));
        List<Terrain.Start> treasures = nearest("buried_treasures", id -> id.equals("minecraft:buried_treasure"), 6, false);
        List<Terrain.Start> camps = nearest("abandoned_camp", id -> id.startsWith("minecraft:abandoned_camp_"), 3, true);
        Terrain.Start city = nearest("ancient_cities", id -> id.equals("minecraft:ancient_city"), 1, false).get(0);
        System.err.println("找到起点，" + (System.nanoTime() - begin) / 1000000000 + " 秒");

        List<String> starts = new ArrayList<>(), loot = new ArrayList<>(), treasure = new ArrayList<>(), orders = new ArrayList<>(), cityOut = new ArrayList<>();
        StringBuilder blocks = new StringBuilder();

        for (Terrain.Start found : Stream.of(ships, treasures, camps).flatMap(List::stream).toList()) {
            around(found);
            Villages.Land land = new Land();
            boolean ship = ships.contains(found), chest = treasures.contains(found), camp = camps.contains(found);
            List<int[]> chunks = chunks(found, 0);
            if (ship) orders.addAll(compare(land, found, chunks));
            // 从没装饰过的片开始；第一个装饰的是起点区块，沉船的高度由它定下来，后面 Villages.chunk 重跑时不再变
            Terrain.Start s = fresh(found);
            if (chest) {
                BlockPos at = s.start().getPieces().get(0).getBoundingBox().getCenter();
                chunks = List.of(new int[]{at.getX() >> 4, at.getZ() >> 4});
            }
            List<String> cube = new ArrayList<>();
            Run run = run(land, chunks, !chest ? null : l -> {
                BlockPos at = s.start().getPieces().get(0).getBoundingBox().getCenter();
                for (int dy = -1; dy <= 1; dy++) for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) {
                    BlockPos p = at.offset(dx, dy, dz);
                    cube.add(Villages.words(p) + " " + Terrain.text(l.block(p)));
                }
            });
            starts.addAll(start(s));
            if (camp) {
                List<int[]> back = new ArrayList<>(chunks);
                Collections.reverse(back);
                loot.addAll(loot(s, run, run(land, back, null)));
            } else loot.addAll(loot(s, run));
            if (chest) {
                BlockPos at = s.start().getPieces().get(0).getBoundingBox().getCenter();
                BlockState state = run.cells().get(at);
                if (run.loot().size() != 1 || !run.loot().get(0).box().pos().equals(at)) throw new IllegalStateException("宝藏的箱子不对：" + name(s));
                Villages.Box box = run.loot().get(0).box();
                treasure.add("@" + s.id() + "|" + s.cx() + "," + s.cz());
                treasure.add("chest " + Villages.words(at) + " " + state.getValue(BlockStateProperties.HORIZONTAL_FACING).getSerializedName() + " " + box.what().split(" ")[1] + " " + box.seed());
                treasure.addAll(cube);
            }
            if (ship && run.loot().isEmpty()) System.err.println("注意：" + name(s) + " 没有容器");
            for (int[] c : chunks) blocks.append(Villages.chunk(new Villages.Village(s), land, c[0], c[1], ship ? "沉船" : chest ? "宝藏" : "营地"));
            System.err.println(name(s) + " 完成，" + (System.nanoTime() - begin) / 1000000000 + " 秒");
        }

        // 远古城市
        around(city);
        Villages.Land land = new Land();
        List<int[]> chunks = chunks(city, 1), back = new ArrayList<>(chunks);
        Collections.reverse(back);
        BoundingBox b = pieces(city);
        int low = Math.max(-4, (b.minY() - 16) >> 4), high = Math.min(19, (b.maxY() + 16) >> 4);
        Set<String> palette = new TreeSet<>();
        Map<String, String> one = new LinkedHashMap<>(), two = new LinkedHashMap<>();
        Run run = run(land, chunks, l -> one.putAll(hashes(l, chunks, low, high, palette)));
        Run reverse = run(land, back, l -> two.putAll(hashes(l, chunks, low, high, palette)));
        starts.addAll(start(city));
        loot.addAll(loot(city, run, reverse));
        cityOut.add("@" + city.id() + "|" + city.cx() + "," + city.cz());
        cityOut.add("palette " + String.join(" ", palette));
        one.forEach((k, h) -> cityOut.add(k + " " + h + (h.equals(two.get(k)) ? "" : " " + two.get(k))));
        long unsure = one.keySet().stream().filter(k -> !one.get(k).equals(two.get(k))).count();
        System.err.println(name(city) + "：区块 " + chunks.size() + "，段 " + one.size() + "（和先后有关的 " + unsure + "），写过的格子 " + run.cells().size() + "，容器 " + run.loot().size());
        // 整个导出的三个区块
        Map<Long, Integer> containers = new HashMap<>(), features = new HashMap<>();
        for (Loot l : run.loot()) containers.merge(ChunkPos.pack(l.cx(), l.cz()), 1, Integer::sum);
        for (int[] c : chunks) {
            Region r = land.run(c[0], c[1]);
            features.put(ChunkPos.pack(c[0], c[1]), ((Villages.Writes) r.before).feature.size());
            land.undo(r);
        }
        Map<Long, String> picked = new LinkedHashMap<>();
        picked.put(ChunkPos.pack(city.cx(), city.cz()), "起点区块");
        for (var w : List.of(Map.entry("容器最多", containers), Map.entry("地物片写得最多", features))) {
            chunks.stream().map(c -> ChunkPos.pack(c[0], c[1])).filter(k -> !picked.containsKey(k) && w.getValue().getOrDefault(k, 0) > 0)
                .max(Comparator.comparingInt((Long k) -> w.getValue().get(k)))
                .ifPresent(k -> picked.put(k, w.getKey()));
        }
        for (var e : picked.entrySet()) blocks.append(Villages.chunk(new Villages.Village(city), land, ChunkPos.getX(e.getKey()), ChunkPos.getZ(e.getKey()), e.getValue()));
        System.err.println("远古城市完成，" + (System.nanoTime() - begin) / 1000000000 + " 秒");

        List<String> located = locate();

        String head = "# 原版 26.3、种子 " + SEED + "；格式见 说明.md，tools/结构导出/导出结构.ps1 导出。";
        write(out.resolve("starts.txt"), head, starts);
        write(out.resolve("loot.txt"), head, loot);
        write(out.resolve("treasure.txt"), head, treasure);
        write(out.resolve("city.txt"), head, cityOut);
        write(out.resolve("locate.txt"), head, located);
        write(out.resolve("order.txt"), head, orders);
        try (PrintWriter w = Terrain.open(out.resolve("blocks.txt"))) { w.println(head); w.print(blocks); }
        try (PrintWriter w = Terrain.open(out.resolve("说明.md"))) {
            w.print(README.stripIndent());
            w.print("\n这次导出的结果：\n\n```\n" + String.join("\n", orders) + "\n```\n\n远古城市 " + one.size() + " 段里和装饰先后有关的 " + unsure + " 段。\n");
        }
        System.err.println("完成，" + (System.nanoTime() - begin) / 1000000000 + " 秒");
    }

    public static void main(String[] a) throws Exception {
        if (a.length != 1) throw new IllegalArgumentException("用法：Structures <输出目录>");
        Path out = Path.of(a[0]);
        Path tmp = Files.createTempDirectory("rmc-test-结构导出-");
        int code = 0;
        try {
            // 没有数据包：给一个空目录
            Terrain.load(Files.createDirectories(tmp.resolve("空包")), tmp.resolve("存档"));
            NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
            Terrain.gen = new Gen(SEED, Gen.settings(overworld, Gen.withoutCaves(overworld.noiseRouter().finalDensity())));
            Region.generator(Terrain.gen.generator);
            Terrain.features();
            Terrain.byStep = Gen.world.lookupOrThrow(Registries.STRUCTURE).stream().collect(Collectors.groupingBy(s -> s.step().ordinal()));
            var sets = Gen.world.lookupOrThrow(Registries.STRUCTURE_SET).listElements()
                .filter(h -> SETS.contains(h.key().identifier().getPath())).map(h -> (Holder<StructureSet>) h);
            Villages.state = ChunkGeneratorStructureState.createForFlat(Terrain.gen.state, SEED, ChunkPos.ZERO, Terrain.gen.generator.getBiomeSource(), sets);
            if (Villages.state.possibleStructureSets().size() != SETS.size()) throw new IllegalStateException("结构集没启用全：" + Villages.state.possibleStructureSets());
            Terrain.holderLevel = Terrain.holderLevel();
            Terrain.manager = new StructureManager(Terrain.holderLevel, new WorldOptions(SEED, true, false), null);
            export(out);
        } catch (Throwable e) {
            e.printStackTrace();
            code = 1;
        } finally {
            // 先放开存档目录的锁文件，才删得掉
            if (Terrain.access != null) Terrain.access.close();
            try (var walk = Files.walk(tmp)) { walk.sorted(Comparator.reverseOrder()).forEach(f -> f.toFile().delete()); } catch (IOException e) { }
            System.exit(code);
        }
    }
}
