// 在原版 26.3 的世界生成里只开 minecraft:villages 一个结构集真跑一遍，导出村庄的对照数据
// （openspec 变更 vanilla-extra-villages，design.md D7）。
// 只导出事实数据：坐标、方块状态名、包围盒、战利品表的名字和种子、计数；不导出模板内容。
// 输出在 mods/vanilla_extra/tests/data/villages-vanilla/，读它的是 mods/vanilla_extra/tests/scenario/jar_villages.rs。
//
// 重新导出（在仓库根目录；要官方 26.3 jar 和 libraries、JDK 25）：
//   pwsh tools/结构导出/导出村庄.ps1 -Jdk <JDK 25 目录>
// 和同目录的 Terrain.java、tools/地形导出/Gen.java、tools/地物导出/Region.java、tools/地物导出/Dump.java 一起编。
//
// 种子 12345，主世界，噪声设置和 Terrain.java 一样（minecraft:overworld 的底层取法），不装任何数据包。
//
// 照的是 26.3 的哪几段（加载、地形、结构那一段的写法都用 Terrain.java 的，见它的文件头）：
// - 起点：真的调 ChunkGenerator.createStructures。原版一片 34×34 个区块里最多一个村庄，位置用原版的
//   RandomSpreadStructurePlacement.getPotentialStructureChunk 问，不逐个区块试。
// - 方块：ChunkGenerator.applyBiomeDecoration 里结构那一段，每个步骤都跑，不放群系的地物（Terrain.placeStructures）。
//   地物片（FeaturePoolElement.place）是原版自己放的，会写到邻居区块里。
// - 一格是地物片写的还是模板写的：每次写方块时看调用栈里有没有 FeaturePoolElement，记最后一次写的。
// - 战利品种子：原版 StructureTemplate.placeInWorld 自己用 random.nextLong() 取、写进数据、由 RandomizableContainer 读进去的，
//   这里从造出来的方块实体上读（getLootTable、getLootTableSeed），没有自己另算。没有物品的组件不影响读这两项。
// - 区块的先后：地物片看得见邻居已经放好的东西，也会伸进邻居，所以原版一个区块的样子和周围哪个区块先装饰有关。
//   这里把周围 5×5 的 25 个区块的结构那一段都跑完，换四种先后（中间那个最先或最后，其余的从前往后或从后往前），
//   几种结果都导出来；绝大多数格子只有一种。
// - 模板片和地物片的先后：另外跑一种不照原版的（先写完全部模板片，Land.templatesFirst），找出和原版不一样的区块，挑两个导出（COVERED）。
//   `-count` 只数附近的村庄里有多少这样的，不导出。
//
// 文件格式见输出目录的 说明.md（也是这里写的）。
import java.io.*;
import java.nio.file.*;
import java.util.*;
import java.util.function.ToIntFunction;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.RandomizableContainer;
import net.minecraft.world.level.*;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.placement.RandomSpreadStructurePlacement;
import net.minecraft.world.level.levelgen.structure.pools.*;

public class Villages {
    static final long SEED = Terrain.SEED;
    static final String SET = "minecraft:villages";
    static final List<String> TYPES = List.of("plains", "desert", "savanna", "snowy", "taiga");
    /** 起点清单的范围：第几片（34×34 个区块一片），x、z 都在 [−NEAR, NEAR]。 */
    static final int NEAR = 5;
    /** 找各种村庄最远找到第几圈。 */
    static final int FAR = 40;
    /** 起点周围多少个区块算好起点：村庄伸出去不到 8 个区块，周围三圈地形，再加引用看的 8 个区块。 */
    static final int AROUND = 20;

    static ChunkGeneratorStructureState state;
    static RandomSpreadStructurePlacement placement;
    static final StructureManager NONE = new StructureManager(null, null, null);

    // ---------- 文本 ----------

    static String element(StructurePoolElement e) {
        if (e instanceof LegacySinglePoolElement l) return "legacy:" + l.getTemplateLocation();
        if (e instanceof SinglePoolElement s) return "single:" + s.getTemplateLocation();
        if (e instanceof FeaturePoolElement f) return "feature:" + feature(f);
        throw new IllegalStateException("村庄里没想到会有的元素：" + e);
    }

    static String feature(FeaturePoolElement e) {
        try {
            var f = FeaturePoolElement.class.getDeclaredField("feature");
            f.setAccessible(true);
            return ((Holder<?>) f.get(e)).unwrapKey().orElseThrow().identifier().toString();
        } catch (ReflectiveOperationException x) {
            throw new IllegalStateException(x);
        }
    }

    /** 一片一行，同 Terrain.piece。 */
    static String piece(PoolElementStructurePiece p) {
        StringBuilder b = new StringBuilder(element(p.getElement()) + "|" + Terrain.p3(p.getPosition()) + "|" + p.getRotation().getSerializedName() + "|" + Terrain.box(p.getBoundingBox()) + "|" + p.getGroundLevelDelta() + "|");
        for (JigsawJunction j : p.getJunctions()) b.append(j.getSourceX() + "," + j.getSourceGroundY() + "," + j.getSourceZ() + "," + j.getDeltaY() + "," + j.getDestProjection().getName() + ";");
        return b.toString();
    }

    static String words(BlockPos p) { return p.getX() + " " + p.getY() + " " + p.getZ(); }

    // ---------- 找村庄 ----------

    /** 一个村庄。 */
    record Village(Terrain.Start start) {
        String type() { return start.id().substring("minecraft:village_".length()); }
        boolean zombie() { return element(start.pieces().get(0).getElement()).contains("/zombie/"); }
        long far() { return (long) start.cx() * start.cx() + (long) start.cz() * start.cz(); }
        String name() { return start.id() + "@" + start.cx() + "," + start.cz(); }
    }

    static ProtoChunk starts(int cx, int cz) {
        return Terrain.holders.computeIfAbsent(ChunkPos.pack(cx, cz), k -> {
            ProtoChunk c = Terrain.gen.emptyChunk(cx, cz);
            Terrain.gen.generator.createStructures(Gen.world, state, NONE, c, Terrain.templates, Level.OVERWORLD);
            return c;
        });
    }

    /** 第 (rx, rz) 片里的村庄；群系不对的没有。 */
    static Optional<Village> village(int rx, int rz) {
        ChunkPos at = placement.getPotentialStructureChunk(SEED, rx * placement.spacing(), rz * placement.spacing());
        ProtoChunk c = starts(at.x(), at.z());
        for (var e : c.getAllStarts().entrySet())
            if (e.getValue().isValid()) return Optional.of(new Village(new Terrain.Start(Terrain.id(e.getKey()), at.x(), at.z(), e.getValue())));
        return Optional.empty();
    }

    // ---------- 跑结构那一段 ----------

    static final StackWalker STACK = StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE);

    /** Region.before，另外记下每一格最后是谁写的、第几次写。 */
    static class Writes extends LinkedHashMap<BlockPos, BlockState> {
        /** 最后由地物片写的格子。 */
        final Set<BlockPos> feature = new HashSet<>();
        final Map<BlockPos, Integer> when = new HashMap<>();
        /** 地物片第一次写方块是第几次写；没有是最大值。 */
        int firstFeature = Integer.MAX_VALUE;
        /** 地物片写过、后来又被同一个区块的模板片写掉的次数（design.md D2 说的那种差别）。 */
        int covered = 0;
        /** 这样被盖掉的格子：盖掉以前地物片写的状态。 */
        final Map<BlockPos, BlockState> over = new HashMap<>();
        int n = 0;

        @Override public BlockState putIfAbsent(BlockPos p, BlockState s) {
            boolean f = STACK.walk(w -> w.anyMatch(x -> x.getDeclaringClass() == FeaturePoolElement.class));
            if (f) { feature.add(p); firstFeature = Math.min(firstFeature, n); }
            else if (feature.remove(p)) { covered++; over.put(p, s); }
            when.put(p, n++);
            return super.putIfAbsent(p, s);
        }
    }

    /** 一个村庄周围的地形（Beardifier 改过，没写结构方块），留着反复用：每次跑完都放回原样。 */
    static class Land {
        final Map<Long, ProtoChunk> chunks = new HashMap<>();

        ProtoChunk chunk(int cx, int cz) { return chunks.computeIfAbsent(ChunkPos.pack(cx, cz), k -> Terrain.terrain(cx, cz, true)); }
        BlockState block(BlockPos p) { return chunk(p.getX() >> 4, p.getZ() >> 4).getBlockState(p); }

        /** 跑 (cx, cz) 的结构那一段，每个步骤都跑。 */
        Region run(int cx, int cz) throws Exception {
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) chunk(cx + dx, cz + dz);
            Region level = Terrain.region(chunks, cx, cz);
            level.before = new Writes();
            WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            long seed = Terrain.decorationSeed(random, cx, cz);
            for (int step = 0; step < GenerationStep.Decoration.values().length; step++) Terrain.placeStructures(level, chunk(cx, cz), random, seed, step, null);
            return level;
        }

        /**
         * 故意不照原版的先后：先写完 (cx, cz) 的全部模板片，`features` 时再照片的先后走一遍，地物片放地物、模板片给它的每个容器取一个种子。
         * 用的都是原版的代码和随机数，只换了先后。写模板时给的随机数只会数数（1、2、3…），容器里记下的是第几个，真的种子是 `seeds` 的第几个。
         */
        Region templatesFirst(int cx, int cz, boolean features, List<Long> seeds) throws Exception {
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) chunk(cx + dx, cz + dz);
            Region level = Terrain.region(chunks, cx, cz);
            level.before = new Writes();
            BoundingBox area = Terrain.writable(chunk(cx, cz));
            long[] n = {0};
            RandomSource count = (RandomSource) java.lang.reflect.Proxy.newProxyInstance(Villages.class.getClassLoader(), new Class<?>[]{RandomSource.class}, (o, m, a) -> {
                if (!m.getName().equals("nextLong")) throw new IllegalStateException("模板片除了种子还用了随机数：" + m);
                return ++n[0];
            });
            Deque<Integer> drawn = new ArrayDeque<>();
            WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
            long seed = Terrain.decorationSeed(random, cx, cz);
            for (boolean first : features ? new boolean[]{true, false} : new boolean[]{true}) for (int step = 0; step < GenerationStep.Decoration.values().length; step++) {
                int index = 0;
                for (Structure structure : Terrain.byStep.getOrDefault(step, List.of())) {
                    random.setFeatureSeed(seed, index++, step);
                    for (StructureStart start : Terrain.manager.startsForStructure(cx, cz, structure)) {
                        // 照 StructureStart.placeInChunk
                        BoundingBox box = start.getPieces().get(0).getBoundingBox();
                        BlockPos reference = new BlockPos(box.getCenter().getX(), box.minY(), box.getCenter().getZ());
                        for (StructurePiece q : start.getPieces()) {
                            if (!q.getBoundingBox().intersects(area)) continue;
                            boolean feature = ((PoolElementStructurePiece) q).getElement() instanceof FeaturePoolElement;
                            if (first && !feature) {
                                long had = n[0];
                                q.postProcess(level, Terrain.manager, Terrain.gen.generator, count, area, new ChunkPos(cx, cz), reference);
                                drawn.add((int) (n[0] - had));
                            } else if (!first && feature) {
                                q.postProcess(level, Terrain.manager, Terrain.gen.generator, random, area, new ChunkPos(cx, cz), reference);
                            } else if (!first) {
                                for (int k = drawn.remove(); k > 0; k--) seeds.add(random.nextLong());
                            }
                        }
                    }
                }
            }
            return level;
        }

        /** 放回原样：先去掉方块实体，再放回原来的方块。 */
        void undo(Region r) {
            for (var e : r.before.entrySet()) {
                BlockPos p = e.getKey();
                ProtoChunk c = chunk(p.getX() >> 4, p.getZ() >> 4);
                c.removeBlockEntity(p);
                c.setBlockState(p, e.getValue(), 0);
            }
        }
    }

    /** 方块和高度图，查有没有放回原样。 */
    static int print(ProtoChunk c) {
        int h = Arrays.hashCode(Arrays.stream(snapshot(c)).mapToInt(net.minecraft.world.level.block.Block::getId).toArray());
        for (Heightmap.Types t : Heightmap.Types.values()) for (int i = 0; i < 256; i++) h = h * 31 + c.getHeight(t, i & 15, i >> 4);
        return h;
    }

    /** 一个容器：位置、`种类 战利品表 在不在地物片后面`、种子。 */
    record Box(BlockPos pos, String what, long seed) {}

    static List<Box> boxes(Region level, int cx, int cz) {
        List<Box> out = new ArrayList<>();
        Writes w = (Writes) level.before;
        for (BlockPos p : new TreeSet<>(w.keySet())) {
            if (!home(p, cx, cz) || !(level.getBlockEntity(p) instanceof RandomizableContainer c)) continue;
            String table = c.getLootTable() == null ? "-" : c.getLootTable().identifier().toString();
            out.add(new Box(p, BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(((BlockEntity) c).getType()) + " " + table + " " + (w.when.get(p) > w.firstFeature ? 1 : 0), c.getLootTableSeed()));
        }
        return out;
    }

    static boolean home(BlockPos p, int cx, int cz) { return p.getX() >> 4 == cx && p.getZ() >> 4 == cz; }

    /** 照一种先后跑一串区块的结果。 */
    record Result(Map<BlockPos, BlockState> last, Map<BlockPos, BlockState> own, Writes writes, List<Box> boxes, List<String> tiles) {
        BlockState at(Land land, BlockPos p) { BlockState s = last.get(p); return s != null ? s : land.block(p); }
    }

    /** 区块的第三项：只写模板片；先写完模板片再放地物片（{@link Land#templatesFirst}）。没有第三项的照原版。 */
    static final int ONLY_TEMPLATES = 1, TEMPLATES_FIRST = 2;

    /** 照 `order` 的先后跑，跑完放回原样。own 是 (cx, cz) 自己刚跑完时它写的格子，last 是全部跑完以后写过的全部格子。 */
    static Result sequence(Land land, int cx, int cz, List<int[]> order) throws Exception {
        int before = print(land.chunk(cx, cz));
        List<Region> done = new ArrayList<>();
        Map<BlockPos, BlockState> last = new HashMap<>(), own = new HashMap<>();
        Writes writes = null;
        List<Box> boxes = null;
        List<String> tiles = new ArrayList<>();
        for (int[] c : order) {
            List<Long> seeds = new ArrayList<>();
            Region r = c.length < 3 ? land.run(c[0], c[1]) : land.templatesFirst(c[0], c[1], c[2] == TEMPLATES_FIRST, seeds);
            done.add(r);
            if (c[0] != cx || c[1] != cz) continue;
            writes = (Writes) r.before;
            boxes = boxes(r, cx, cz);
            if (c.length == 3) boxes = boxes.stream().map(b -> b.seed == 0 ? b : new Box(b.pos, b.what, seeds.get((int) b.seed - 1))).toList();
            for (BlockPos p : new TreeSet<>(writes.keySet())) {
                own.put(p, r.getBlockState(p));
                BlockEntity be = home(p, cx, cz) ? r.getBlockEntity(p) : null;
                if (be != null) tiles.add(words(p) + " " + BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(be.getType()) + " " + (writes.feature.contains(p) ? 1 : 0));
            }
        }
        for (Region r : done) for (BlockPos p : r.before.keySet()) last.put(p, land.block(p));
        for (int i = done.size() - 1; i >= 0; i--) land.undo(done.get(i));
        if (print(land.chunk(cx, cz)) != before) throw new IllegalStateException("区块 " + cx + " " + cz + " 没放回原样");
        return new Result(last, own, writes, boxes, tiles);
    }

    static Result alone(Land land, int cx, int cz) throws Exception { return sequence(land, cx, cz, List.of(new int[]{cx, cz})); }

    /** 周围 5×5 的结构那一段都跑完，四种先后。 */
    static List<Result> orders(Land land, int cx, int cz) throws Exception {
        List<int[]> around = new ArrayList<>();
        for (int dz = -2; dz <= 2; dz++) for (int dx = -2; dx <= 2; dx++) if (dx != 0 || dz != 0) around.add(new int[]{cx + dx, cz + dz});
        List<Result> out = new ArrayList<>();
        for (List<int[]> l : List.of(around, around.reversed())) {
            List<int[]> first = new ArrayList<>(l), last = new ArrayList<>(l);
            first.add(0, new int[]{cx, cz});
            last.add(new int[]{cx, cz});
            out.add(sequence(land, cx, cz, first));
            out.add(sequence(land, cx, cz, last));
        }
        return out;
    }

    // ---------- 模板片全写在地物片前面会怎样（design.md D2） ----------

    /**
     * 周围 8 个区块的模板片都写好以后跑 (cx, cz)，和原版比。`mode` 是 TEMPLATES_FIRST，或者 0：这个区块照原版的先后。
     * cells：这个区块自己写的、原版哪一种先后都不会有的格子，和这样跑出来的状态；邻居的地物片动过的格子不算。
     * seeds：种子是原版哪一种先后都不会有的容器，和这样跑出来的种子。
     */
    record Other(Map<BlockPos, BlockState> cells, Map<BlockPos, Long> seeds) {
        boolean same() { return cells.isEmpty() && seeds.isEmpty(); }
    }

    static Other other(Land land, int cx, int cz, int mode, Result own, List<Result> all) throws Exception {
        List<int[]> order = new ArrayList<>();
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) if (dx != 0 || dz != 0) order.add(new int[]{cx + dx, cz + dz, ONLY_TEMPLATES});
        order.add(mode == 0 ? new int[]{cx, cz} : new int[]{cx, cz, mode});
        Result r = sequence(land, cx, cz, order);
        Map<BlockPos, BlockState> cells = new TreeMap<>();
        Set<BlockPos> wrote = new HashSet<>(r.own.keySet());
        wrote.addAll(own.own.keySet());
        for (BlockPos p : wrote) {
            // 原版各种先后都一样的才比
            BlockState s = own.at(land, p);
            if (all.stream().allMatch(x -> x.at(land, p) == s) && r.at(land, p) != s) cells.put(p, r.at(land, p));
        }
        Map<BlockPos, Long> seeds = new TreeMap<>();
        for (int i = 0; i < own.boxes.size(); i++) {
            if (r.boxes.size() != own.boxes.size() || !r.boxes.get(i).pos.equals(own.boxes.get(i).pos)) throw new IllegalStateException("容器不一样：" + cx + " " + cz);
            int k = i;
            long seed = r.boxes.get(i).seed;
            if (seed != own.boxes.get(i).seed && all.stream().noneMatch(x -> x.boxes.get(k).seed == seed)) seeds.put(r.boxes.get(i).pos, seed);
        }
        return new Other(cells, seeds);
    }

    /** 逐个村庄数：有多少个有"模板片盖掉地物片"的区块，其中先写完模板片会和原版不一样的有多少。只打印，结果写在 说明.md。 */
    static void count(List<Village> all) throws Exception {
        int covered = 0, differ = 0, cells = 0, seeds = 0, chunks = 0, chunksDiffer = 0, plain = 0, plainDiffer = 0, fixedDiffer = 0;
        for (Village v : all) {
            Land land = new Land();
            boolean any = false, bad = false, badCells = false, badSeeds = false;
            for (Stats s : survey(land, v)) {
                if (s.pile() + s.plant() == 0) continue;
                Result own = alone(land, s.cx(), s.cz());
                List<Result> vanilla = orders(land, s.cx(), s.cz());
                Other o = other(land, s.cx(), s.cz(), TEMPLATES_FIRST, own, vanilla);
                Other fixed = other(land, s.cx(), s.cz(), 0, own, vanilla);
                if (!fixed.same()) {
                    fixedDiffer++;
                    Set<BlockPos> wrote = new HashSet<>();
                    for (Result r : vanilla) wrote.addAll(r.own.keySet());
                    long unsure = wrote.stream().filter(p -> vanilla.stream().map(r -> r.at(land, p)).distinct().count() > 1).count();
                    System.err.println("  照原版的先后、只看得见邻居的模板片也不一样（原版自己和先后有关的 " + unsure + " 格）：" + s.cx() + " " + s.cz() + " " + fixed);
                }
                if (s.covered() == 0) {
                    plain++;
                    if (!o.same()) { plainDiffer++; System.err.println("  没有盖掉也不一样：" + s.cx() + " " + s.cz() + " " + o); }
                    continue;
                }
                any = true;
                chunks++;
                if (!o.same()) chunksDiffer++;
                bad |= !o.same();
                badCells |= !o.cells.isEmpty();
                badSeeds |= !o.seeds.isEmpty();
                System.err.println("  盖掉 " + s.covered() + " 格：" + v.name() + " 区块 " + s.cx() + " " + s.cz() + "，容器 " + s.loot() + "（后面的 " + s.lootAfter() + "），不一样的方块 " + o.cells.size()
                    + "（写到外面的 " + o.cells.keySet().stream().filter(p -> !home(p, s.cx(), s.cz())).count() + "），不一样的种子 " + o.seeds.size());
            }
            if (any) covered++;
            if (bad) differ++;
            if (badCells) cells++;
            if (badSeeds) seeds++;
        }
        System.err.println("村庄 " + all.size() + "，有盖掉的 " + covered + "，其中先写完模板片会不一样的 " + differ + "（方块不一样的 " + cells + "，种子不一样的 " + seeds + "）；有盖掉的区块 " + chunks + "，不一样的 " + chunksDiffer
            + "；有地物片、没有盖掉的区块 " + plain + "，不一样的 " + plainDiffer + "；照原版先后、只看得见邻居模板片而不一样的区块 " + fixedDiffer);
    }

    // ---------- 挑区块 ----------

    /**
     * 模板片盖掉地物片写的方块、先写完模板片会连战利品种子都和原版不一样的区块：起点区块 x、z，区块 x、z。
     * 从 `-count` 数出来的里面挑的（(322, 16) 也是，但那里原版的种子就和区块的先后有关，不用）；导出时重新核对，不成立就报错。
     */
    static final int[][] COVERED = {{40, -203, 40, -203}, {39, 309, 37, 309}};

    static Picked covered(Village v, int cx, int cz) throws Exception {
        Land land = new Land();
        List<Stats> s = survey(land, v);
        Result own = alone(land, cx, cz);
        Other o = other(land, cx, cz, TEMPLATES_FIRST, own, orders(land, cx, cz));
        if (own.writes.over.isEmpty() || o.cells.isEmpty() || o.seeds.isEmpty()) throw new IllegalStateException("区块 " + cx + " " + cz + " 测不出先写完模板片的差别：盖掉 " + own.writes.over.size() + " 格，" + o);
        String why = "模板片盖掉地物片写的 " + own.writes.over.size() + " 格，先写完模板片会有 " + o.cells.size() + " 格方块、" + o.seeds.size() + " 个种子不一样";
        return new Picked(land, Map.of(ChunkPos.pack(cx, cz), why), s.stream().filter(x -> x.loot() > 0).toList());
    }

    /** 一个区块里有些什么，挑区块用。 */
    record Stats(int cx, int cz, int loot, int lootAfter, int pile, int plant, int spill, int water, int soaked, int cobweb, int covered, boolean center) {}

    static Stats stats(Land land, Village v, int cx, int cz) throws Exception {
        Result r = alone(land, cx, cz);
        List<Box> boxes = r.boxes.stream().filter(b -> !b.what.contains(" - ")).toList();
        int spill = 0, water = 0, soaked = 0, web = 0;
        for (var e : r.own.entrySet()) {
            if (!home(e.getKey(), cx, cz)) { spill++; continue; }
            if (e.getValue().is(Blocks.COBWEB)) web++;
            if (r.writes.feature.contains(e.getKey())) continue;
            boolean in = r.writes.get(e.getKey()).getFluidState().isSource(), near = in;
            for (Direction d : List.of(Direction.UP, Direction.NORTH, Direction.EAST, Direction.SOUTH, Direction.WEST)) near |= land.block(e.getKey().relative(d)).getFluidState().isSource();
            if (in) water++;
            // 写完含水，原来这一格或者旁边是水源：放的时候含进去的，不是模板里就含水的
            if (near && e.getValue().getValueOrElse(BlockStateProperties.WATERLOGGED, false)) soaked++;
        }
        int pile = 0, plant = 0;
        for (var q : v.start().pieces()) {
            if (!(q.getElement() instanceof FeaturePoolElement f) || !home(q.getPosition(), cx, cz)) continue;
            if (feature(f).startsWith("minecraft:pile_")) pile++; else plant++;
        }
        // 没写出方块的不算
        if (r.writes.firstFeature == Integer.MAX_VALUE) pile = plant = 0;
        BlockPos c = v.start().pieces().get(0).getBoundingBox().getCenter();
        return new Stats(cx, cz, boxes.size(), (int) boxes.stream().filter(b -> b.what.endsWith(" 1")).count(), pile, plant, spill, water, soaked, web, r.writes.covered, home(c, cx, cz));
    }

    /** 一个村庄碰到的全部区块。 */
    static List<Stats> survey(Land land, Village v) throws Exception {
        int x0 = v.start().cx(), z0 = v.start().cz();
        for (int dz = -AROUND; dz <= AROUND; dz++) for (int dx = -AROUND; dx <= AROUND; dx++) starts(x0 + dx, z0 + dz);
        TreeSet<Long> at = new TreeSet<>(Comparator.<Long>comparingInt(k -> ChunkPos.getX(k)).thenComparingInt(k -> ChunkPos.getZ(k)));
        for (var p : v.start().pieces()) {
            BoundingBox b = p.getBoundingBox();
            for (int cx = b.minX() >> 4; cx <= b.maxX() >> 4; cx++) for (int cz = b.minZ() >> 4; cz <= b.maxZ() >> 4; cz++)
                if (Math.abs(cx - x0) <= 8 && Math.abs(cz - z0) <= 8) at.add(ChunkPos.pack(cx, cz));
        }
        List<Stats> out = new ArrayList<>();
        for (long k : at) out.add(stats(land, v, ChunkPos.getX(k), ChunkPos.getZ(k)));
        ToIntFunction<ToIntFunction<Stats>> sum = f -> out.stream().mapToInt(f).sum();
        System.err.println(v.name() + "（" + element(v.start().pieces().get(0).getElement()) + "）：区块 " + out.size() + "，战利品容器 " + sum.applyAsInt(Stats::loot) + "（排在地物片后面的 " + sum.applyAsInt(Stats::lootAfter)
            + "），堆 " + sum.applyAsInt(Stats::pile) + "，花草树 " + sum.applyAsInt(Stats::plant) + "，写到邻居里 " + sum.applyAsInt(Stats::spill) + " 格，模板写在水里 " + sum.applyAsInt(Stats::water) + " 格、其中含水的 " + sum.applyAsInt(Stats::soaked)
            + " 格，蜘蛛网 " + sum.applyAsInt(Stats::cobweb) + "，模板盖掉地物片 " + sum.applyAsInt(Stats::covered) + " 格");
        return out;
    }

    /** 挑中的区块：区块 → 为什么。每一样东西，挑中的里还没有时才另挑一个最多的。 */
    static Map<Long, String> pick(List<Stats> all, boolean zombie) {
        Map<String, ToIntFunction<Stats>> want = new LinkedHashMap<>();
        want.put("排在地物片后面的战利品容器", Stats::lootAfter);
        want.put("战利品容器", Stats::loot);
        want.put("模板片写在水里的格子", Stats::water);
        want.put("地物片：堆", Stats::pile);
        want.put("地物片：花草树", Stats::plant);
        want.put("地物片写到邻居里", Stats::spill);
        want.put("放的时候含水的方块", Stats::soaked);
        if (zombie) want.put("蜘蛛网", Stats::cobweb);
        want.put("村中心", s -> s.center() ? 1 : 0);
        LinkedHashSet<Stats> picked = new LinkedHashSet<>();
        for (var w : want.values()) {
            if (picked.stream().anyMatch(s -> w.applyAsInt(s) > 0)) continue;
            Stats best = null;
            for (Stats s : all) if (w.applyAsInt(s) > (best == null ? 0 : w.applyAsInt(best))) best = s;
            if (best != null) picked.add(best);
        }
        Map<Long, String> out = new LinkedHashMap<>();
        for (Stats s : picked) out.put(ChunkPos.pack(s.cx(), s.cz()), want.entrySet().stream().filter(e -> e.getValue().applyAsInt(s) > 0).map(e -> e.getKey() + (e.getKey().equals("村中心") ? "" : " " + e.getValue().applyAsInt(s))).collect(Collectors.joining("，")));
        return out;
    }

    /** 一个挑中的村庄：地形、导出方块的区块（和为什么）、有战利品容器的区块。 */
    record Picked(Land land, Map<Long, String> chunks, List<Stats> loot) {}

    // ---------- 一个区块的输出 ----------

    static BlockState[] snapshot(ProtoChunk c) {
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        int rows = Terrain.MAX_Y - Terrain.MIN_Y + 1;
        BlockState[] out = new BlockState[256 * rows];
        for (int i = 0; i < 256; i++) for (int y = 0; y < rows; y++) out[i * rows + y] = Terrain.at(c, p, i, y + Terrain.MIN_Y);
        return out;
    }

    static int index(int i, int y) { return i * (Terrain.MAX_Y - Terrain.MIN_Y + 1) + y - Terrain.MIN_Y; }

    static BlockPos pos(int cx, int cz, int i, int y) { return new BlockPos(cx * 16 + (i & 15), y, cz * 16 + (i >> 4)); }

    static void lines(StringBuilder out, String name, List<String> l) {
        out.append(name).append(' ').append(l.size()).append('\n');
        l.forEach(x -> out.append(x).append('\n'));
    }

    static String chunk(Village v, Land land, int cx, int cz, String why) throws Exception {
        return chunk(v, land, cx, cz, why, null);
    }

    /** 城市核对整座的段哈希时，逐格结果也取生成整座后的同一次快照。 */
    static String chunk(Village v, Land land, int cx, int cz, String why, Map<BlockPos, BlockState> whole) throws Exception {
        Terrain.Palette pal = new Terrain.Palette();
        StringBuilder body = new StringBuilder();
        ProtoChunk bare = Terrain.terrain(cx, cz, false);
        Terrain.whole(body, pal, bare);
        BlockState[] plain = snapshot(bare), beard = snapshot(land.chunk(cx, cz));
        int nb = Terrain.cells(body, pal, "beard", (i, y) -> beard[index(i, y)] != plain[index(i, y)] ? beard[index(i, y)] : null);
        // 只跑自己的
        Result own = alone(land, cx, cz);
        Set<BlockPos> feature = own.writes.feature;
        int np = Terrain.cells(body, pal, "placed", (i, y) -> feature.contains(pos(cx, cz, i, y)) ? null : own.own.get(pos(cx, cz, i, y)));
        int nf = Terrain.cells(body, pal, "feature", (i, y) -> feature.contains(pos(cx, cz, i, y)) ? own.own.get(pos(cx, cz, i, y)) : null);
        // 周围的也跑，四种先后
        List<Result> all = orders(land, cx, cz);
        TreeSet<BlockPos> inside = new TreeSet<>(), outside = new TreeSet<>();
        for (Result r : all) {
            for (BlockPos p : r.last.keySet()) if (home(p, cx, cz)) inside.add(p);
            for (BlockPos p : r.own.keySet()) if (!home(p, cx, cz)) outside.add(p);
        }
        for (BlockPos p : own.own.keySet()) if (!home(p, cx, cz)) {
            if (!feature.contains(p)) throw new IllegalStateException("模板写到了区块外面 " + p);
            outside.add(p);
        }
        int unsure = 0;
        List<String> around = new ArrayList<>(), spill = new ArrayList<>();
        if (whole != null) for (BlockPos p : whole.keySet()) if (home(p, cx, cz)) inside.add(p);
        for (BlockPos p : inside) {
            Set<BlockState> ends = new LinkedHashSet<>();
            if (whole != null) ends.add(whole.getOrDefault(p, land.block(p)));
            else for (Result r : all) ends.add(r.at(land, p));
            if (ends.equals(Set.of(own.at(land, p)))) continue;
            if (ends.size() > 1) unsure++;
            around.add(words(p) + ends.stream().map(s -> " " + pal.of(s)).collect(Collectors.joining()));
        }
        for (BlockPos p : outside) {
            Set<BlockState> ends = new LinkedHashSet<>();
            for (Result r : all) ends.add(r.at(land, p));
            if (ends.size() > 1) unsure++;
            BlockState s = own.own.get(p);
            spill.add(words(p) + " " + (s == null ? "-" : pal.of(s)) + ends.stream().map(e -> " " + pal.of(e)).collect(Collectors.joining()));
        }
        lines(body, "spill", spill);
        lines(body, "around", around);
        lines(body, "blockentity", own.tiles);
        if (!own.writes.over.isEmpty()) {
            Other o = other(land, cx, cz, TEMPLATES_FIRST, own, all);
            lines(body, "covered", new TreeMap<>(own.writes.over).entrySet().stream().map(e -> words(e.getKey()) + " " + pal.of(e.getValue())).toList());
            lines(body, "first", o.cells.entrySet().stream().map(e -> words(e.getKey()) + " " + pal.of(e.getValue())).toList());
            lines(body, "firstseed", o.seeds.entrySet().stream().map(e -> words(e.getKey()) + " " + e.getValue()).toList());
        }
        System.err.println("  区块 " + cx + " " + cz + "（" + why + "）：Beardifier 改了 " + nb + " 格，模板写了 " + np + " 格，地物片写了 " + nf + " 格，写到邻居里 " + spill.size()
            + " 格，方块实体 " + own.tiles.size() + "，周围也跑了以后不同的 " + around.size() + " 格，和先后有关的 " + unsure + " 格，状态 " + pal.names.size() + " 种");
        return "chunk " + cx + " " + cz + " " + v.name() + "：" + why + "\npalette " + String.join(" ", pal.names) + "\n" + body + "end\n";
    }

    /** applyBiomeDecoration 全文（群系的地物也放，跳过引擎不做的地下地物）跑完以后这个区块里的容器。 */
    static List<Box> decorated(Land land, int cx, int cz) throws Exception {
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) land.chunk(cx + dx, cz + dz);
        Region level = Terrain.region(land.chunks, cx, cz);
        level.before = new Writes();
        Terrain.decorate(level, land.chunk(cx, cz), Dump.order(Terrain.gen));
        List<Box> out = boxes(level, cx, cz);
        land.undo(level);
        return out;
    }

    /** 一个区块里的容器，一行一个。种子照只跑自己、四种先后、群系的地物也放，不同的都写出来。 */
    static List<String> loot(Village v, Land land, int cx, int cz) throws Exception {
        List<List<Box>> all = new ArrayList<>(List.of(alone(land, cx, cz).boxes));
        for (Result r : orders(land, cx, cz)) all.add(r.boxes);
        all.add(decorated(land, cx, cz));
        List<Box> own = all.get(0);
        List<String> out = new ArrayList<>();
        for (int i = 0; i < own.size(); i++) {
            Set<Long> seeds = new LinkedHashSet<>();
            for (List<Box> l : all) {
                if (l.size() != own.size() || !l.get(i).pos.equals(own.get(i).pos)) throw new IllegalStateException("容器和先后有关：" + cx + " " + cz);
                seeds.add(l.get(i).seed);
            }
            out.add(v.name() + " " + cx + " " + cz + " " + words(own.get(i).pos) + " " + own.get(i).what + seeds.stream().map(s -> " " + s).collect(Collectors.joining()));
        }
        return out;
    }

    // ---------- ----------

    static final String README = """
        # 原版 26.3 村庄的对照数据

        `tools/结构导出/Villages.java` 导出的，不要手改。在原版 26.3 的世界生成里只开 `minecraft:villages` 一个结构集真跑出来的结果，
        读它的是 `mods/vanilla_extra/tests/scenario/jar_villages.rs`。只有事实数据（坐标、方块状态名、包围盒、战利品表的名字和种子、计数）。

        - 原版版本 26.3，种子 12345，主世界，噪声设置是 `minecraft:overworld` 的底层取法（去掉洞穴、含水层、矿脉，和引擎的原版地形同一种取法），不装数据包。
        - 重新导出（仓库根目录，要官方 26.3 jar 和 libraries、JDK 25）：`pwsh tools/结构导出/导出村庄.ps1 -Jdk <JDK 25 目录>`。
        - 照的是原版哪几段代码，见 `Villages.java` 的文件头。

        "结构那一段"是 `applyBiomeDecoration` 里放结构的部分，每个步骤都跑，不放群系的地物。地物片看得见邻居已经放好的东西，也会伸进邻居，
        所以原版的结果和区块装饰的先后有关：下面说的"四种先后"是周围 5×5 个区块都跑完，中间那个最先或最后、其余的从前往后或从后往前。

        方块状态的写法：`id[属性=值,…]`，属性照原版 `StateDefinition` 的次序全部写出，没有属性的不写方括号。

        ## near.txt

        原点附近的全部村庄。原版一片 34×34 个区块里最多一个，这里是片 x、z 都在 −5..=5 的 121 片，一片一行，按片的 x、z 排：

        ```
        <片 x> <片 z> <可能的起点区块 x> <z> -                                    这一片没有（群系不对）
        <片 x> <片 z> <起点区块 x> <z> <结构 id> <起点那一片的元素> <包围盒> <片数>
        ```

        ## starts.txt

        挑出来导出方块的几个村庄，五种各取离原点最近的一个（不算僵尸村庄），再取最近的一个僵尸村庄（起点池抽到 `/zombie/` 的）；
        里面有盖在水面上的片，但没有一格是放的时候含进水的：离原点最近的 156 个村庄里一格都没有（2026-12-30 逐个跑过；
        同一个办法把一个村中心淹掉再跑，104 格能含水的全都含水，所以不是导出器的问题）。含水要另外的数据来测。

        最后两个（taiga@40,-203 和 plains@39,309）是另外挑的，各导出一个区块：那里后面的模板片盖掉了前面地物片写的方块，
        "先写完全部模板片、再照片的先后放地物片和取容器的种子"会和原版不一样，方块和战利品种子都不一样（design.md D2），
        用来守住"模板片和地物片照片的先后交错着写"。是真的那样跑过比出来的：周围 8 个区块的模板片先写好，两种先后都用原版的代码和随机数。
        同样 156 个村庄里（2026-12-30，`导出村庄.ps1 -Count`）：

        - 51 个有模板片盖掉地物片的区块（一共 63 个区块）。其中 39 个先写完模板片会和原版不一样（48 个区块），39 个都有方块不一样，5 个还有种子不一样。
        - 没有盖掉、但有地物片的 1030 个区块里，也有 100 个不一样：地物片还没写的地方，后面的模板片先写上了，它看得见。
        - 比的时候，原版四种先后结果不同的格子不算。这两个区块是种子不一样的 5 个里挑的，离原点最近的一个和盖掉最多的一个（27 格）。

        ```
        @结构 id|起点区块 x,z|包围盒 minX,minY,minZ,maxX,maxY,maxZ|片数
        元素|位置 x,y,z|旋转|包围盒|地面高差|接口;接口;        （一片一行；接口是 sourceX,sourceGroundY,sourceZ,deltaY,投影）
        ```

        ## loot.txt

        挑出来的村庄里，每个有战利品容器的区块的全部容器（`RandomizableContainer`，原版给每个取一个种子），一行一个：

        ```
        <村庄> <区块 x> <区块 z> <x> <y> <z> <方块实体种类> <战利品表，没有的写 -> <在后面> <LootTableSeed>…
        ```

        在后面：1 是写它以前这个区块里已经有地物片写过方块，种子和地物片用掉多少随机数有关。种子照只跑这个区块、四种先后、
        群系的地物也一起放（跳过引擎不做的地下地物）各取一遍，都一样时只有一个。

        ## blocks.txt

        挑出来的区块，一个区块一段：

        ```
        chunk <区块 x> <区块 z> <哪个村庄：里面有什么>
        palette <状态 0> <状态 1> …
        （256 行）没有结构时整个区块的方块（噪声 → 地表，不放地物）。第 i 行是 x = i & 15、z = i >> 4 那一列，
                  从 y = −64 到 319 的游程，`状态编号` 或 `状态编号*格数`，空格隔开。
        beard <列数>        Beardifier 改过的地形和上面不一样的格子，值是改过以后的
        placed <列数>       只跑这个区块的结构那一段，最后是模板片写的格子，值是最后的状态；写了但没变的也在里面
        feature <列数>      同上，最后是地物片写的格子
        spill <个数>        地物片写到邻居区块里的格子，一行 `x y z 状态 结果…`（世界坐标）。状态是只跑这个区块时写的，
                            别的先后才写到的是 `-`；结果是四种先后跑完以后这一格是什么，不同的都写出来
        around <个数>       这个区块里，四种先后跑完以后和只跑自己的不一样的格子，一行 `x y z 结果…`（世界坐标），不同的都写出来
        blockentity <个数>  只跑这个区块时造出来的全部方块实体，一行 `x y z 种类 是不是地物片写的`
        covered <个数>      下面三段只有模板片盖掉过地物片的区块才有。地物片写过、后来被这个区块的模板片盖掉的格子，
                            一行 `x y z 状态`（世界坐标），状态是盖掉以前地物片写的
        first <个数>        不是原版的结果：先写完全部模板片再放地物片会不一样的格子，一行 `x y z 状态`，状态是那样跑出来的
        firstseed <个数>    不是原版的结果：那样跑种子会不一样的容器，一行 `x y z 种子`，种子是那样取到的（原版的在 loot.txt）
        end
        ```

        `beard`、`placed`、`feature` 的一列一行：`x z y:游程 y:游程 …`，x、z 是区块里的 0..15，y 是这一段游程最低的一格。
        """;

    public static void main(String[] a) throws Exception {
        if (a.length != 1) throw new IllegalArgumentException("用法：Villages <输出目录>|-count");
        long begin = System.nanoTime();
        Path out = Path.of(a[0]);
        Path tmp = Files.createTempDirectory("rmc-test-村庄对照-");
        int code = 0;
        try {
            // 没有数据包：给一个空目录
            Terrain.load(Files.createDirectories(tmp.resolve("空包")), tmp.resolve("存档"));
            NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
            Terrain.gen = new Gen(SEED, Gen.settings(overworld, Gen.withoutCaves(overworld.noiseRouter().finalDensity())));
            Region.generator(Terrain.gen.generator);
            Terrain.features();
            Terrain.byStep = Gen.world.lookupOrThrow(Registries.STRUCTURE).stream().collect(Collectors.groupingBy(s -> s.step().ordinal()));
            Holder<StructureSet> set = Gen.<StructureSet>get(Registries.STRUCTURE_SET, "villages");
            state = ChunkGeneratorStructureState.createForFlat(Terrain.gen.state, SEED, ChunkPos.ZERO, Terrain.gen.generator.getBiomeSource(), Stream.of(set));
            if (state.possibleStructureSets().size() != 1) throw new IllegalStateException("没启用 " + SET);
            placement = (RandomSpreadStructurePlacement) set.value().placement();
            Terrain.holderLevel = Terrain.holderLevel();
            Terrain.manager = new StructureManager(Terrain.holderLevel, new WorldOptions(SEED, true, false), null);

            // 一圈一圈往外找，直到每样都有、而且更外面的不会更近
            Comparator<Village> nearest = Comparator.comparingLong(Village::far).thenComparingInt(v -> v.start().cx()).thenComparingInt(v -> v.start().cz());
            Map<String, Village> best = new LinkedHashMap<>();
            for (String t : TYPES) best.put(t, null);
            best.put("zombie", null);
            List<Village> all = new ArrayList<>();
            for (int r = 0; ; r++) {
                if (r > FAR) throw new IllegalStateException("找到第 " + FAR + " 圈还没找齐：" + best);
                for (int rx = -r; rx <= r; rx++) for (int rz = -r; rz <= r; rz++) if (Math.max(Math.abs(rx), Math.abs(rz)) == r) village(rx, rz).ifPresent(all::add);
                for (Village v : all) best.compute(v.zombie() ? "zombie" : v.type(), (k, o) -> o == null || nearest.compare(v, o) < 0 ? v : o);
                long sure = (long) r * placement.spacing() * r * placement.spacing();
                if (r >= NEAR && best.values().stream().allMatch(v -> v != null && v.far() <= sure)) break;
            }
            all.sort(nearest);
            System.err.println("找了 " + all.size() + " 个村庄，" + (System.nanoTime() - begin) / 1000000000 + " 秒");

            if (a[0].equals("-count")) { count(all); return; }

            Map<Village, Picked> picked = new LinkedHashMap<>();
            for (Village v : best.values()) {
                Land land = new Land();
                List<Stats> s = survey(land, v);
                picked.put(v, new Picked(land, pick(s, v.zombie()), s.stream().filter(x -> x.loot() > 0).toList()));
            }
            for (int[] c : COVERED) {
                Village v = all.stream().filter(x -> x.start().cx() == c[0] && x.start().cz() == c[1]).findFirst().orElseThrow(() -> new IllegalStateException("区块 " + c[0] + " " + c[1] + " 没有村庄"));
                if (picked.put(v, covered(v, c[2], c[3])) != null) throw new IllegalStateException("重复挑了 " + v.name());
            }
            System.err.println("挑完区块，" + (System.nanoTime() - begin) / 1000000000 + " 秒");

            String head = "# 原版 26.3、种子 " + SEED + "、只开 " + SET + "；格式见 说明.md，tools/结构导出/导出村庄.ps1 导出。";
            try (PrintWriter w = Terrain.open(out.resolve("near.txt"))) {
                w.println(head + "片 −" + NEAR + "..=" + NEAR + " 里的全部村庄（ChunkGenerator.createStructures）");
                for (int rx = -NEAR; rx <= NEAR; rx++) for (int rz = -NEAR; rz <= NEAR; rz++) {
                    ChunkPos at = placement.getPotentialStructureChunk(SEED, rx * placement.spacing(), rz * placement.spacing());
                    w.println(rx + " " + rz + " " + at.x() + " " + at.z() + " " + village(rx, rz).map(v -> v.start().id() + " " + element(v.start().pieces().get(0).getElement()) + " " + Terrain.box(v.start().start().getBoundingBox()) + " " + v.start().pieces().size()).orElse("-"));
                }
            }
            try (PrintWriter w = Terrain.open(out.resolve("starts.txt"))) {
                w.println(head + "挑出来的 " + picked.size() + " 个村庄的起点和全部片（ChunkGenerator.createStructures）");
                for (Village v : picked.keySet()) {
                    w.println(v.start().head());
                    for (var p : v.start().pieces()) w.println(piece(p));
                }
            }
            try (PrintWriter w = Terrain.open(out.resolve("loot.txt"))) {
                w.println(head + "挑出来的村庄里的全部战利品容器（种子是 StructureTemplate.placeInWorld 取的，从方块实体上读）");
                for (var e : picked.entrySet()) for (Stats s : e.getValue().loot()) for (String l : loot(e.getKey(), e.getValue().land(), s.cx(), s.cz())) w.println(l);
            }
            try (PrintWriter w = Terrain.open(out.resolve("blocks.txt"))) {
                w.println(head + "挑出来的 " + picked.values().stream().mapToInt(p -> p.chunks().size()).sum() + " 个区块（只跑 ChunkGenerator.applyBiomeDecoration 里放结构的那一段）");
                for (var e : picked.entrySet()) for (var c : e.getValue().chunks().entrySet()) w.print(chunk(e.getKey(), e.getValue().land(), ChunkPos.getX(c.getKey()), ChunkPos.getZ(c.getKey()), c.getValue()));
            }
            try (PrintWriter w = Terrain.open(out.resolve("说明.md"))) { w.print(README.stripIndent()); }
            System.err.println("完成，" + (System.nanoTime() - begin) / 1000000000 + " 秒");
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
