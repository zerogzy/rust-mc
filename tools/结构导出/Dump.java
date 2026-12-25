// 在本机官方 26.3 jar 上跑原版的结构代码，导出对照数据（openspec 变更 structure-jigsaw，design.md D9）。
// 只导出数字、哈希和方块表这类事实数据，不导出模板内容。用法见同目录 导出.ps1。
//
// 文本格式（crates/structure/tests/common/mod.rs 里有同样的写法）：
// - 状态：id[属性=值,…]，属性照 StateDefinition 的次序；没有属性的不写方括号。
// - NBT：见 nbt()，键按字典序。
// - 哈希：FNV-1a 64，对每一行的 UTF-8 加一个 '\n'。
import com.mojang.serialization.JsonOps;
import com.google.gson.JsonParser;
import it.unimi.dsi.fastutil.objects.ObjectArrayList;
import java.io.*;
import java.lang.reflect.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.ForkJoinPool;
import java.util.function.*;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.nbt.*;
import net.minecraft.network.chat.Component;
import net.minecraft.resources.*;
import net.minecraft.server.*;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.*;
import net.minecraft.server.packs.resources.*;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.*;
import net.minecraft.util.datafix.DataFixers;
import net.minecraft.util.valueproviders.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.*;
import net.minecraft.world.level.block.state.properties.*;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.densityfunction.SamplerContext;
import net.minecraft.world.level.levelgen.flat.*;
import net.minecraft.world.level.levelgen.heightproviders.*;
import net.minecraft.world.level.levelgen.structure.*;
import net.minecraft.world.level.levelgen.structure.placement.*;
import net.minecraft.world.level.levelgen.structure.pools.*;
import net.minecraft.world.level.levelgen.structure.structures.JigsawStructure;
import net.minecraft.world.level.levelgen.structure.templatesystem.*;
import net.minecraft.world.level.storage.LevelStorageSource;

public class Dump {
    static final long[] SEEDS = {0L, 1L, -4172144997902289642L, 20261225L};
    static final int[][] CHUNKS = {{0, 0}, {-7, 13}, {100, -250}, {31, 31}, {-1000, -3}, {4, 0}, {12345, 6789}, {-64, -64}};
    static final LevelHeightAccessor HEIGHTS = LevelHeightAccessor.create(-64, 384);

    static Path out, detail;
    static RegistryAccess.Frozen reg;
    static ResourceManager rm;
    static StructureTemplateManager templates;

    // ---------- 文本 ----------
    static final class Hash {
        long h = 0xcbf29ce484222325L;
        int n;
        Hash line(String s) {
            for (byte b : s.getBytes(StandardCharsets.UTF_8)) { h ^= b & 0xff; h *= 0x100000001b3L; }
            h ^= '\n'; h *= 0x100000001b3L;
            n++;
            return this;
        }
        public String toString() { return String.format("%016x", h); }
    }

    static PrintWriter open(Path dir, String name) throws IOException {
        Files.createDirectories(dir);
        return new PrintWriter(new BufferedWriter(new OutputStreamWriter(Files.newOutputStream(dir.resolve(name)), StandardCharsets.UTF_8))) {
            @Override public void println(String s) { write(s); write('\n'); }
        };
    }

    static final IdentityHashMap<BlockState, String> STATE_TEXT = new IdentityHashMap<>();
    static String text(BlockState s) {
        return STATE_TEXT.computeIfAbsent(s, k -> {
            String id = BuiltInRegistries.BLOCK.getKey(k.getBlock()).toString();
            Collection<Property<?>> props = k.getBlock().getStateDefinition().getProperties();
            if (props.isEmpty()) return id;
            return id + props.stream().map(p -> p.getName() + "=" + value(k, p)).collect(Collectors.joining(",", "[", "]"));
        });
    }
    static <T extends Comparable<T>> String value(BlockState s, Property<T> p) { return p.getName(s.getValue(p)); }

    static String quote(String s) { return "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""; }
    static String nbt(Tag t) {
        return switch (t) {
            case ByteTag v -> v.byteValue() + "b";
            case ShortTag v -> v.shortValue() + "s";
            case IntTag v -> "" + v.intValue();
            case LongTag v -> v.longValue() + "L";
            case FloatTag v -> String.format("f%08x", Float.floatToRawIntBits(v.floatValue()));
            case DoubleTag v -> String.format("d%016x", Double.doubleToRawLongBits(v.doubleValue()));
            case StringTag v -> quote(v.asString().orElseThrow());
            case ByteArrayTag v -> { StringJoiner j = new StringJoiner(",", "[B;", "]"); for (byte b : v.getAsByteArray()) j.add("" + b); yield j.toString(); }
            case IntArrayTag v -> { StringJoiner j = new StringJoiner(",", "[I;", "]"); for (int b : v.getAsIntArray()) j.add("" + b); yield j.toString(); }
            case LongArrayTag v -> { StringJoiner j = new StringJoiner(",", "[L;", "]"); for (long b : v.getAsLongArray()) j.add("" + b); yield j.toString(); }
            case ListTag v -> { StringJoiner j = new StringJoiner(",", "[", "]"); for (Tag b : v) j.add(nbt(b)); yield j.toString(); }
            case CompoundTag v -> { StringJoiner j = new StringJoiner(",", "{", "}"); for (String k : new TreeSet<>(v.keySet())) j.add(quote(k) + ":" + nbt(v.get(k))); yield j.toString(); }
            default -> throw new IllegalStateException("" + t.getId());
        };
    }
    static String p3(Vec3i p) { return p.getX() + "," + p.getY() + "," + p.getZ(); }
    static String box(BoundingBox b) { return b.minX() + "," + b.minY() + "," + b.minZ() + "," + b.maxX() + "," + b.maxY() + "," + b.maxZ(); }
    /** full：带数据全文；否则只写有没有（老数据包的方块实体数据原版会升级，我们不升级）。 */
    static String block(BlockPos pos, BlockState s, CompoundTag tag, boolean full) {
        return pos.getX() + " " + pos.getY() + " " + pos.getZ() + " " + text(s) + " " + (tag == null ? "-" : full ? nbt(tag) : "+");
    }
    static boolean ours(String id) { return !id.startsWith("kattersstructures:"); }

    // ---------- 测试地形（crates/structure/tests/common/mod.rs 里是同样的公式） ----------
    static int hills(int x, int z) { return 64 + Math.floorMod(x * 7 + z * 13, 11) + Math.floorDiv(Math.floorMod(x, 64), 8); }

    static class Hills extends FlatLevelSource {
        Hills(FlatLevelGeneratorSettings s) { super(s); }
        @Override public int getBaseHeight(int x, int z, Heightmap.Types type, LevelHeightAccessor h, RandomState r) {
            return type == Heightmap.Types.WORLD_SURFACE_WG || type == Heightmap.Types.WORLD_SURFACE ? hills(x, z) : hills(x, z) - 3;
        }
        @Override public int getMinY() { return -64; }
        @Override public int getSeaLevel() { return 63; }
    }
    static FlatLevelSource flat, hill;
    static RandomState randomState;
    static FixedBiomeSource plains;

    static class SeedLevel extends ServerLevel {
        long seed;
        SeedLevel() { super(null, null, null, null, null, null, false, 0L, null, false); }
        @Override public long getSeed() { return seed; }
    }

    static WorldGenLevel world(long seed) throws Exception {
        Field f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
        f.setAccessible(true);
        SeedLevel level = (SeedLevel) ((sun.misc.Unsafe) f.get(null)).allocateInstance(SeedLevel.class);
        level.seed = seed;
        BlockState[] low = {Blocks.STONE.defaultBlockState(), Blocks.DIRT.defaultBlockState(), Blocks.GRASS_BLOCK.defaultBlockState(), Blocks.BEDROCK.defaultBlockState(),
            Blocks.WATER.defaultBlockState(), Blocks.LAVA.defaultBlockState(), Blocks.SAND.defaultBlockState(), Blocks.GRAVEL.defaultBlockState()};
        InvocationHandler handler = (proxy, method, args) -> {
            switch (method.getName()) {
                case "getBlockState" -> {
                    BlockPos p = (BlockPos) args[0];
                    int x = p.getX(), y = p.getY(), z = p.getZ();
                    if (y < hills(x, z)) return low[Math.floorMod(x * 3 + y * 5 + z * 7, 8)];
                    return Math.floorMod(x + y + z, 5) == 0 ? Blocks.WATER.defaultBlockState() : Blocks.AIR.defaultBlockState();
                }
                case "getHeight" -> {
                    if (args != null && args.length == 3) {
                        int h = hills((int) args[1], (int) args[2]);
                        return args[0] == Heightmap.Types.WORLD_SURFACE_WG || args[0] == Heightmap.Types.WORLD_SURFACE ? h : h - 3;
                    }
                    return 384;
                }
                case "getMinY" -> { return -64; }
                case "getLevel" -> { return level; }
                case "getSeed" -> { return seed; }
                case "registryAccess" -> { return reg; }
                case "holderLookup" -> { return reg.lookupOrThrow((ResourceKey) args[0]); }
                default -> {
                    if (method.isDefault()) return InvocationHandler.invokeDefault(proxy, method, args);
                    throw new UnsupportedOperationException(method.toString());
                }
            }
        };
        return (WorldGenLevel) Proxy.newProxyInstance(Dump.class.getClassLoader(), new Class<?>[]{WorldGenLevel.class}, handler);
    }

    // ---------- 加载 ----------
    static PackResources dir(String id, Path root) {
        return new PathPackResources(new PackLocationInfo(id, Component.literal(id), PackSource.DEFAULT, Optional.empty()), root);
    }

    static PackResources vanilla() {
        PackRepository r = ServerPacksSource.createVanillaTrustedRepository();
        r.reload();
        r.setSelected(List.of("vanilla"));
        return r.openAllSelected().get(0);
    }

    static void load(List<PackResources> packs, Path tmp) throws Exception {
        rm = new MultiPackResourceManager(PackType.SERVER_DATA, packs);
        LayeredRegistryAccess<RegistryLayer> layers = RegistryLayer.createRegistryAccess();
        List<Registry.PendingTags<?>> tags = TagLoader.loadTagsForExistingRegistries(rm, layers.getLayer(RegistryLayer.STATIC));
        List<HolderLookup.RegistryLookup<?>> ctx = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags);
        RegistryAccess.Frozen world = RegistryDataLoader.load(rm, ctx, RegistryDataLoader.WORLD_REGISTRIES, ForkJoinPool.commonPool()).get();
        tags.forEach(Registry.PendingTags::apply);
        reg = layers.replaceFrom(RegistryLayer.WORLD, world).compositeAccess();
        templates = new StructureTemplateManager(rm, LevelStorageSource.createDefault(tmp).createAccess("rmc-test-structure"), DataFixers.getDataFixer(), reg.lookupOrThrow(Registries.BLOCK));
        FlatLevelGeneratorSettings s = FlatLevelGeneratorSettings.getDefault(reg.lookupOrThrow(Registries.BIOME), reg.lookupOrThrow(Registries.STRUCTURE_SET), reg.lookupOrThrow(Registries.PLACED_FEATURE));
        flat = new FlatLevelSource(s);
        hill = new Hills(s);
        randomState = RandomState.create(reg.lookupOrThrow(Registries.NOISE), 0L, reg.lookupOrThrow(Registries.NOISE_SETTINGS).getOrThrow(NoiseGeneratorSettings.OVERWORLD).value());
        plains = new FixedBiomeSource(reg.lookupOrThrow(Registries.BIOME).getOrThrow(Biomes.PLAINS));
    }

    static <T> List<Map.Entry<String, Holder<T>>> sorted(ResourceKey<Registry<T>> key) {
        return reg.lookupOrThrow(key).listElements().map(h -> Map.<String, Holder<T>>entry(h.key().identifier().toString(), h)).sorted(Map.Entry.comparingByKey()).toList();
    }

    // ---------- 方块表 ----------
    static String bits(List<BlockState> states, Predicate<BlockState> f) {
        StringBuilder b = new StringBuilder();
        for (BlockState s : states) b.append(f.test(s) ? '1' : '0');
        String t = b.toString();
        return t.chars().distinct().count() == 1 ? t.substring(0, 1) : t;
    }

    static void blocks() throws Exception {
        // 方块表非测试代码也要用，放在 crates/structure/src/；out 是 crates/structure/tests/data
        try (PrintWriter w = open(out.resolve("../../src").normalize(), "blocks.txt")) {
            for (Block b : BuiltInRegistries.BLOCK) {
                StateDefinition<Block, BlockState> def = b.getStateDefinition();
                List<BlockState> states = def.getPossibleStates();
                List<Property<?>> props = new ArrayList<>(def.getProperties());
                // 编号方式：第一个属性变得最慢
                for (int i = 0; i < states.size(); i++) {
                    int k = 0;
                    for (Property<?> p : props) k = k * p.getPossibleValues().size() + index(states.get(i), p);
                    if (k != i) throw new IllegalStateException("状态编号不是混合进制：" + b);
                }
                String ps = props.stream().map(p -> p.getName() + "=" + names(p)).collect(Collectors.joining(";"));
                Hash h = new Hash();
                for (Rotation r : new Rotation[]{Rotation.CLOCKWISE_90, Rotation.CLOCKWISE_180, Rotation.COUNTERCLOCKWISE_90})
                    for (BlockState s : states) h.line("" + states.indexOf(s.rotate(r)));
                String solid = bits(states, s -> !b.hasDynamicShape() && s.isCollisionShapeFullBlock(EmptyBlockGetter.INSTANCE, BlockPos.ZERO));
                String full = bits(states, s -> Block.isShapeFullBlock(s.getShape(EmptyBlockGetter.INSTANCE, BlockPos.ZERO)));
                w.println(BuiltInRegistries.BLOCK.getKey(b) + "|" + ps + "|" + states.indexOf(b.defaultBlockState()) + "|" + solid + "|" + full + "|" + h);
            }
        }
    }
    /** 一行一个方块：id|哈希。沿 z 翻（LEFT_RIGHT）、沿 x 翻（FRONT_BACK）依次把每个状态翻成第几个状态，各占一行。 */
    static void mirrors() throws Exception {
        try (PrintWriter w = open(out, "mirror.txt")) {
            for (Block b : BuiltInRegistries.BLOCK) {
                List<BlockState> states = b.getStateDefinition().getPossibleStates();
                Hash h = new Hash();
                for (net.minecraft.world.level.block.Mirror m : new net.minecraft.world.level.block.Mirror[]{net.minecraft.world.level.block.Mirror.LEFT_RIGHT, net.minecraft.world.level.block.Mirror.FRONT_BACK})
                    for (BlockState s : states) h.line("" + states.indexOf(s.mirror(m)));
                w.println(BuiltInRegistries.BLOCK.getKey(b) + "|" + h);
            }
        }
    }
    static <T extends Comparable<T>> int index(BlockState s, Property<T> p) { return p.getPossibleValues().indexOf(s.getValue(p)); }
    static <T extends Comparable<T>> String names(Property<T> p) { return p.getPossibleValues().stream().map(p::getName).collect(Collectors.joining(",")); }

    // ---------- 随机数、取数器 ----------
    static void randoms() throws Exception {
        try (PrintWriter w = open(out, "random.txt")) {
            for (long seed : new long[]{0, 1, -1, 42, Long.MIN_VALUE, 0x5DEECE66DL, -4172144997902289642L}) {
                RandomSource r = RandomSource.create(seed);
                StringJoiner j = new StringJoiner(" ");
                for (int i = 0; i < 3; i++) {
                    j.add("" + r.nextInt());
                    for (int b : new int[]{1, 2, 3, 16, 100, 1 << 30, (1 << 30) + 1, Integer.MAX_VALUE}) j.add("" + r.nextInt(b));
                    j.add("" + r.nextLong()).add(String.format("%08x", Float.floatToRawIntBits(r.nextFloat()))).add(String.format("%016x", Double.doubleToRawLongBits(r.nextDouble())));
                    j.add("" + r.nextBoolean()).add(String.format("%016x", Double.doubleToRawLongBits(r.nextGaussian())));
                }
                RandomSource f = r.fork();
                j.add("" + f.nextLong());
                PositionalRandomFactory p = r.forkPositional();
                j.add("" + p.at(3, -60, 1 << 20).nextLong()).add("" + r.nextLong());
                w.println("legacy " + seed + " " + j);
                WorldgenRandom g = new WorldgenRandom(new LegacyRandomSource(0));
                g.setLargeFeatureSeed(seed, -17, 1 << 20);
                j = new StringJoiner(" ").add("" + g.nextLong()).add("" + g.nextInt(7)).add(String.format("%016x", Double.doubleToRawLongBits(g.nextDouble())));
                g.setLargeFeatureWithSalt(seed, 5, -9, 10387320);
                j.add("" + g.nextLong()).add("" + g.nextInt(24)).add(String.format("%08x", Float.floatToRawIntBits(g.nextFloat())));
                w.println("worldgen " + seed + " " + j);
                List<Integer> l = new ArrayList<>(IntStream.range(0, 20).boxed().toList());
                net.minecraft.util.Util.shuffle(l, RandomSource.create(seed));
                w.println("shuffle " + seed + " " + l.stream().map(String::valueOf).collect(Collectors.joining(" ")));
            }
            for (int[] p : new int[][]{{0, 0, 0}, {1, 2, 3}, {-1, -60, 77}, {30000000, 319, -30000000}, {-123456, 64, 654321}})
                w.println("pos " + p[0] + " " + p[1] + " " + p[2] + " " + Mth.getSeed(p[0], p[1], p[2]));
        }
        String[] ints = {
            "7", "{\"type\":\"minecraft:constant\",\"value\":3}", "{\"type\":\"uniform\",\"min_inclusive\":-2,\"max_inclusive\":9}",
            "{\"type\":\"minecraft:biased_to_bottom\",\"min_inclusive\":1,\"max_inclusive\":30}", "{\"type\":\"minecraft:very_biased_to_bottom\",\"min_inclusive\":1,\"max_inclusive\":30}",
            "{\"type\":\"minecraft:clamped\",\"min_inclusive\":4,\"max_inclusive\":6,\"source\":{\"type\":\"minecraft:uniform\",\"min_inclusive\":0,\"max_inclusive\":10}}",
            "{\"type\":\"minecraft:weighted_list\",\"distribution\":[{\"data\":2,\"weight\":3},{\"data\":{\"type\":\"minecraft:uniform\",\"min_inclusive\":5,\"max_inclusive\":8},\"weight\":4}]}",
            "{\"type\":\"minecraft:clamped_normal\",\"mean\":5.5,\"deviation\":3.0,\"min_inclusive\":0,\"max_inclusive\":10}",
            "{\"type\":\"minecraft:trapezoid\",\"min\":-10,\"max\":10,\"plateau\":4}",
        };
        String[] heights = {
            "{\"absolute\":12}", "{\"above_bottom\":5}", "{\"below_top\":9}", "{\"relative_to_sea_level\":-4}", "{\"type\":\"minecraft:constant\",\"value\":{\"absolute\":3}}",
            "{\"type\":\"minecraft:uniform\",\"min_inclusive\":{\"above_bottom\":8},\"max_inclusive\":{\"absolute\":70}}", "{\"type\":\"minecraft:uniform\",\"min_inclusive\":{\"absolute\":9},\"max_inclusive\":{\"absolute\":2}}",
            "{\"type\":\"minecraft:biased_to_bottom\",\"min_inclusive\":{\"absolute\":-20},\"max_inclusive\":{\"below_top\":100},\"inner\":6}", "{\"type\":\"minecraft:very_biased_to_bottom\",\"min_inclusive\":{\"absolute\":0},\"max_inclusive\":{\"absolute\":90}}",
            "{\"type\":\"minecraft:trapezoid\",\"min_inclusive\":{\"absolute\":0},\"max_inclusive\":{\"absolute\":90},\"plateau\":20}",
            "{\"type\":\"minecraft:weighted_list\",\"distribution\":[{\"data\":{\"absolute\":1},\"weight\":1},{\"data\":{\"type\":\"minecraft:uniform\",\"min_inclusive\":{\"absolute\":10},\"max_inclusive\":{\"absolute\":20}},\"weight\":2}]}",
        };
        try (PrintWriter w = open(out, "providers.txt")) {
            for (String s : ints) {
                IntProvider p = IntProviders.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(s)).getOrThrow();
                RandomSource r = RandomSource.create(99);
                w.println("int\t" + s + "\t" + IntStream.range(0, 60).mapToObj(i -> "" + p.sample(r)).collect(Collectors.joining(" ")) + "\t" + r.nextLong());
            }
            for (FlatLevelSource g : new FlatLevelSource[]{flat, hill})
                for (String s : heights) {
                    HeightProvider p = HeightProvider.CODEC.parse(JsonOps.INSTANCE, JsonParser.parseString(s)).getOrThrow();
                    WorldGenerationContext c = new WorldGenerationContext(g, HEIGHTS);
                    RandomSource r = RandomSource.create(99);
                    w.println((g == flat ? "flat" : "hills") + "\t" + s + "\t" + IntStream.range(0, 60).mapToObj(i -> "" + p.sample(r, c)).collect(Collectors.joining(" ")) + "\t" + r.nextLong());
                }
        }
    }

    // ---------- 模板 ----------
    static Field field(Class<?> c, String n) throws Exception { Field f = c.getDeclaredField(n); f.setAccessible(true); return f; }
    static Field PALETTES;
    @SuppressWarnings("unchecked")
    static List<StructureTemplate.Palette> palettes(StructureTemplate t) throws Exception { return (List<StructureTemplate.Palette>) PALETTES.get(t); }

    static void templateHashes(PrintWriter w, Predicate<String> want) throws Exception {
        List<String> ids = rm.listResources("structure", i -> i.getPath().endsWith(".nbt")).keySet().stream()
            .map(i -> i.getNamespace() + ":" + i.getPath().substring("structure/".length(), i.getPath().length() - 4)).filter(want).sorted().toList();
        Field entities = field(StructureTemplate.class, "entityInfoList");
        for (String id : ids) {
            StructureTemplate t = templates.get(Identifier.parse(id)).orElseThrow();
            Hash h = new Hash();
            List<StructureTemplate.Palette> ps = palettes(t);
            for (StructureTemplate.Palette p : ps) {
                h.line("palette");
                for (StructureTemplate.StructureBlockInfo b : p.blocks()) h.line(block(b.pos(), b.state(), b.nbt(), ours(id)));
            }
            w.println(id + "|" + p3(t.getSize()) + "|" + ps.size() + "|" + (ps.isEmpty() ? 0 : ps.get(0).blocks().size()) + "|" + ((List<?>) entities.get(t)).size() + "|" + h);
        }
        System.out.println("模板 " + ids.size());
    }

    // ---------- 处理器 ----------
    static String run(WorldGenLevel level, StructureTemplate t, BlockPos pos, BlockPos ref, StructurePlaceSettings s, boolean full, PrintWriter d, String head) throws Exception {
        List<StructureTemplate.StructureBlockInfo> in = s.getRandomPalette(palettes(t), pos).blocks();
        Hash h = new Hash();
        if (d != null) d.println("# " + head);
        for (StructureTemplate.StructureBlockInfo b : StructureTemplate.processBlockInfos(level, pos, ref, s, in)) {
            String l = block(b.pos(), b.state().rotate(s.getRotation()), b.nbt(), full);
            h.line(l);
            if (d != null) d.println(l);
        }
        return h.n + "|" + h;
    }

    static final BlockPos[] SPOTS = {new BlockPos(0, 60, 0), new BlockPos(-37, 66, 141), new BlockPos(1000, 70, -2048), new BlockPos(-8, 61, -9)};

    static void collect(StructurePoolElement e, Map<String, TreeSet<String>> use) throws Exception {
        if (e instanceof ListPoolElement l) { for (StructurePoolElement x : l.getElements()) collect(x, use); }
        else if (e instanceof SinglePoolElement s) {
            Holder<?> p = (Holder<?>) field(SinglePoolElement.class, "processors").get(s);
            p.unwrapKey().ifPresent(k -> use.computeIfAbsent(k.identifier().toString(), x -> new TreeSet<>()).add(s.getTemplateLocation().toString()));
        }
    }

    static void processors(PrintWriter w, PrintWriter d, Predicate<String> want, String fixed) throws Exception {
        Map<String, TreeSet<String>> use = new TreeMap<>();
        for (var e : sorted(Registries.TEMPLATE_POOL)) for (var p : e.getValue().value().getTemplates()) collect(p.getFirst(), use);
        WorldGenLevel level = world(SEEDS[2]);
        int n = 0;
        for (var e : sorted(Registries.PROCESSOR_LIST)) {
            if (!want.test(e.getKey())) continue;
            n++;
            String tid = fixed != null ? fixed : use.containsKey(e.getKey()) ? use.get(e.getKey()).first() : "minecraft:igloo/top";
            StructureTemplate t = templates.get(Identifier.parse(tid)).orElseThrow();
            for (int i = 0; i < SPOTS.length; i++) for (Rotation r : Rotation.values()) {
                StructurePlaceSettings s = new StructurePlaceSettings().setRotation(r);
                e.getValue().value().list().forEach(s::addProcessor);
                String head = e.getKey() + "|" + tid + "|" + p3(SPOTS[i]) + "|" + r.getSerializedName();
                w.println(head + "|" + run(level, t, SPOTS[i], SPOTS[i].offset(3, -1, 2), s, ours(tid), d, head));
            }
        }
        System.out.println("处理器列表 " + n);
    }

    // ---------- 拼接 ----------
    static String element(StructurePoolElement e) throws Exception {
        if (e == EmptyPoolElement.INSTANCE) return "empty";
        if (e instanceof ListPoolElement l) { StringJoiner j = new StringJoiner(";", "list[", "]"); for (StructurePoolElement x : l.getElements()) j.add(element(x)); return j.toString(); }
        if (e instanceof FeaturePoolElement f) return "feature:" + ((Holder<?>) field(FeaturePoolElement.class, "feature").get(f)).unwrapKey().orElseThrow().identifier();
        String kind = e instanceof LegacySinglePoolElement ? "legacy:" : "single:";
        return kind + ((SinglePoolElement) e).getTemplateLocation();
    }
    static String piece(PoolElementStructurePiece p) throws Exception {
        StringBuilder b = new StringBuilder(element(p.getElement()) + "|" + p3(p.getPosition()) + "|" + p.getRotation().getSerializedName() + "|" + box(p.getBoundingBox()) + "|" + p.getGroundLevelDelta() + "|");
        for (JigsawJunction j : p.getJunctions()) b.append(j.getSourceX() + "," + j.getSourceGroundY() + "," + j.getSourceZ() + "," + j.getDeltaY() + "," + j.getDestProjection().getName() + ";");
        return b.toString();
    }

    static StructureStart start(Holder<Structure> s, FlatLevelSource gen, long seed, ChunkPos chunk, Predicate<Holder<Biome>> biome) {
        return s.value().generate(s, Level.OVERWORLD, reg, gen, plains, randomState.createClimateSampler(SamplerContext.EMPTY_UNCACHED), randomState, templates, seed, chunk, 0, HEIGHTS, biome);
    }

    static Method SETTINGS;
    static void pieceBlocks(Hash h, WorldGenLevel level, StructurePoolElement e, PoolElementStructurePiece p, BlockPos ref, LiquidSettings liquid, boolean full) throws Exception {
        if (e instanceof ListPoolElement l) { for (StructurePoolElement x : l.getElements()) pieceBlocks(h, level, x, p, ref, liquid, full); return; }
        if (e instanceof FeaturePoolElement) { h.line(element(e) + " " + p3(p.getPosition())); return; }
        if (!(e instanceof SinglePoolElement s)) return;
        StructureTemplate t = templates.getOrCreate(s.getTemplateLocation());
        if (palettes(t).isEmpty() || t.getSize().getX() < 1 || t.getSize().getY() < 1 || t.getSize().getZ() < 1) return;
        StructurePlaceSettings set = (StructurePlaceSettings) SETTINGS.invoke(s, p.getRotation(), BoundingBox.infinite(), liquid, false);
        h.line(set.shouldApplyWaterlogging() ? "w1" : "w0");
        for (StructureTemplate.StructureBlockInfo b : StructureTemplate.processBlockInfos(level, p.getPosition(), ref, set, set.getRandomPalette(palettes(t), p.getPosition()).blocks()))
            h.line(block(b.pos(), b.state().rotate(p.getRotation()), b.nbt(), full));
    }

    /** cases：每种地形取几个种子加区块；verbose：每片一行明细写进进仓库的文件。 */
    static void structures(PrintWriter w, PrintWriter d, Predicate<String> want, int cases, boolean verbose, boolean realBiome) throws Exception {
        Field liquid = field(PoolElementStructurePiece.class, "liquidSettings");
        int n = 0, pieces = 0;
        for (var e : sorted(Registries.STRUCTURE)) {
            if (!want.test(e.getKey()) || !(e.getValue().value() instanceof JigsawStructure)) continue;
            n++;
            for (FlatLevelSource gen : new FlatLevelSource[]{flat, hill}) for (int i = 0; i < cases; i++) {
                long seed = SEEDS[i % SEEDS.length];
                ChunkPos chunk = new ChunkPos(CHUNKS[i][0], CHUNKS[i][1]);
                HolderSet<Biome> biomes = e.getValue().value().biomes();
                StructureStart s = start(e.getValue(), gen, seed, chunk, realBiome ? biomes::contains : b -> true);
                String head = e.getKey() + "|" + (gen == flat ? "flat" : "hills") + "|" + seed + "|" + chunk.x() + "," + chunk.z();
                Hash h = new Hash();
                List<String> lines = new ArrayList<>();
                WorldGenLevel level = verbose ? world(seed) : null;
                BlockPos ref = null;
                for (StructurePiece q : s.getPieces()) {
                    PoolElementStructurePiece p = (PoolElementStructurePiece) q;
                    String l = piece(p);
                    h.line(l);
                    if (ref == null) { BlockPos c = p.getBoundingBox().getCenter(); ref = new BlockPos(c.getX(), p.getBoundingBox().minY(), c.getZ()); }
                    if (verbose) {
                        Hash bh = new Hash();
                        pieceBlocks(bh, level, p.getElement(), p, ref, (LiquidSettings) liquid.get(p), ours(e.getKey()));
                        l += "|" + bh.n + "|" + bh;
                    }
                    lines.add(l);
                }
                pieces += lines.size();
                w.println("@" + head + "|" + h.n + "|" + (s.isValid() ? box(s.getBoundingBox()) : "-") + "|" + h);
                if (verbose) lines.forEach(w::println);
                d.println("@" + head);
                lines.forEach(d::println);
            }
        }
        System.out.println("结构 " + n + "，片 " + pieces);
    }

    // ---------- 选址 ----------
    static ChunkGeneratorStructureState state(long seed, BiomeSource biomes) {
        return ChunkGeneratorStructureState.createForNormal(randomState, seed, ChunkPos.ZERO, biomes, reg.lookupOrThrow(Registries.STRUCTURE_SET));
    }
    static BiomeSource checker() {
        var b = reg.lookupOrThrow(Registries.BIOME);
        return new CheckerboardColumnBiomeSource(HolderSet.direct(b.getOrThrow(Biomes.OCEAN), b.getOrThrow(Biomes.PLAINS), b.getOrThrow(Biomes.DESERT), b.getOrThrow(Biomes.RIVER)), 3);
    }

    static void placement(PrintWriter w, Predicate<String> want) throws Exception {
        int n = 0;
        for (var e : sorted(Registries.STRUCTURE_SET)) {
            if (!want.test(e.getKey())) continue;
            StructurePlacement p = e.getValue().value().placement();
            n++;
            for (int i = 0; i < 3; i++) {
                if (p instanceof ConcentricRingsStructurePlacement ring) {
                    for (boolean fixed : new boolean[]{true, false}) {
                        List<ChunkPos> l = state(SEEDS[i], fixed ? plains : checker()).getRingPositionsFor(ring);
                        w.println("rings|" + e.getKey() + "|" + (fixed ? "plains" : "checker") + "|" + SEEDS[i] + "|" + (l == null ? "-" : l.stream().map(c -> c.x() + "," + c.z()).collect(Collectors.joining(" "))));
                    }
                    continue;
                }
                ChunkGeneratorStructureState s = state(SEEDS[i], plains);
                Hash h = new Hash();
                for (int x = -100; x < 100; x++) for (int z = -100; z < 100; z++) if (p.isStructureChunk(s, x, z)) h.line(x + " " + z);
                w.println("spread|" + e.getKey() + "|" + SEEDS[i] + "|" + h.n + "|" + h);
            }
        }
        System.out.println("结构集 " + n);
    }

    /** 真的跑 ChunkGenerator.createStructures：看起点区块里挑中了哪个结构。 */
    static void weighted(PrintWriter w) throws Exception {
        String id = "t:weighted";
        var holder = reg.lookupOrThrow(Registries.STRUCTURE_SET).getOrThrow(ResourceKey.create(Registries.STRUCTURE_SET, Identifier.parse(id)));
        StructureSet set = holder.value();
        PalettedContainerFactory f = PalettedContainerFactory.create(reg);
        StructureManager sm = new StructureManager(null, null, null);
        // 只放这一个结构集：别的集先在同一区块放了 t:depth 的话，原版会整个跳过这个集，记下的就不是它挑的
        ChunkGeneratorStructureState s = ChunkGeneratorStructureState.createForFlat(randomState, SEEDS[1], ChunkPos.ZERO, plains, Stream.of(holder));
        int left = 200;
        for (int x = 0; left > 0; x++) for (int z = 0; z < 60 && left > 0; z++) {
            if (!set.placement().isStructureChunk(s, x, z)) continue;
            left--;
            ProtoChunk chunk = new ProtoChunk(new ChunkPos(x, z), UpgradeData.EMPTY, HEIGHTS, f, null);
            hill.createStructures(reg, s, sm, chunk, templates, Level.OVERWORLD);
            String got = "-";
            for (StructureSet.StructureSelectionEntry e : set.structures()) {
                StructureStart st = chunk.getStartForStructure(e.structure().value());
                if (st != null && st.isValid()) got = e.structure().unwrapKey().orElseThrow().identifier().toString();
            }
            w.println("weighted|" + id + "|" + SEEDS[1] + "|" + x + "," + z + "|" + got);
        }
    }

    // ---------- 密度 ----------
    static void beard() throws Exception {
        try (PrintWriter w = open(out, "beard.txt")) {
            BoundingBox b = new BoundingBox(3, 64, 5, 13, 72, 12);
            List<JigsawJunction> js = List.of(new JigsawJunction(14, 65, 8, 0, StructureTemplatePool.Projection.RIGID), new JigsawJunction(-2, 60, 20, 1, StructureTemplatePool.Projection.TERRAIN_MATCHING));
            for (TerrainAdjustment a : TerrainAdjustment.values()) for (int delta : new int[]{1, 4}) {
                Beardifier k = new Beardifier(List.of(new Beardifier.Rigid(b, a, delta)), js, b.inflatedBy(24));
                for (int y = b.minY() - 14; y <= b.maxY() + 14; y++) {
                    int at = y;
                    Hash h = new Hash();
                    for (int x = b.minX() - 14; x <= b.maxX() + 14; x++) for (int z = b.minZ() - 14; z <= b.maxZ() + 14; z++)
                        h.line(String.format("%08x", Float.floatToRawIntBits(k.sampleValue(SamplerContext.EMPTY_UNCACHED, x, y, z) + 0.0f)));
                    String few = IntStream.range(0, 6).mapToObj(i -> String.format("%08x", Float.floatToRawIntBits(k.sampleValue(SamplerContext.EMPTY_UNCACHED, 2 * i, at, 3 + 3 * i) + 0.0f))).collect(Collectors.joining(" "));
                    w.println(a.getSerializedName() + "|" + delta + "|" + y + "|" + few + "|" + h);
                }
            }
        }
    }

    static void beardReal(PrintWriter w, String id) throws Exception {
        Holder<Structure> s = reg.lookupOrThrow(Registries.STRUCTURE).getOrThrow(ResourceKey.create(Registries.STRUCTURE, Identifier.parse(id)));
        StructureStart st = start(s, hill, SEEDS[1], new ChunkPos(-7, 13), b -> true);
        StructureManager sm = new StructureManager(null, null, null) {
            @Override public List<StructureStart> startsForStructure(int x, int z, Predicate<Structure> m) { return m.test(s.value()) ? List.of(st) : List.of(); }
        };
        BlockPos c = st.getBoundingBox().getCenter();
        int cx = c.getX() >> 4, cz = c.getZ() >> 4;
        for (int dx = -1; dx <= 1; dx++) for (int dz = -1; dz <= 1; dz++) {
            ChunkPos p = new ChunkPos(cx + dx, cz + dz);
            Beardifier k = Beardifier.forStructuresInChunk(sm, p);
            Hash h = new Hash();
            int nonzero = 0;
            for (int x = 0; x < 16; x += 3) for (int z = 0; z < 16; z += 3) for (int y = st.getBoundingBox().minY() - 30; y <= st.getBoundingBox().maxY() + 30; y += 2) {
                float v = k.sampleValue(SamplerContext.EMPTY_UNCACHED, p.getMinBlockX() + x, y, p.getMinBlockZ() + z) + 0.0f;
                if (v != 0) nonzero++;
                h.line(String.format("%08x", Float.floatToRawIntBits(v)));
            }
            w.println("beard|" + id + "|" + SEEDS[1] + "|-7,13|" + p.x() + "," + p.z() + "|" + nonzero + "|" + h);
        }
    }

    public static void main(String[] a) throws Exception {
        if (a.length != 5 || !(a[4].equals("all") || a[4].equals("pack"))) throw new IllegalArgumentException("用法：Dump <测试包目录> <数据包 jar> <输出目录> <明细目录> <all|pack>");
        out = Path.of(a[2]);
        detail = Path.of(a[3]);
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PALETTES = field(StructureTemplate.class, "palettes");
        SETTINGS = SinglePoolElement.class.getDeclaredMethod("getSettings", Rotation.class, BoundingBox.class, LiquidSettings.class, boolean.class);
        SETTINGS.setAccessible(true);
        Path tmp = Files.createTempDirectory("rmc-test-structure");
        try (FileSystem zip = FileSystems.newFileSystem(Path.of(a[1]))) {
            load(List.of(vanilla(), dir("test", Path.of(a[0])), dir("katters", zip.getPath("/"))), tmp);
            Predicate<String> test = s -> s.startsWith("t:"), jars = s -> !s.startsWith("t:");
            blocks();
            mirrors();
            randoms();
            beard();
            try (PrintWriter w = open(out, "pack.txt"); PrintWriter d = open(detail, "pack.txt")) {
                templateHashes(w, test);
                w.println("== processors");
                processors(w, d, test, "t:proc");
                w.println("== structures");
                structures(w, d, test, 4, true, true);
                w.println("== placement");
                placement(w, test);
                weighted(w);
            }
            if (a[4].equals("pack")) { System.out.println("完成（只做了测试包）"); System.exit(0); }
            try (PrintWriter w = open(out, "jar_templates.txt"); PrintWriter d = open(detail, "jar_templates.txt")) {
                templateHashes(w, jars);
                w.println("== processors");
                processors(w, d, jars, null);
            }
            try (PrintWriter w = open(out, "jar_pieces.txt"); PrintWriter d = open(detail, "jar_pieces.txt")) {
                structures(w, d, s -> s.startsWith("minecraft:abandoned_camp") || s.equals("minecraft:village_plains"), 4, true, false);
            }
            try (PrintWriter w = open(out, "jar_structures.txt"); PrintWriter d = open(detail, "jar_structures.txt")) {
                w.println("counts|" + sorted(Registries.TEMPLATE_POOL).stream().filter(e -> jars.test(e.getKey())).count() + "|" + sorted(Registries.PROCESSOR_LIST).stream().filter(e -> jars.test(e.getKey())).count()
                    + "|" + sorted(Registries.STRUCTURE).stream().filter(e -> jars.test(e.getKey()) && e.getValue().value() instanceof JigsawStructure).count() + "|" + sorted(Registries.STRUCTURE_SET).stream().filter(e -> jars.test(e.getKey())).count());
                w.println("== structures");
                structures(w, d, jars, 8, false, false);
                w.println("== placement");
                placement(w, jars);
                beardReal(w, "minecraft:village_plains");
                beardReal(w, "minecraft:trial_chambers");
            }
        }
        System.out.println("完成");
        System.exit(0);
    }
}
