// 把测试数据包 crates/world/tests/data/structures-pack 放进原版 26.3 的世界生成里真跑一遍，导出对照数据
// （openspec 变更 terrain-structures）。只导出事实数据：坐标、方块状态名、包围盒、计数；不导出模板内容。
// 输出在 crates/world/tests/data/structures-vanilla/，读它的是 crates/world/tests/integration/jar_vanilla_structures.rs。
//
// 重新导出（在仓库根目录；要官方 26.3 jar 和 libraries、JDK 25）：
//   pwsh tools/结构导出/导出对照.ps1 -Jdk <JDK 25 目录>
// 和 tools/地形导出/Gen.java、tools/地物导出/Region.java、tools/地物导出/Dump.java 一起编（不和同目录的 Dump.java 一起编，类名相同）。
//
// 种子 12345，主世界。噪声设置是 minecraft:overworld 的底层取法：去掉洞穴、含水层、矿脉（Gen.withoutCaves、Gen.settings，
// 另加 -DMC_DEBUG_DISABLE_ORE_VEINS=true），和引擎的原版地形（crates/world/src/vanilla.rs）、地物的对照数据是同一种取法。
// 用完整的 minecraft:overworld 设置算出来的起点和底层取法的差多少，跑的时候打在标准错误里。
//
// 照的是 26.3 的哪几段：
// - 注册表：RegistryDataLoader.load，官方数据排前、数据包排后（同目录 Dump.java 的 load）。数据包里有读不了的文件时
//   原版整个加载失败（RegistryDataLoader.logErrors 抛 "Failed to load registries due to errors"），所以导出脚本给的是去掉
//   ws:broken 两个文件的临时副本；给原包时这里照实报错退出。
// - 起点：真的调 ChunkGenerator.createStructures，每个区块一个 ProtoChunk 装结果。结构状态用
//   ChunkGeneratorStructureState.createForFlat，只放数据包的结构集（官方的在引擎里不启用；这个包的集没有排斥区，
//   createStructures 里别的集只经"同一个结构在这个区块已经有起点"影响，官方集放的都是官方结构，碰不到 ws 的）。
// - 引用：真的调 ChunkGenerator.createReferences（周围 8 个区块里包围盒盖到这个区块的起点）。
// - 地形：NoiseBasedChunkGenerator.createNoiseChunk 里的 Beardifier.forStructuresInChunk(structureManager, 区块)，
//   然后 doFill、buildSurface（Gen.fill、Gen.surface）。
// - 结构的方块：ChunkGenerator.applyBiomeDecoration 里结构那一段——
//     structuresByStep = 结构注册表 stream().collect(groupingBy(step().ordinal()))（官方结构也在里面，占着 index）；
//     decorationSeed = random.setDecorationSeed(level.getSeed(), origin.getX(), origin.getZ())；
//     每个步骤里 index 从 0 起，逐个结构：random.setFeatureSeed(decorationSeed, index, stepIndex)；
//     structureManager.startsForStructure(sectionX, sectionZ, structure).forEach(start ->
//         start.placeInChunk(level, structureManager, this, random, getWritableArea(chunk), centerPos))；index++。
//   写入范围照 getWritableArea：这个区块的 16×16，y 从 minY+1 到 maxY。
//   "不放地物"的那份只跑这一段（每个步骤都跑，不放任何地物）；"完整装饰"的那份照 applyBiomeDecoration 全文，
//   结构和地物按步骤穿插，地物跳过引擎不做的地下地物（同 tools/地物导出/Dump.java 的 decorate）。
// - 实体：世界是自造的（Region，没有真的 ServerLevel），StructureTemplate.createEntityIgnoreException 里造实体会失败、
//   被它自己吞掉，所以实体不是原版造出来的：这里照 StructureTemplate.placeEntities 的前半段（用原版自己的 transform、
//   同样的写入范围判断）算出"原版会在哪造哪种实体"。
// - 方块实体：是原版真的造出来的（WorldGenRegion.getBlockEntity），只导出位置和种类。里面的物品这里读不出来：
//   没起服务器，物品的组件没绑定，原版读模板数据时报 "Item minecraft:bread does not have components yet"（跑的时候会看到
//   这条警告，是这个导出器的环境造成的，不是原版对这个包的意见）。
//
// 文件格式见输出目录的 说明.md（也是这里写的）。
import java.io.*;
import java.lang.reflect.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.ForkJoinPool;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.*;
import net.minecraft.server.*;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.*;
import net.minecraft.server.packs.resources.*;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.Mirror;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.Property;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.DensityVolume;
import net.minecraft.world.level.levelgen.placement.FeaturePlacer;
import net.minecraft.world.level.levelgen.placement.PlacedFeature;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.pools.*;
import net.minecraft.world.level.levelgen.structure.templatesystem.*;
import net.minecraft.world.level.storage.LevelStorageSource;
import net.minecraft.world.phys.Vec3;

public class Terrain {
    static final long SEED = 12345L;
    /** 起点导出的范围：区块 x、z 在 [LOW, HIGH)。 */
    static final int LOW = 0, HIGH = 64;
    /** 起点往外多算几圈：引用看周围 8 个区块，完整装饰还要周围一圈的地形。 */
    static final int MORE = 12;
    static final int MIN_Y = -64, MAX_Y = 319;

    static Gen gen;
    static StructureTemplateManager templates;
    static final Map<Long, ProtoChunk> holders = new HashMap<>();
    static final Set<Long> referenced = new HashSet<>();
    static WorldGenLevel holderLevel;
    static StructureManager manager;
    static Map<Integer, List<Structure>> byStep;
    static Field ENTITIES;
    static LevelStorageSource.LevelStorageAccess access;

    // ---------- 文本 ----------

    static PrintWriter open(Path p) throws IOException {
        Files.createDirectories(p.getParent());
        return new PrintWriter(new BufferedWriter(new OutputStreamWriter(Files.newOutputStream(p), StandardCharsets.UTF_8))) {
            @Override public void println(String s) { write(s); write('\n'); }
        };
    }

    static final IdentityHashMap<BlockState, String> STATE_TEXT = new IdentityHashMap<>();
    /** 状态：id[属性=值,…]，属性照 StateDefinition 的次序，全部写出；没有属性的不写方括号（同目录 Dump.java 的写法）。 */
    static String text(BlockState s) {
        return STATE_TEXT.computeIfAbsent(s, k -> {
            String id = BuiltInRegistries.BLOCK.getKey(k.getBlock()).toString();
            Collection<Property<?>> props = k.getBlock().getStateDefinition().getProperties();
            if (props.isEmpty()) return id;
            return id + props.stream().map(p -> p.getName() + "=" + value(k, p)).collect(Collectors.joining(",", "[", "]"));
        });
    }
    static <T extends Comparable<T>> String value(BlockState s, Property<T> p) { return p.getName(s.getValue(p)); }

    static String p3(Vec3i p) { return p.getX() + "," + p.getY() + "," + p.getZ(); }
    static String box(BoundingBox b) { return b.minX() + "," + b.minY() + "," + b.minZ() + "," + b.maxX() + "," + b.maxY() + "," + b.maxZ(); }

    static String element(StructurePoolElement e) {
        if (e instanceof SinglePoolElement s && !(e instanceof LegacySinglePoolElement)) return "single:" + s.getTemplateLocation();
        throw new IllegalStateException("这个包里只该有 single_pool_element：" + e);
    }
    /** 一片一行：元素|位置|旋转|包围盒|地面高差|接口;接口;（同 crates/structure/tests/common/mod.rs 的 piece_line）。 */
    static String piece(PoolElementStructurePiece p) {
        StringBuilder b = new StringBuilder(element(p.getElement()) + "|" + p3(p.getPosition()) + "|" + p.getRotation().getSerializedName() + "|" + box(p.getBoundingBox()) + "|" + p.getGroundLevelDelta() + "|");
        for (JigsawJunction j : p.getJunctions()) b.append(j.getSourceX() + "," + j.getSourceGroundY() + "," + j.getSourceZ() + "," + j.getDeltaY() + "," + j.getDestProjection().getName() + ";");
        return b.toString();
    }
    static String id(Structure s) { return Gen.world.lookupOrThrow(Registries.STRUCTURE).getKey(s).toString(); }

    // ---------- 加载 ----------

    static void load(Path pack, Path tmp) throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PackResources vanilla = ServerPacksSource.createVanillaPackSource().fullResources();
        PackResources test = new PathPackResources(new PackLocationInfo("test", Component.literal("test"), PackSource.DEFAULT, Optional.empty()), pack);
        ResourceManager rm = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(vanilla, test));
        LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
        List<Registry.PendingTags<?>> tags = TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(RegistryLayer.STATIC));
        List<HolderLookup.RegistryLookup<?>> ctx = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags);
        RegistryAccess.Frozen world = RegistryDataLoader.load(rm, ctx, RegistryDataLoader.WORLD_REGISTRIES, ForkJoinPool.commonPool()).get();
        tags.forEach(Registry.PendingTags::apply);
        Gen.world = layers.replaceFrom(RegistryLayer.WORLD, world).compositeAccess();
        access = LevelStorageSource.createDefault(tmp).createAccess("rmc-test-structure");
        templates = new StructureTemplateManager(rm, access, DataFixers.getDataFixer(), Gen.world.lookupOrThrow(Registries.BLOCK));
        // 群系搜索记着上一次的结果，每个区块之前清掉，结果才和次序无关（同 地物导出/Dump.java）
        var preset = Gen.<MultiNoiseBiomeSourceParameterList>get(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, "overworld").value().parameters();
        Field index = Climate.ParameterList.class.getDeclaredField("index");
        index.setAccessible(true);
        Field lastResult = index.getType().getDeclaredField("lastResult");
        lastResult.setAccessible(true);
        ThreadLocal<?> last = (ThreadLocal<?>) lastResult.get(index.get(preset));
        Gen.beforeBiomes = last::remove;
        ENTITIES = StructureTemplate.class.getDeclaredField("entityInfoList");
        ENTITIES.setAccessible(true);
    }

    static boolean ours(Holder<StructureSet> h) { return h.unwrapKey().orElseThrow().identifier().getNamespace().equals("ws"); }

    // ---------- 起点和引用 ----------

    /** 装起点和引用的世界：只认 getChunk，给的是 holders 里的区块。 */
    static WorldGenLevel holderLevel() {
        InvocationHandler handler = (proxy, method, args) -> {
            switch (method.getName()) {
                case "getChunk" -> {
                    int x, z;
                    if (args.length == 1) { BlockPos p = (BlockPos) args[0]; x = p.getX() >> 4; z = p.getZ() >> 4; }
                    else { x = (int) args[0]; z = (int) args[1]; }
                    ProtoChunk c = holders.get(ChunkPos.pack(x, z));
                    if (c == null) throw new IllegalStateException("起点没算到区块 " + x + " " + z);
                    return c;
                }
                case "registryAccess" -> { return Gen.world; }
                case "hashCode" -> { return 1; }
                case "equals" -> { return proxy == args[0]; }
                case "toString" -> { return "装起点的世界"; }
                default -> throw new UnsupportedOperationException(method.toString());
            }
        };
        return (WorldGenLevel) Proxy.newProxyInstance(Terrain.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, handler);
    }

    /** 范围里每个区块跑一遍 createStructures。返回装结果的区块。 */
    static Map<Long, ProtoChunk> starts(Gen g, int low, int high) {
        var sets = Gen.world.lookupOrThrow(Registries.STRUCTURE_SET).listElements().filter(Terrain::ours).map(h -> (Holder<StructureSet>) h);
        ChunkGeneratorStructureState state = ChunkGeneratorStructureState.createForFlat(g.state, SEED, ChunkPos.ZERO, g.generator.getBiomeSource(), sets);
        System.err.println("结构集（照原版的次序）：" + state.possibleStructureSets().stream().map(h -> h.unwrapKey().orElseThrow().identifier().toString()).collect(Collectors.joining(" ")));
        StructureManager none = new StructureManager(null, null, null);
        Map<Long, ProtoChunk> out = new HashMap<>();
        for (int cz = low; cz < high; cz++) for (int cx = low; cx < high; cx++) {
            ProtoChunk c = g.emptyChunk(cx, cz);
            g.generator.createStructures(Gen.world, state, none, c, templates, Level.OVERWORLD);
            out.put(ChunkPos.pack(cx, cz), c);
        }
        return out;
    }

    record Start(String id, int cx, int cz, StructureStart start) {
        List<PoolElementStructurePiece> pieces() { return start.getPieces().stream().map(p -> (PoolElementStructurePiece) p).toList(); }
        String head() { return "@" + id + "|" + cx + "," + cz + "|" + box(start.getBoundingBox()) + "|" + start.getPieces().size(); }
        List<String> lines() {
            List<String> l = new ArrayList<>();
            l.add(head());
            for (var p : pieces()) l.add(piece(p));
            return l;
        }
    }

    /** [low, high) 里的全部起点，按区块 x、z、结构 id 排。 */
    static List<Start> list(Map<Long, ProtoChunk> chunks, int low, int high) {
        List<Start> out = new ArrayList<>();
        for (int cx = low; cx < high; cx++) for (int cz = low; cz < high; cz++) {
            List<Start> here = new ArrayList<>();
            for (var e : chunks.get(ChunkPos.pack(cx, cz)).getAllStarts().entrySet()) if (e.getValue().isValid()) here.add(new Start(id(e.getKey()), cx, cz, e.getValue()));
            here.sort(Comparator.comparing(Start::id));
            out.addAll(here);
        }
        return out;
    }

    static void reference(int cx, int cz) {
        if (referenced.add(ChunkPos.pack(cx, cz))) gen.generator.createReferences(holderLevel, manager, holders.get(ChunkPos.pack(cx, cz)));
    }

    // ---------- 地形 ----------

    /** 没装饰的地形。beard：照结构改地形（原版 createNoiseChunk）；否则是没有结构时的。 */
    static ProtoChunk terrain(int cx, int cz, boolean beard) {
        NoiseChunk noise;
        if (beard) {
            reference(cx, cz);
            var n = gen.settings.noiseSettings();
            var picker = (Aquifer.FluidPicker) Gen.call(NoiseBasedChunkGenerator.class, null, "createFluidPicker", gen.settings);
            Beardifier b = Beardifier.forStructuresInChunk(manager, new ChunkPos(cx, cz));
            noise = new NoiseChunk(gen.state, b, gen.settings, picker, Blender.empty(), new DensityVolume(16, n.height(), 16, cx * 16, n.minY(), cz * 16));
        } else {
            noise = gen.noiseChunk(cx, cz);
        }
        ProtoChunk c = gen.fill(noise, cx, cz);
        gen.surface(noise, c);
        c.setPersistedStatus(ChunkStatus.TERRAIN);
        return c;
    }

    /** 拼图方块换成 final_state 时要问世界开了哪些特性（JigsawReplacementProcessor → LevelReader.holderLookup → enabledFeatures）：
     *  给 Region 的假 ServerLevel 配一个只会答"默认特性"的 WorldData。 */
    static void features() throws Exception {
        Field f = net.minecraft.server.level.ServerLevel.class.getDeclaredField("server");
        f.setAccessible(true);
        Object server = f.get(Region.LEVEL);
        InvocationHandler handler = (proxy, method, args) -> {
            if (method.getName().equals("enabledFeatures")) return net.minecraft.world.flag.FeatureFlags.DEFAULT_FLAGS;
            throw new UnsupportedOperationException(method.toString());
        };
        Class<?> data = net.minecraft.world.level.storage.WorldData.class;
        Region.set(MinecraftServer.class, server, "worldData", Proxy.newProxyInstance(Terrain.class.getClassLoader(), new Class<?>[]{data}, handler));
    }

    static Region region(Map<Long, ProtoChunk> chunks, int cx, int cz) throws Exception {
        var random = gen.state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random")).at(new ChunkPos(cx, cz).getWorldPosition());
        Region r = Region.of(chunks, new ChunkPos(cx, cz), SEED, random, gen.biomeManager);
        Region.set(net.minecraft.server.level.WorldGenRegion.class, r, "level", Region.LEVEL);
        return r;
    }

    /** ChunkGenerator.getWritableArea。 */
    static BoundingBox writable(ProtoChunk chunk) {
        ChunkPos p = chunk.getPos();
        LevelHeightAccessor h = chunk.getHeightAccessorForGeneration();
        return new BoundingBox(p.getMinBlockX(), h.getMinY() + 1, p.getMinBlockZ(), p.getMinBlockX() + 15, h.getMaxY(), p.getMinBlockZ() + 15);
    }

    /** applyBiomeDecoration 里一个步骤的结构那一段。entities 不是 null 时顺带记下原版会造的实体。 */
    static void placeStructures(Region level, ProtoChunk chunk, WorldgenRandom random, long decorationSeed, int step, List<String> entities) throws Exception {
        ChunkPos pos = chunk.getPos();
        BoundingBox area = writable(chunk);
        int index = 0;
        for (Structure structure : byStep.getOrDefault(step, Collections.emptyList())) {
            random.setFeatureSeed(decorationSeed, index, step);
            for (StructureStart start : manager.startsForStructure(pos.x(), pos.z(), structure)) {
                start.placeInChunk(level, manager, gen.generator, random, area, pos);
                if (entities != null) for (StructurePiece q : start.getPieces()) if (q.getBoundingBox().intersects(area)) entities(entities, (PoolElementStructurePiece) q, area);
            }
            index++;
        }
    }

    /** StructureTemplate.placeEntities 的前半段：哪些实体落在写入范围里、造在哪。镜像没有，转轴是原点（SinglePoolElement.getSettings 没设）。 */
    static void entities(List<String> out, PoolElementStructurePiece p, BoundingBox area) throws Exception {
        StructureTemplate t = templates.getOrCreate(((SinglePoolElement) p.getElement()).getTemplateLocation());
        for (Object o : (List<?>) ENTITIES.get(t)) {
            StructureTemplate.StructureEntityInfo e = (StructureTemplate.StructureEntityInfo) o;
            BlockPos at = StructureTemplate.transform(e.blockPos, Mirror.NONE, p.getRotation(), BlockPos.ZERO).offset(p.getPosition());
            if (!area.isInside(at)) continue;
            Vec3 v = StructureTemplate.transform(e.pos, Mirror.NONE, p.getRotation(), BlockPos.ZERO).add(p.getPosition().getX(), p.getPosition().getY(), p.getPosition().getZ());
            out.add(e.nbt.getStringOr("id", "?") + " " + v.x + " " + v.y + " " + v.z + " " + p3(at));
        }
    }

    static long decorationSeed(WorldgenRandom random, int cx, int cz) { return random.setDecorationSeed(SEED, cx * 16, cz * 16); }

    /** 完整装饰一个区块：applyBiomeDecoration 全文，地物跳过引擎不做的（Dump.skipped）。 */
    static void decorate(Region level, ProtoChunk chunk, List<FeatureSorter.StepFeatureData> steps) throws Exception {
        int cx = chunk.getPos().x(), cz = chunk.getPos().z();
        BlockPos origin = new BlockPos(cx * 16, MIN_Y, cz * 16);
        WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long seed = decorationSeed(random, cx, cz);
        Set<Holder<Biome>> biomes = Dump.possible(gen, cx, cz);
        biomes.retainAll(gen.generator.getBiomeSource().possibleBiomes());
        FeaturePlacer placer = new FeaturePlacer(level, gen.generator);
        int count = Math.max(GenerationStep.Decoration.values().length, steps.size());
        for (int step = 0; step < count; step++) {
            placeStructures(level, chunk, random, seed, step, null);
            if (step >= steps.size()) continue;
            var data = steps.get(step);
            TreeSet<Integer> here = new TreeSet<>();
            for (var b : biomes) {
                var list = gen.generator.getBiomeGenerationSettings(b).features();
                if (step < list.size()) for (var f : list.get(step)) here.add(data.indexMapping().applyAsInt(f.value()));
            }
            for (int i : here) {
                PlacedFeature f = data.features().get(i);
                if (Dump.skipped(Dump.name(f))) continue;
                random.setFeatureSeed(seed, i, step);
                placer.placeWithBiomeCheck(f, random, origin);
            }
        }
    }

    // ---------- 一个区块的输出 ----------

    static class Palette {
        final List<String> names = new ArrayList<>();
        final Map<BlockState, Integer> index = new IdentityHashMap<>();
        int of(BlockState s) { return index.computeIfAbsent(s, k -> { names.add(text(k)); return names.size() - 1; }); }
    }

    static BlockState at(ProtoChunk c, BlockPos.MutableBlockPos p, int i, int y) {
        return c.getBlockState(p.set(c.getPos().getMinBlockX() + (i & 15), y, c.getPos().getMinBlockZ() + (i >> 4)));
    }

    static void run(StringBuilder s, Palette pal, BlockState state, int n) { s.append(pal.of(state)); if (n > 1) s.append('*').append(n); }

    /** 整个区块：256 行，第 i 行是 x = i & 15、z = i >> 4 那一列，从 y = −64 往上的游程。 */
    static void whole(StringBuilder out, Palette pal, ProtoChunk c) {
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        for (int i = 0; i < 256; i++) {
            BlockState last = null;
            int n = 0;
            StringBuilder s = new StringBuilder();
            for (int y = MIN_Y; y <= MAX_Y; y++) {
                BlockState b = at(c, p, i, y);
                if (b == last) { n++; continue; }
                if (last != null) { run(s, pal, last, n); s.append(' '); }
                last = b;
                n = 1;
            }
            run(s, pal, last, n);
            out.append(s).append('\n');
        }
    }

    /** 一批格子：`名字 列数`，然后一列一行 `x z y:游程 y:游程…`（x、z 是区块里的 0..15）。keep(i, y) 说这一格要不要、是什么。 */
    static int cells(StringBuilder out, Palette pal, String name, java.util.function.BiFunction<Integer, Integer, BlockState> keep) {
        List<String> lines = new ArrayList<>();
        int total = 0;
        for (int i = 0; i < 256; i++) {
            StringBuilder s = new StringBuilder();
            BlockState last = null;
            int n = 0, from = 0;
            for (int y = MIN_Y; y <= MAX_Y + 1; y++) {
                BlockState b = y <= MAX_Y ? keep.apply(i, y) : null;
                if (b != null) total++;
                if (b == last && b != null) { n++; continue; }
                if (last != null) { s.append(' ').append(from).append(':'); run(s, pal, last, n); }
                last = b;
                from = y;
                n = 1;
            }
            if (s.length() > 0) lines.add((i & 15) + " " + (i >> 4) + s);
        }
        out.append(name).append(' ').append(lines.size()).append('\n');
        for (String l : lines) out.append(l).append('\n');
        return total;
    }

    static String chunk(int cx, int cz, String why, List<FeatureSorter.StepFeatureData> steps) throws Exception {
        long key = ChunkPos.pack(cx, cz);
        BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
        Palette pal = new Palette();
        StringBuilder body = new StringBuilder();
        // 没有结构
        ProtoChunk plain = terrain(cx, cz, false);
        whole(body, pal, plain);
        // Beardifier 改过的地形
        ProtoChunk beard = terrain(cx, cz, true);
        int nb = cells(body, pal, "beard", (i, y) -> at(beard, p, i, y) != at(plain, p, i, y) ? at(beard, p, i, y) : null);
        // 写进结构的方块
        // 周围一圈是没装饰的地形（Beardifier 改过，没写结构方块；原版里邻区块最少就是这样）。结构只写这个区块，
        // 但放可以含水的方块时会读四邻和上面有没有水源（StructureTemplate.placeInWorld 的 toFill 那一段），读得到邻区块
        Map<Long, ProtoChunk> nine = new HashMap<>();
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) if (dx != 0 || dz != 0) nine.put(ChunkPos.pack(cx + dx, cz + dz), terrain(cx + dx, cz + dz, true));
        ProtoChunk built = terrain(cx, cz, true);
        nine.put(key, built);
        Region level = region(nine, cx, cz);
        WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long seed = decorationSeed(random, cx, cz);
        List<String> entities = new ArrayList<>();
        for (int step = 0; step < Math.max(GenerationStep.Decoration.values().length, steps.size()); step++) placeStructures(level, built, random, seed, step, entities);
        Set<BlockPos> written = level.before.keySet();
        for (BlockPos w : written) if (w.getX() >> 4 != cx || w.getZ() >> 4 != cz) throw new IllegalStateException("结构写到了区块外面 " + w);
        int np = cells(body, pal, "placed", (i, y) -> written.contains(new BlockPos(cx * 16 + (i & 15), y, cz * 16 + (i >> 4))) ? at(built, p, i, y) : null);
        long water = written.stream().filter(w -> text(built.getBlockState(w)).contains("waterlogged=true")).count();
        // 没写到的格子应当和 Beardifier 改过的地形一样
        for (int i = 0; i < 256; i++) for (int y = MIN_Y; y <= MAX_Y; y++)
            if (at(built, p, i, y) != at(beard, p, i, y) && !written.contains(new BlockPos(cx * 16 + (i & 15), y, cz * 16 + (i >> 4)))) throw new IllegalStateException("没写的格子变了");
        // 方块实体：原版真的造出来的，只记位置和种类（里面的物品在这里读不出来，见文件头）
        List<String> tiles = new ArrayList<>();
        for (BlockPos at : new TreeSet<>(written)) {
            BlockEntity be = level.getBlockEntity(at);
            if (be != null) tiles.add(p3(at).replace(',', ' ') + " " + BuiltInRegistries.BLOCK_ENTITY_TYPE.getKey(be.getType()));
        }
        body.append("blockentity ").append(tiles.size()).append('\n');
        tiles.forEach(t -> body.append(t).append('\n'));
        body.append("entity ").append(entities.size()).append('\n');
        entities.forEach(t -> body.append(t).append('\n'));
        int made = built.getEntities().size();
        // 完整装饰：这个区块照 applyBiomeDecoration 全文跑，周围一圈还是上面那八个没装饰的区块（上面没写过它们）
        ProtoChunk full = terrain(cx, cz, true);
        nine.put(key, full);
        decorate(region(nine, cx, cz), full, steps);
        int nd = cells(body, pal, "decor", (i, y) -> at(full, p, i, y) != at(built, p, i, y) ? at(full, p, i, y) : null);
        System.err.println("区块 " + cx + " " + cz + "（" + why + "）：Beardifier 改了 " + nb + " 格，结构写了 " + np + " 格（含水 " + water + "），方块实体 " + tiles.size()
            + "，实体 " + entities.size() + "（自造的世界里原版实际造出来 " + made + " 个），完整装饰又改了 " + nd + " 格，状态 " + pal.names.size() + " 种");
        return "chunk " + cx + " " + cz + " " + why + "\npalette " + String.join(" ", pal.names) + "\n" + body + "end\n";
    }

    // ---------- 挑区块 ----------

    static long chunkOf(int x, int z) { return ChunkPos.pack(x >> 4, z >> 4); }

    static void add(Map<Long, String> picked, long c, String why) { picked.merge(c, why, (a, b) -> a + "；" + b); }

    /** 挑哪些区块导出方块，和为什么。起点按区块 x、z 的次序，各取第一个合条件的。 */
    static Map<Long, String> pick(List<Start> all) {
        Map<Long, String> picked = new LinkedHashMap<>();
        for (String id : List.of("ws:thin", "ws:box", "ws:bury", "ws:capsule", "ws:odd")) {
            Start s = all.stream().filter(x -> x.id.equals(id)).findFirst().orElseThrow(() -> new IllegalStateException("没有 " + id + " 的起点"));
            BlockPos c = s.pieces().get(0).getBoundingBox().getCenter();
            add(picked, chunkOf(c.getX(), c.getZ()), id + "@" + s.cx + "," + s.cz + "的第0片中心");
        }
        Start plain = all.stream().filter(x -> x.id.equals("ws:plain")).findFirst().orElseThrow();
        BoundingBox b = plain.pieces().get(0).getBoundingBox();
        List<Long> span = new ArrayList<>();
        for (int cx = b.minX() >> 4; cx <= b.maxX() >> 4; cx++) for (int cz = b.minZ() >> 4; cz <= b.maxZ() >> 4; cz++) span.add(ChunkPos.pack(cx, cz));
        if (span.size() < 2) throw new IllegalStateException("ws:plain 没跨区块");
        for (long c : span.subList(0, 2)) add(picked, c, "ws:plain@" + plain.cx + "," + plain.cz + "跨的区块");
        // 两个不同结构的片相交
        search:
        for (Start s : all) for (Start o : all) {
            if (s.id.compareTo(o.id) >= 0) continue;
            for (var p : s.pieces()) for (var q : o.pieces()) {
                BoundingBox a = p.getBoundingBox(), c = q.getBoundingBox();
                if (!a.intersects(c)) continue;
                add(picked, chunkOf(Math.max(a.minX(), c.minX()), Math.max(a.minZ(), c.minZ())), s.id + "@" + s.cx + "," + s.cz + "和" + o.id + "@" + o.cx + "," + o.cz + "的片相交");
                break search;
            }
        }
        // 这个种子靠前的起点多半在海面上（第 0 片的底在 y=62）：改地形的三种再各取一个在陆地上的
        for (String id : List.of("ws:thin", "ws:bury", "ws:capsule")) {
            all.stream().filter(x -> x.id.equals(id) && x.pieces().get(0).getBoundingBox().minY() >= 64).findFirst().ifPresent(s -> {
                BlockPos c = s.pieces().get(0).getBoundingBox().getCenter();
                add(picked, chunkOf(c.getX(), c.getZ()), id + "@" + s.cx + "," + s.cz + "的第0片中心（陆地上）");
            });
        }
        return picked;
    }

    // ---------- ----------

    static final String README = """
        # 原版 26.3 跑测试数据包的对照数据

        `tools/结构导出/Terrain.java` 导出的，不要手改。把 `../structures-pack` 放进原版 26.3 的世界生成里真跑出来的结果，
        读它的是 `crates/world/tests/integration/jar_vanilla_structures.rs`。只有事实数据（坐标、方块状态名、包围盒、计数）。

        - 原版版本 26.3，种子 12345，主世界，噪声设置是 `minecraft:overworld` 的底层取法（去掉洞穴、含水层、矿脉，和引擎的原版地形同一种取法）。
        - 数据包用的是去掉 `ws:broken` 两个文件的临时副本：原版加载注册表时有一个文件读不了就整个失败。
        - 重新导出（仓库根目录，要官方 26.3 jar 和 libraries、JDK 25）：`pwsh tools/结构导出/导出对照.ps1 -Jdk <JDK 25 目录>`。
        - 照的是原版哪几段代码、哪里不是原版真跑出来的（实体），见 `Terrain.java` 的文件头。

        方块状态的写法：`id[属性=值,…]`，属性照原版 `StateDefinition` 的次序全部写出，没有属性的不写方括号。

        ## starts.txt

        区块 x、z 在 0..64 里 `ChunkGenerator.createStructures` 的全部起点（只算数据包的结构集），按区块 x、z、结构 id 排。

        ```
        @结构 id|起点区块 x,z|包围盒 minX,minY,minZ,maxX,maxY,maxZ|片数
        元素|位置 x,y,z|旋转|包围盒|地面高差|接口;接口;        （一片一行；接口是 sourceX,sourceGroundY,sourceZ,deltaY,投影）
        ```

        ## blocks.txt

        挑出来的几个区块，一个区块一段：

        ```
        chunk <区块 x> <区块 z> <为什么挑它>
        palette <状态 0> <状态 1> …
        （256 行）没有结构时整个区块的方块（噪声 → 地表，不放地物）。第 i 行是 x = i & 15、z = i >> 4 那一列，
                  从 y = −64 到 319 的游程，`状态编号` 或 `状态编号*格数`，空格隔开。
        beard <列数>        Beardifier 改过的地形（噪声带 Beardifier → 地表）和上面不一样的格子，值是改过以后的
        placed <列数>       结构写过的格子（applyBiomeDecoration 里结构那一段，不放地物），值是最后的状态；写了但没变的也在里面
        blockentity <个数>  一行 `x y z 方块实体种类`（世界坐标；原版真的造出来的。里面的东西不导出，见 Terrain.java 文件头）
        entity <个数>       一行 `id x y z 方块x,y,z`（原版会在哪造哪种实体，见 Terrain.java 文件头）
        decor <列数>        完整装饰（结构和地物照步骤穿插；周围一圈是没装饰的地形）以后和"不放地物"那份不一样的格子
        end
        ```

        `beard`、`placed`、`decor` 的一列一行：`x z y:游程 y:游程 …`，x、z 是区块里的 0..15，y 是这一段游程最低的一格。
        "不放地物"时一格的方块 = `placed` 里有就是它，不然 `beard` 里有就是它，不然是没有结构时的。
        """;

    public static void main(String[] a) throws Exception {
        if (a.length != 2) throw new IllegalArgumentException("用法：Terrain <数据包目录> <输出目录>");
        long begin = System.nanoTime();
        Path out = Path.of(a[1]);
        Path tmp = Files.createTempDirectory("rmc-test-结构对照-");
        int code = 0;
        try {
            try {
                load(Path.of(a[0]), tmp);
            } catch (Throwable e) {
                Throwable root = e;
                while (root.getCause() != null) root = root.getCause();
                System.err.println("原版加载注册表失败：" + e + "\n  根因：" + root);
                code = 2;
                return;
            }
            NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
            NoiseGeneratorSettings solid = Gen.settings(overworld, Gen.withoutCaves(overworld.noiseRouter().finalDensity()));
            gen = new Gen(SEED, solid);
            Region.generator(gen.generator);
            features();
            byStep = Gen.world.lookupOrThrow(Registries.STRUCTURE).stream().collect(Collectors.groupingBy(s -> s.step().ordinal()));
            holders.putAll(starts(gen, LOW - MORE, HIGH + MORE));
            holderLevel = holderLevel();
            manager = new StructureManager(holderLevel, new WorldOptions(SEED, true, false), null);
            List<Start> all = list(holders, LOW, HIGH);
            Map<String, Integer> count = new TreeMap<>();
            for (Start s : all) count.merge(s.id, 1, Integer::sum);
            System.err.println("起点 " + all.size() + " 个：" + count);
            try (PrintWriter w = open(out.resolve("starts.txt"))) {
                w.println("# 原版 26.3、种子 " + SEED + "、区块 0..64 的起点；格式见 说明.md，tools/结构导出/导出对照.ps1 导出");
                for (Start s : all) s.lines().forEach(w::println);
            }
            // 完整的 minecraft:overworld 设置（有洞穴、含水层）下的起点，只比不导出
            List<String> real = list(starts(new Gen(SEED, overworld), LOW, HIGH), LOW, HIGH).stream().flatMap(s -> s.lines().stream()).toList();
            List<String> mine = all.stream().flatMap(s -> s.lines().stream()).toList();
            if (real.equals(mine)) System.err.println("完整的 minecraft:overworld 设置下起点和底层取法逐行相同");
            else {
                Set<String> x = new LinkedHashSet<>(real), y = new LinkedHashSet<>(mine);
                x.removeAll(mine);
                y.removeAll(real);
                System.err.println("完整的 minecraft:overworld 设置下起点和底层取法不同：只在完整设置里的 " + x.size() + " 行，只在底层取法里的 " + y.size() + " 行");
                x.stream().limit(10).forEach(l -> System.err.println("  完整 " + l));
                y.stream().limit(10).forEach(l -> System.err.println("  底层 " + l));
            }
            var steps = Dump.order(gen);
            Map<Long, String> picked = pick(all);
            try (PrintWriter w = open(out.resolve("blocks.txt"))) {
                w.println("# 原版 26.3、种子 " + SEED + "、挑出来的 " + picked.size() + " 个区块的方块；格式见 说明.md，tools/结构导出/导出对照.ps1 导出");
                for (var e : picked.entrySet()) w.print(chunk(ChunkPos.getX(e.getKey()), ChunkPos.getZ(e.getKey()), e.getValue(), steps));
            }
            try (PrintWriter w = open(out.resolve("说明.md"))) { w.print(README.stripIndent()); }
            System.err.println("完成，" + (System.nanoTime() - begin) / 1000000000 + " 秒");
        } catch (Throwable e) {
            e.printStackTrace();
            code = 1;
        } finally {
            // 先放开存档目录的锁文件，才删得掉
            if (access != null) access.close();
            try (var walk = Files.walk(tmp)) { walk.sorted(Comparator.reverseOrder()).forEach(f -> f.toFile().delete()); } catch (IOException e) { }
            System.exit(code);
        }
    }
}
