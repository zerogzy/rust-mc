// 导出地物的方块表和对照数据（openspec 变更 levelgen-features，design.md D2、D7）。用法见 导出.sh
// 文件格式见 crates/levelgen/tests/data/features/README.md
import com.google.gson.JsonParser;
import com.mojang.serialization.*;
import java.io.*;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.stream.*;
import java.util.zip.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.resources.*;
import net.minecraft.server.RegistryLayer;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.MultiPackResourceManager;
import net.minecraft.tags.TagLoader;
import net.minecraft.util.valueproviders.*;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.densityfunction.*;
import net.minecraft.world.level.levelgen.feature.*;
import net.minecraft.world.level.levelgen.heightproviders.HeightProvider;
import net.minecraft.world.level.levelgen.placement.*;
import net.minecraft.world.level.material.*;
import net.minecraft.world.phys.shapes.*;

public class Dump {
    static final long[] SEEDS = {0L, 12345L, -4172144997902289642L};
    /** 只放在地下的，不做（design.md「地物类型清单」）。矿另按 ore_ 开头认，lake、spring 等整类不做的也列在这里。 */
    static final Set<String> UNDERGROUND = Set.of("lake_lava_surface", "lake_lava_underground", "rooted_sulfur_spring", "sulfur_pool", "amethyst_geode",
        "large_dripstone", "fossil_lower", "fossil_upper", "monster_room", "monster_room_deep", "underwater_magma", "cave_vines", "classic_vines_cave_feature",
        "glow_lichen", "lush_caves_ceiling_vegetation", "lush_caves_clay", "lush_caves_vegetation", "rooted_azalea_tree", "spore_blossom", "dripstone_cluster",
        "pointed_dripstone", "sculk_vein", "sulfur_spike", "sulfur_spike_cluster", "spring_lava", "spring_lava_frozen", "spring_water");
    static final Set<Class<?>> DONE = Set.of(TreeFeature.class, SimpleBlockFeature.class, RandomSelectorFeature.class, OverlayFeature.class, FallenTreeFeature.class,
        WeightedRandomSelectorFeature.class, DiskFeature.class, BlockColumnFeature.class, CoralTreeFeature.class, CoralClawFeature.class, TemplateFeature.class,
        SimpleRandomSelectorFeature.class, BambooFeature.class, IcebergFeature.class, RandomBooleanSelectorFeature.class, VegetationPatchFeature.class,
        VinesFeature.class, HugeBrownMushroomFeature.class, HugeRedMushroomFeature.class, BlockBlobFeature.class, BlueIceFeature.class, SpikeFeature.class,
        SnowAndFreezeFeature.class, NoOpFeature.class);

    static boolean skipped(String name) { return name.startsWith("ore_") || UNDERGROUND.contains(name); }

    static String path(ResourceKey<?> k) { return k.identifier().getPath(); }

    // ---------- 方块表 ----------

    static void blocks(PrintStream o) {
        Map<FluidState, Integer> fluids = new LinkedHashMap<>();
        fluids.put(Fluids.EMPTY.defaultFluidState(), 0);
        StringBuilder out = new StringBuilder();
        for (Block b : BuiltInRegistries.BLOCK) {
            var states = b.getStateDefinition().getPossibleStates();
            out.append(BuiltInRegistries.BLOCK.getKey(b)).append('|');
            out.append(b.getStateDefinition().getProperties().stream().map(Dump::property).collect(Collectors.joining(";")));
            out.append('|').append(states.indexOf(b.defaultBlockState())).append('|');
            String last = null;
            int run = 0;
            StringJoiner runs = new StringJoiner(" ");
            for (BlockState s : states) {
                int fluid = fluids.computeIfAbsent(s.getFluidState(), k -> fluids.size());
                String flags = Integer.toHexString(flags(s)) + (fluid == 0 ? "" : "." + fluid);
                if (flags.equals(last)) { run++; continue; }
                if (last != null) runs.add(run == 1 ? last : last + "*" + run);
                last = flags;
                run = 1;
            }
            runs.add(run == 1 ? last : last + "*" + run);
            out.append(runs).append('\n');
        }
        o.println(fluids.keySet().stream().map(f -> BuiltInRegistries.FLUID.getKey(f.getType()) + "," + f.getAmount() + "," + (f.isSource() ? 1 : 0)
            + "," + (f.getValues().anyMatch(v -> v.toString().equals("falling=true")) ? 1 : 0)).collect(Collectors.joining(" ")));
        o.print(out);
    }

    static <T extends Comparable<T>> String property(net.minecraft.world.level.block.state.properties.Property<T> p) {
        return p.getName() + "=" + p.getPossibleValues().stream().map(p::getName).collect(Collectors.joining(","));
    }

    /** 各位的意思见 crates/levelgen/src/feature/blocks.rs。 */
    static int flags(BlockState s) {
        var at = BlockPos.ZERO;
        var none = EmptyBlockGetter.INSTANCE;
        int f = 0;
        if (s.isAir()) f |= 1;
        if (s.isSolid()) f |= 1 << 1;
        if (s.isSolidRender()) f |= 1 << 2;
        if (s.canBeReplaced()) f |= 1 << 3;
        if (s.hasBlockEntity()) f |= 1 << 4;
        if (s.liquid()) f |= 1 << 5;
        VoxelShape collision = s.getCollisionShape(none, at);
        for (Direction d : Direction.values()) {
            if (s.isFaceSturdy(none, at, d)) f |= 1 << (6 + d.ordinal());
            if (Block.isFaceFull(collision, d)) f |= 1 << (12 + d.ordinal());
        }
        // 幽匿斑块用六面的碰撞标记判定整格碰撞箱。逐状态核实，免得新方块让两种判法分岔。
        if (s.isCollisionShapeFullBlock(none, at) != (((f >> 12) & 63) == 63)) throw new IllegalStateException("碰撞箱不是整格却六面全满，或反之：" + s);
        if (s.isFaceSturdy(none, at, Direction.UP, SupportType.CENTER)) f |= 1 << 18;
        if (!collision.getFaceShape(Direction.UP).isEmpty()) f |= 1 << 19;
        if (s.isFaceSturdy(none, at, Direction.DOWN, SupportType.CENTER)) f |= 1 << 20;
        if (igniteOdds(s) > 0) f |= 1 << 21;
        return f;
    }

    /** 火能不能靠它活着（FireBlock.canBurn，私有的）。 */
    static int igniteOdds(BlockState s) {
        try {
            var m = FireBlock.class.getDeclaredMethod("getIgniteOdds", BlockState.class);
            m.setAccessible(true);
            return (int) m.invoke(Blocks.FIRE, s);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }

    // ---------- 零件 ----------

    /** HashSet 的遍历次序：斜着错开的一片（s[5] 不是 0）会大量撞桶，变成红黑树。 */
    static void sets(PrintStream o) {
        int[][] shapes = {{0, 64, 0, 1, 1, 0}, {8, 63, 8, 4, 1, 0}, {-7, 70, 25, 6, 1, 0}, {100, 65, -300, 3, 4, 0}, {30000, 71, -12345, 4, 6, 0}, {5, 64, 5, 6, 1, 63}, {-40, 70, 9, 9, 1, 63}, {-1000, 90, 2000, 8, 2, 95}, {0, 64, 0, 5, 3, 31}};
        for (String kind : List.of("list", "pop")) for (int[] s : shapes) {
            Set<BlockPos> set = new HashSet<>();
            for (int x = -s[3]; x <= s[3]; x++) for (int z = -s[3]; z <= s[3]; z++) for (int y = 0; y < s[4]; y++) set.add(new BlockPos(s[0] + x + z * s[5], s[1] + y, s[2] + z));
            List<BlockPos> out = new ArrayList<>(set);
            if (kind.equals("pop")) {
                // 取一个删一个，隔一个再放进去一个，和树叶算距离时的用法一样
                out.clear();
                while (!set.isEmpty()) {
                    var i = set.iterator();
                    BlockPos p = i.next();
                    i.remove();
                    out.add(p);
                    int n = out.size();
                    if (n % 2 == 0 && n < 400) set.add(p.offset(3, n % 3 - 1, 2));
                }
            }
            o.print(kind + " " + Arrays.stream(s).mapToObj(Integer::toString).collect(Collectors.joining(" ")));
            for (BlockPos p : out) o.print(" " + p.getX() + "," + p.getY() + "," + p.getZ());
            o.println();
        }
    }

    static void random(PrintStream o) {
        for (long seed : SEEDS) for (int[] at : new int[][]{{0, 0}, {16, -32}, {-160000, 480000}}) {
            WorldgenRandom r = new WorldgenRandom(new XoroshiroRandomSource(1L));
            long d = r.setDecorationSeed(seed, at[0], at[1]);
            o.print("random " + seed + " " + at[0] + " " + at[1] + " " + d);
            for (int[] f : new int[][]{{0, 0}, {37, 9}}) {
                r.setFeatureSeed(d, f[0], f[1]);
                o.print(" feature:" + f[0] + "/" + f[1]);
                for (int i = 0; i < 3; i++) {
                    for (int b : new int[]{1, 3, 16, 60, 1 << 30, (1 << 30) + 1}) o.print(" bounded/" + b + ":" + r.nextInt(b));
                    o.print(" int:" + r.nextInt() + " long:" + r.nextLong() + " bool:" + r.nextBoolean() + " float:" + Integer.toHexString(Float.floatToRawIntBits(r.nextFloat())));
                    o.print(" double:" + Long.toHexString(Double.doubleToRawLongBits(r.nextDouble())) + " gaussian:" + Long.toHexString(Double.doubleToRawLongBits(r.nextGaussian())));
                }
            }
            o.println();
        }
    }

    static void providers(PrintStream o, Gen gen) {
        var ops = Gen.world.createSerializationContext(JsonOps.INSTANCE);
        var level = Region.of(Map.of(0L, gen.emptyChunk(0, 0)), new ChunkPos(0, 0), 0, null, null);
        var context = new WorldGenerationContext(gen.generator, level);
        String[] ints = {"3", "{'type':'constant','value':-2}", "{'type':'uniform','min_inclusive':-4,'max_inclusive':9}", "{'type':'biased_to_bottom','min_inclusive':2,'max_inclusive':14}",
            "{'type':'very_biased_to_bottom','min_inclusive':1,'max_inclusive':30}", "{'type':'clamped','source':{'type':'uniform','min_inclusive':-8,'max_inclusive':8},'min_inclusive':-3,'max_inclusive':2}",
            "{'type':'clamped_normal','mean':4.5,'deviation':3.0,'min_inclusive':-2,'max_inclusive':9}", "{'type':'trapezoid','min':-7,'max':7,'plateau':0}",
            "{'type':'trapezoid','min':-3,'max':12,'plateau':4}", "{'type':'trapezoid','min':0,'max':5,'plateau':5}",
            "{'type':'weighted_list','distribution':[{'data':0,'weight':9},{'data':{'type':'uniform','min_inclusive':5,'max_inclusive':7},'weight':4}]}"};
        for (String s : ints) sample(o, "int", s, r -> IntProviders.CODEC.parse(ops, JsonParser.parseString(s.replace('\'', '"'))).getOrThrow().sample(r));
        String[] heights = {"{'absolute':12}", "{'type':'constant','value':{'below_top':5}}", "{'type':'uniform','min_inclusive':{'above_bottom':3},'max_inclusive':{'absolute':100}}",
            "{'type':'uniform','min_inclusive':{'absolute':9},'max_inclusive':{'absolute':3}}",
            "{'type':'biased_to_bottom','min_inclusive':{'absolute':-10},'max_inclusive':{'absolute':40},'inner':4}", "{'type':'very_biased_to_bottom','min_inclusive':{'above_bottom':0},'max_inclusive':{'below_top':8},'inner':8}",
            "{'type':'trapezoid','min_inclusive':{'absolute':-16},'max_inclusive':{'absolute':112}}", "{'type':'trapezoid','min_inclusive':{'absolute':0},'max_inclusive':{'absolute':30},'plateau':11}",
            "{'type':'weighted_list','distribution':[{'data':{'absolute':1},'weight':1},{'data':{'type':'uniform','min_inclusive':{'absolute':5},'max_inclusive':{'absolute':9}},'weight':3}]}"};
        for (String s : heights) sample(o, "height", s, r -> HeightProvider.CODEC.parse(ops, JsonParser.parseString(s.replace('\'', '"'))).getOrThrow().sample(r, context));
    }

    static void sample(PrintStream o, String kind, String json, java.util.function.ToIntFunction<WorldgenRandom> f) {
        for (long seed : new long[]{1, 77}) {
            WorldgenRandom r = new WorldgenRandom(new XoroshiroRandomSource(seed));
            o.print(kind + " " + json.replace('\'', '"') + " " + seed);
            for (int i = 0; i < 40; i++) o.print(" " + f.applyAsInt(r));
            o.println(" next:" + r.nextLong());
        }
    }

    static List<FeatureSorter.StepFeatureData> order(Gen gen) throws Exception {
        Field f = ChunkGenerator.class.getDeclaredField("featuresPerStep");
        f.setAccessible(true);
        return ((java.util.function.Supplier<List<FeatureSorter.StepFeatureData>>) f.get(gen.generator)).get();
    }

    static String name(PlacedFeature f) { return path(Gen.world.lookupOrThrow(Registries.PLACED_FEATURE).getResourceKey(f).orElseThrow()); }

    // ---------- 真实地形上的整套装饰 ----------

    static class World {
        final Gen gen;
        final Map<Long, ProtoChunk> chunks = new HashMap<>();

        World(Gen gen) { this.gen = gen; }

        ProtoChunk chunk(int cx, int cz) {
            return chunks.computeIfAbsent(ChunkPos.pack(cx, cz), k -> {
                NoiseChunk noise = gen.noiseChunk(cx, cz);
                ProtoChunk c = gen.fill(noise, cx, cz);
                gen.surface(noise, c);
                c.setPersistedStatus(ChunkStatus.TERRAIN);
                return c;
            });
        }

        Region region(int cx, int cz) {
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) chunk(cx + dx, cz + dz);
            var random = gen.state.getOrCreateRandomFactory(Identifier.withDefaultNamespace("worldgen_region_random")).at(new ChunkPos(cx, cz).getWorldPosition());
            return Region.of(chunks, new ChunkPos(cx, cz), gen.seed, random, gen.biomeManager);
        }
    }

    static Set<Holder<Biome>> possible(Gen gen, int cx, int cz) {
        Set<Holder<Biome>> out = new LinkedHashSet<>();
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) gen.biomeChunk(cx + dx, cz + dz).collectBiomesInPalette(out);
        return out;
    }

    /** 原版 applyBiomeDecoration 去掉结构、跳过不做的地物。 */
    static Region decorate(World world, List<FeatureSorter.StepFeatureData> steps, int cx, int cz) {
        Gen gen = world.gen;
        Region level = world.region(cx, cz);
        BlockPos origin = new BlockPos(cx * 16, -64, cz * 16);
        WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(0L));
        long seed = random.setDecorationSeed(gen.seed, origin.getX(), origin.getZ());
        FeaturePlacer placer = new FeaturePlacer(level, gen.generator);
        Set<Holder<Biome>> biomes = possible(gen, cx, cz);
        for (int step = 0; step < steps.size(); step++) {
            var data = steps.get(step);
            TreeSet<Integer> here = new TreeSet<>();
            for (var b : biomes) {
                var list = gen.generator.getBiomeGenerationSettings(b).features();
                if (step < list.size()) for (var f : list.get(step)) here.add(data.indexMapping().applyAsInt(f.value()));
            }
            for (int i : here) {
                PlacedFeature f = data.features().get(i);
                if (skipped(name(f))) continue;
                random.setFeatureSeed(seed, i, step);
                placer.placeWithBiomeCheck(f, random, origin);
            }
        }
        return level;
    }

    /** 状态一行一种：名字后面是位置，相对给的原点。 */
    static String changes(SortedMap<String, List<BlockPos>> changes, int ox, int oy, int oz) {
        StringBuilder s = new StringBuilder();
        for (var e : changes.entrySet()) {
            s.append(e.getKey());
            for (BlockPos p : e.getValue()) s.append(' ').append(p.getX() - ox).append(',').append(p.getY() - oy).append(',').append(p.getZ() - oz);
            s.append('\n');
        }
        return s.toString();
    }

    /** 每种群系挑一个中心是它的区块。种子 0 尽量全，别的种子只取一部分。 */
    static Map<String, ChunkPos> pick(Gen gen, int limit) {
        Map<String, ChunkPos> out = new LinkedHashMap<>();
        var resolver = gen.generator.getBiomeSource().createResolver(gen.state.createClimateSampler(SamplerContext.EMPTY_UNCACHED));
        for (int r = 0; r <= 1400 && out.size() < limit; r += 7) {
            for (int[] p : r == 0 ? new int[][]{{0, 0}} : ring(r)) {
                var b = resolver.getNoiseBiome(p[0] * 4 + 2, 16, p[1] * 4 + 2);
                String n = path(b.unwrapKey().orElseThrow());
                if (!n.equals("lush_caves") && !n.equals("dripstone_caves") && !n.equals("deep_dark") && !n.equals("sulfur_caves")) out.putIfAbsent(n, new ChunkPos(p[0], p[1]));
                if (out.size() >= limit) break;
            }
        }
        return out;
    }

    static int[][] ring(int r) {
        List<int[]> l = new ArrayList<>();
        int step = Math.max(7, r / 12);
        for (int i = -r; i < r; i += step) { l.add(new int[]{i, -r}); l.add(new int[]{r, i}); l.add(new int[]{-i, r}); l.add(new int[]{-r, -i}); }
        return l.toArray(int[][]::new);
    }

    static List<BlockPos> positions(Region level, Gen gen, PlacedFeature f, WorldgenRandom random, BlockPos origin) {
        PlacementContext context = new PlacementContext(level, gen.generator, Optional.of(f));
        List<BlockPos> now = List.of(origin);
        // 和 FeaturePlacer 一样深度优先：每个位置走完全部修饰器再轮到下一个
        List<BlockPos> out = new ArrayList<>();
        walk(context, f.placement(), 0, random, origin, out);
        return out;
    }

    static void walk(PlacementContext context, List<PlacementModifier> list, int i, WorldgenRandom random, BlockPos at, List<BlockPos> out) {
        if (i == list.size()) { out.add(at); return; }
        List<BlockPos> next = new ArrayList<>();
        list.get(i).modify(context, random, at, p -> next.add(p.immutable()));
        for (BlockPos p : next) walk(context, list, i + 1, random, p, out);
    }

    record Part(StringBuilder positions, Map<String, String> files) {}

    static Part real(long seed, NoiseGeneratorSettings settings, int limit) throws Exception {
        Gen gen = new Gen(seed, settings);
        var steps = order(gen);
        Part out = new Part(new StringBuilder(), new TreeMap<>());
        Set<String> placed = new HashSet<>();
        var picked = pick(gen, limit);
        for (var e : picked.entrySet()) {
            int cx = e.getValue().x(), cz = e.getValue().z();
            World world = new World(gen);
            if (seed == 0) {
                StringBuilder lines = new StringBuilder();
                Region level = world.region(cx, cz);
                Set<PlacedFeature> here = new LinkedHashSet<>();
                for (var b : possible(gen, cx, cz)) for (var l : gen.generator.getBiomeGenerationSettings(b).features()) for (var f : l) here.add(f.value());
                for (PlacedFeature f : here) {
                    String n = name(f);
                    if (skipped(n) || placed.contains(n)) continue;
                    int found = 0;
                    for (int i = 0; i < 4000 && found < 2; i++) {
                        WorldgenRandom random = new WorldgenRandom(new XoroshiroRandomSource(i));
                        var at = positions(level, gen, f, random, new BlockPos(cx * 16, -64, cz * 16));
                        if (at.isEmpty() && i != 0) continue;
                        if (!at.isEmpty()) found++;
                        lines.append("place ").append(n).append(' ').append(i);
                        for (BlockPos p : at) lines.append(' ').append(p.getX()).append(',').append(p.getY()).append(',').append(p.getZ());
                        lines.append(" next:").append(random.nextLong()).append('\n');
                    }
                    if (found > 0) placed.add(n);
                }
                out.positions.append("chunk ").append(seed).append(' ').append(cx).append(' ').append(cz).append('\n').append(lines);
            }
            Region level = decorate(world, steps, cx, cz);
            out.files.put("decorate/" + seed + "/" + cx + "_" + cz + "_" + e.getKey() + ".txt", changes(level.changes(), cx * 16, 0, cz * 16));
        }
        System.err.println("种子 " + seed + "：" + picked.size() + " 个群系 " + picked.keySet());
        if (seed == 0) for (String biome : List.of("forest", "jungle", "swamp")) {
            ChunkPos c = picked.get(biome);
            if (c == null) throw new IllegalStateException("没找到 " + biome);
            World world = new World(gen);
            Map<BlockPos, BlockState> before = new LinkedHashMap<>();
            for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) decorate(world, steps, c.x() + dx, c.z() + dz).before.forEach(before::putIfAbsent);
            SortedMap<String, List<BlockPos>> now = new TreeMap<>();
            for (var b : before.entrySet()) {
                BlockPos p = b.getKey();
                BlockState s = world.chunk(p.getX() >> 4, p.getZ() >> 4).getBlockState(p);
                if (s != b.getValue()) now.computeIfAbsent(Region.name(s), k -> new ArrayList<>()).add(p);
            }
            for (var l : now.values()) l.sort(Comparator.<BlockPos>comparingInt(BlockPos::getX).thenComparingInt(BlockPos::getY).thenComparingInt(BlockPos::getZ));
            out.files.put("region/" + seed + "/" + c.x() + "_" + c.z() + "_" + biome + ".txt", changes(now, c.x() * 16, 0, c.z() * 16));
        }
        return out;
    }

    // ---------- 人造地形上的单个地物 ----------

    static final String[] TERRAINS = {"grass", "hills", "sand", "ocean", "swamp", "snow", "ice", "cliff"};
    static final Map<String, String> BIOMES = Map.of("grass", "plains", "hills", "forest", "sand", "desert", "ocean", "warm_ocean", "swamp", "swamp", "snow", "snowy_plains", "ice", "frozen_ocean", "cliff", "jungle");

    /** 人造地形：(x, y, z) 处是什么。公式同 README.md。 */
    static BlockState terrain(String kind, int x, int y, int z) {
        BlockState air = Blocks.AIR.defaultBlockState(), water = Blocks.WATER.defaultBlockState();
        if (y < 0) return Blocks.STONE.defaultBlockState();
        switch (kind) {
            case "ocean": case "ice": {
                int floor = 44 + ((x >> 3) + (z >> 3) & 3);
                if (y < floor - 3) return Blocks.STONE.defaultBlockState();
                if (y <= floor) return ((x >> 2) + (z >> 2) & 1) == 0 ? Blocks.SAND.defaultBlockState() : (z >> 2 & 1) == 0 ? Blocks.DIRT.defaultBlockState() : Blocks.GRAVEL.defaultBlockState();
                if (kind.equals("ice") && (x & 7) < 3 && (z & 7) < 3 && y >= 55 && y <= 64) return Blocks.PACKED_ICE.defaultBlockState();
                return y < 63 ? water : air;
            }
            default: {
                int top = switch (kind) {
                    case "hills" -> 62 + ((x >> 2) + (z >> 2) & 3);
                    case "swamp" -> ((x >> 2) + (z >> 2) & 1) == 0 ? 62 : 60;
                    case "cliff" -> (x & 15) < 4 ? 80 : 63;
                    default -> 63;
                };
                if (y > top) return y < 63 && kind.equals("swamp") ? water : air;
                if (y < top - 3 || kind.equals("cliff") && top == 80) return Blocks.STONE.defaultBlockState();
                return switch (kind) {
                    case "sand" -> Blocks.SAND.defaultBlockState();
                    case "snow" -> Blocks.SNOW_BLOCK.defaultBlockState();
                    case "swamp" -> top == 60 ? ((z >> 2 & 2) == 0 ? Blocks.MUD : Blocks.DIRT).defaultBlockState() : (y == top ? Blocks.GRASS_BLOCK : Blocks.DIRT).defaultBlockState();
                    case "cliff" -> (y == top ? ((z >> 2 & 1) == 0 ? Blocks.PODZOL : Blocks.MYCELIUM) : Blocks.DIRT).defaultBlockState();
                    default -> (y == top ? Blocks.GRASS_BLOCK : Blocks.DIRT).defaultBlockState();
                };
            }
        }
    }

    static Map<Long, ProtoChunk> build(Gen gen, String kind) {
        Map<Long, ProtoChunk> out = new HashMap<>();
        for (int cx = -1; cx <= 1; cx++) for (int cz = -1; cz <= 1; cz++) {
            ProtoChunk c = gen.emptyChunk(cx, cz);
            BlockPos.MutableBlockPos p = new BlockPos.MutableBlockPos();
            for (int x = cx * 16; x < cx * 16 + 16; x++) for (int z = cz * 16; z < cz * 16 + 16; z++) for (int y = -64; y <= 80; y++) c.setBlockState(p.set(x, y, z), terrain(kind, x, y, z), 0);
            c.setPersistedStatus(ChunkStatus.TERRAIN);
            out.put(ChunkPos.pack(cx, cz), c);
        }
        return out;
    }

    static boolean done(Feature f) { return DONE.contains(f.getClass()) && f.getSubFeatures().allMatch(h -> DONE.contains(h.value().getClass())); }

    static final int[][] SPOTS = {{8, 8}, {3, 12}, {1, 5}, {13, 2}};

    /** 每个地物在每种地形上试几次，留下前 3 次有改动的和第 1 次没改动的。 */
    static Map<String, String> single(Gen gen) {
        Map<String, Map<Long, ProtoChunk>> worlds = new HashMap<>();
        for (String t : TERRAINS) worlds.put(t, build(gen, t));
        Map<String, String> out = new TreeMap<>();
        var registry = Gen.world.lookupOrThrow(Registries.FEATURE);
        for (var h : registry.listElements().sorted(Comparator.comparing(x -> path(x.key()))).toList()) {
            // 这两个序列只依赖斑块和简单方块。其他序列还可能用到这里没有加载的结构模板。
            if (!done(h.value()) && !Set.of("sculk_patch_ancient_city", "sculk_patch_deep_dark").contains(path(h.key()))) continue;
            StringBuilder s = new StringBuilder();
            for (String t : TERRAINS) {
                var biome = Gen.<Biome>get(Registries.BIOME, BIOMES.get(t));
                BiomeManager biomes = new BiomeManager((x, y, z) -> biome, 0L);
                int changed = 0, same = 0;
                for (int i = 0; i < 12 && changed < 3; i++) {
                    Region level = Region.of(worlds.get(t), new ChunkPos(0, 0), 0, new XoroshiroRandomSource(i), biomes);
                    int[] at = SPOTS[i & 3];
                    int y = level.getHeight((i & 1) == 0 ? Heightmap.Types.OCEAN_FLOOR : Heightmap.Types.WORLD_SURFACE, at[0], at[1]);
                    // 圆盘、珊瑚、冰刺一类要从地面那一格放起，别的从地面上面一格放
                    if (i % 3 == 2) y--;
                    // 蓝冰只长在水里、贴着浮冰的地方，上面的位置碰不到
                    if (path(h.key()).equals("blue_ice") && t.equals("ice")) {
                        at = new int[][]{{3, 9}, {8, 3}, {-1, 1}}[i % 3];
                        y = 55 + i * 5 % 9;
                    }
                    boolean placed = h.value().place(level, gen.generator, new WorldgenRandom(new XoroshiroRandomSource(i)), new BlockPos(at[0], y, at[1]));
                    var changes = level.changes();
                    if (changes.isEmpty() ? same++ == 0 : ++changed > 0)
                        s.append("place ").append(t).append(' ').append(at[0]).append(' ').append(y).append(' ').append(at[1]).append(' ').append(i).append(' ').append(placed).append('\n')
                            .append(changes(changes, 0, 0, 0));
                    // 放回去：先放进空气，免得残留的方块实体数据
                    for (var e : level.before.entrySet()) {
                        BlockPos p = e.getKey();
                        ProtoChunk c = worlds.get(t).get(ChunkPos.pack(p.getX() >> 4, p.getZ() >> 4));
                        c.removeBlockEntity(p);
                        c.setBlockState(p, e.getValue(), 0);
                    }
                }
            }
            out.put("single/" + path(h.key()) + ".txt", s.toString());
        }
        return out;
    }

    // ---------- ----------

    static PrintStream open(Path p) throws IOException { return new PrintStream(new BufferedOutputStream(new FileOutputStream(p.toFile())), false, StandardCharsets.UTF_8) { public void println(String s) { print(s); print('\n'); } public void println() { print('\n'); } }; }

    /** 同 Gen.boot，另把标签绑到方块注册表上：地物数据里引用的标签和 state.is 用的必须是同一批对象。 */
    static void boot() throws Exception {
        net.minecraft.SharedConstants.tryDetectVersion();
        net.minecraft.server.Bootstrap.bootStrap();
        PackResources pack = ServerPacksSource.createVanillaPackSource().fullResources();
        var resources = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(pack));
        var layers = RegistryLayer.createRegistryAccess();
        var tags = TagLoader.loadTagsForExistingRegistries(resources, layers.getLayer(RegistryLayer.STATIC));
        var context = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags);
        var pool = java.util.concurrent.Executors.newFixedThreadPool(2);
        Gen.world = RegistryDataLoader.load(resources, context, RegistryDataLoader.WORLD_REGISTRIES, pool).get();
        pool.shutdown();
        tags.forEach(Registry.PendingTags::apply);
    }

    public static void main(String[] args) throws Exception {
        long start = System.nanoTime();
        boot();
        Path table = Path.of(args[0]), dir = Path.of(args[1]);
        Files.createDirectories(dir);
        // 群系搜索记着上一次的结果，每个区块之前清掉，结果才和次序无关（同 地形导出/Dump.java）
        var preset = Gen.<MultiNoiseBiomeSourceParameterList>get(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, "overworld").value().parameters();
        Field index = Climate.ParameterList.class.getDeclaredField("index");
        index.setAccessible(true);
        Field lastResult = index.getType().getDeclaredField("lastResult");
        lastResult.setAccessible(true);
        ThreadLocal<?> last = (ThreadLocal<?>) lastResult.get(index.get(preset));
        Gen.beforeBiomes = last::remove;
        try (PrintStream o = open(table)) { blocks(o); }
        NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
        NoiseGeneratorSettings solid = Gen.settings(overworld, Gen.withoutCaves(overworld.noiseRouter().finalDensity()));
        Gen gen = new Gen(0, solid);
        Region.generator(gen.generator);
        try (PrintStream o = open(dir.resolve("random.txt"))) { random(o); }
        try (PrintStream o = open(dir.resolve("sets.txt"))) { sets(o); }
        try (PrintStream o = open(dir.resolve("providers.txt"))) { providers(o, gen); }
        try (PrintStream o = open(dir.resolve("order.txt"))) {
            var steps = order(gen);
            for (int i = 0; i < steps.size(); i++) for (PlacedFeature f : steps.get(i).features()) o.println(i + " " + name(f) + (skipped(name(f)) ? " skip" : ""));
        }
        var parts = IntStream.range(0, 4).parallel().mapToObj(i -> {
            try {
                return i == 3 ? new Part(new StringBuilder(), single(new Gen(0, solid))) : real(SEEDS[i], solid, i == 0 ? 99 : 14);
            } catch (Exception e) { throw new RuntimeException(e); }
        }).toList();
        try (PrintStream o = open(dir.resolve("positions.txt"))) { for (Part p : parts) o.print(p.positions); }
        SortedMap<String, String> files = new TreeMap<>();
        for (Part p : parts) files.putAll(p.files);
        try (var zip = new ZipOutputStream(new FileOutputStream(dir.resolve("features.zip").toFile()))) {
            zip.setLevel(9);
            for (var e : files.entrySet()) {
                ZipEntry z = new ZipEntry(e.getKey());
                z.setTimeLocal(java.time.LocalDateTime.of(2000, 1, 1, 0, 0));
                zip.putNextEntry(z);
                zip.write(e.getValue().getBytes(StandardCharsets.UTF_8));
                zip.closeEntry();
            }
        }
        System.err.println(files.size() + " 个文件，" + (System.nanoTime() - start) / 1000000000 + " 秒");
        System.exit(0);
    }
}
