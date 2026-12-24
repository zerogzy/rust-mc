// 导出世界生成的对照数据（openspec 变更 levelgen-noise，design.md D10）。用法见 导出.sh
// 浮点数一律写成位的十六进制。文件格式见 crates/levelgen/tests/data/README.md
import java.io.*;
import java.lang.reflect.Field;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import java.util.zip.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.resources.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.densityfunction.*;
import net.minecraft.world.level.levelgen.synth.*;

public class Dump {
    static final long[] SEEDS = {0L, 12345L, -4172144997902289642L};
    static final int[][] POINTS = {
        {0, 0, 0}, {1, 64, 1}, {-1, -1, -1}, {17, 63, -33}, {-1234, 100, 5678}, {4096, -64, -4096}, {100003, 319, -99991}, {-1500007, 40, 2300009},
        {29999980, 70, -29999980}, {333, -20, 777}, {-8, 8, 16}, {52, 130, -76}};

    static String hex(float f) { return Integer.toHexString(Float.floatToRawIntBits(f)); }
    static String hex(double d) { return Long.toHexString(Double.doubleToRawLongBits(d)); }
    static String path(Holder<?> h) { return h.unwrapKey().orElseThrow().identifier().toString(); }

    static RandomSource source(String kind, long seed) { return kind.equals("legacy") ? new LegacyRandomSource(seed) : new XoroshiroRandomSource(seed); }

    static void random(PrintStream o) {
        int[] bounds = {1, 2, 3, 10, 16, 100, 256, 1000003, 1 << 30, (1 << 30) + 1, Integer.MAX_VALUE};
        long[] seeds = {0, 1, -1, 12345, -4172144997902289642L, Long.MAX_VALUE, Long.MIN_VALUE};
        String[] names = {"minecraft:terrain", "minecraft:aquifer", "octave_-7", "", "世界"};
        for (String kind : new String[]{"xoroshiro", "legacy"}) for (long seed : seeds) {
            RandomSource r = source(kind, seed);
            StringBuilder s = new StringBuilder("sequence " + kind + " " + seed);
            for (int round = 0; round < 3; round++) {
                s.append(" int:").append(r.nextInt());
                for (int b : bounds) s.append(" bounded/").append(b).append(':').append(r.nextInt(b));
                s.append(" long:").append(r.nextLong()).append(" float:").append(hex(r.nextFloat())).append(" double:").append(hex(r.nextDouble()));
                s.append(" bool:").append(r.nextBoolean()).append(" gaussian:").append(hex(r.nextGaussian()));
            }
            o.println(s);
            PositionalRandomFactory f = source(kind, seed).forkPositional();
            for (int[] p : POINTS) o.println("at " + kind + " " + seed + " " + p[0] + " " + p[1] + " " + p[2] + " " + f.at(p[0], p[1], p[2]).nextLong());
            for (String n : names) o.println("hash " + kind + " " + seed + " " + (n.isEmpty() ? "-" : n) + " " + f.fromHashOf(n).nextLong());
        }
    }

    static final double[][] AT = {{0, 0, 0}, {0.5, 0.25, -0.75}, {-13.37, 100.1, 4096.125}, {1234567.891, -63.5, -7654321.123}, {3.0E7, 0, -3.0E7}, {-16777216.5, 5, 33554433.25}};

    static void noise(PrintStream o) {
        NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
        var noises = Gen.world.lookupOrThrow(Registries.NOISE);
        for (long seed : SEEDS) {
            RandomState state = RandomState.create(noises, seed, overworld);
            for (var h : noises.listElements().sorted(Comparator.comparing(Dump::path)).toList()) {
                Noise n = state.getOrCreateNoise(h.key());
                for (double[] p : AT) o.println("noise " + seed + " " + path(h) + " " + hex(p[0]) + " " + hex(p[1]) + " " + hex(p[2]) + " " + hex(n.get(p[0], p[1], p[2])));
            }
            SimplexNoise simplex = new SimplexNoise(new LegacyRandomSource(seed));
            for (double[] p : AT) o.println("simplex " + seed + " " + hex(p[0]) + " " + hex(p[1]) + " " + hex(p[2]) + " " + hex(simplex.get(p[0], p[1])) + " " + hex(simplex.get(p[0], p[1], p[2])));
            DensitySampler blended = new BlendedNoise(0.25, 0.125, 80.0, 160.0, 8.0).compileSampler(new XoroshiroRandomSource(seed));
            for (int[] p : POINTS) o.println("blended " + seed + " " + p[0] + " " + p[1] + " " + p[2] + " " + hex(blended.sampleValue(SamplerContext.EMPTY_UNCACHED, p[0], p[1], p[2])));
        }
    }

    static Map<String, DensityFunction> router(NoiseRouter r, DensityFunction solid) {
        Map<String, DensityFunction> m = new LinkedHashMap<>();
        m.put("temperature", r.temperature()); m.put("vegetation", r.vegetation()); m.put("continents", r.continents()); m.put("erosion", r.erosion());
        m.put("depth", r.depth()); m.put("ridges", r.ridges()); m.put("chunk_surface_level", r.chunkSurfaceLevel()); m.put("final_density", r.finalDensity());
        m.put("solid_final_density", solid);
        return m;
    }

    static ThreadLocal<?> last;
    /** 群系搜索记着上一次的结果，距离并列时会影响结果；每次查询前清掉，导出的结果才和次序无关（design.md D5）。 */
    static void forget() { last.remove(); }

    static String name(BlockState s) {
        String t = Gen.name(s);
        return s == s.getBlock().defaultBlockState() ? t.replaceAll("\\[.*", "") : t;
    }

    static String blocks(net.minecraft.world.level.chunk.ChunkAccess c, int minY, int height) {
        Map<String, Integer> palette = new LinkedHashMap<>();
        StringBuilder s = new StringBuilder();
        var pos = new BlockPos.MutableBlockPos();
        for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) {
            int run = 0, id = -1;
            for (int y = minY; y <= minY + height; y++) {
                int k = y == minY + height ? -2 : palette.computeIfAbsent(name(c.getBlockState(pos.set(x, y, z))), n -> palette.size());
                if (k != id) {
                    if (run > 0) s.append(id).append('*').append(run).append(' ');
                    run = 0;
                    id = k;
                }
                run++;
            }
            s.append('\n');
        }
        return String.join(" ", palette.keySet()) + "\n" + s;
    }

    /** 有些地表规则只在部分区块里起作用，挑区块时要确认它真的铺出了东西。 */
    static boolean shows(Gen g, String biome, int cx, int cz) {
        if (!List.of("minecraft:eroded_badlands", "minecraft:swamp", "minecraft:frozen_ocean").contains(biome)) return true;
        try (NoiseChunk n = g.noiseChunk(cx, cz)) {
            var before = g.fill(n, cx, cz);
            var pos = new BlockPos.MutableBlockPos();
            BlockState[] old = new BlockState[16 * 16 * 384];
            int i = 0;
            for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) for (int y = -64; y < 320; y++) old[i++] = before.getBlockState(pos.set(x, y, z));
            forget();
            g.surface(n, before);
            i = 0;
            for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) for (int y = -64; y < 320; y++) {
                BlockState was = old[i++], now = before.getBlockState(pos.set(x, y, z));
                boolean hit = switch (biome) {
                    case "minecraft:eroded_badlands" -> was.isAir() && !now.isAir();                                  // 石柱
                    case "minecraft:swamp" -> was.is(net.minecraft.world.level.block.Blocks.STONE) && !now.getFluidState().isEmpty();   // 水面
                    default -> now.is(net.minecraft.world.level.block.Blocks.PACKED_ICE);                            // 浮冰
                };
                if (hit) return true;
            }
            return false;
        }
    }

    static void entry(ZipOutputStream zip, String name, String text) throws IOException {
        ZipEntry e = new ZipEntry(name);
        e.setTimeLocal(java.time.LocalDateTime.of(2000, 1, 1, 0, 0));
        zip.putNextEntry(e);
        zip.write(text.getBytes(StandardCharsets.UTF_8));
        zip.closeEntry();
    }

    interface Body { void run(PrintStream o) throws Exception; }
    static void file(Path dir, String name, Body body) throws Exception {
        ByteArrayOutputStream b = new ByteArrayOutputStream();
        PrintStream o = new PrintStream(b, false, StandardCharsets.UTF_8) { public void println(Object x) { print(x); print('\n'); } public void println(String x) { print(x); print('\n'); } };
        body.run(o);
        o.flush();
        Files.write(dir.resolve(name), b.toByteArray());
    }

    public static void main(String[] a) throws Exception {
        if (a[1].equals("-")) throw new IllegalStateException("没有 crates/levelgen/tests/data");
        Path dir = Path.of(a[1]);
        Gen.boot();
        NoiseGeneratorSettings vanilla = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
        DensityFunction full = vanilla.noiseRouter().finalDensity(), solid = Gen.withoutCaves(full);
        var preset = Gen.<MultiNoiseBiomeSourceParameterList>get(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, "overworld").value().parameters();
        Field index = Climate.ParameterList.class.getDeclaredField("index");
        index.setAccessible(true);
        Field lastResult = index.getType().getDeclaredField("lastResult");
        lastResult.setAccessible(true);
        last = (ThreadLocal<?>) lastResult.get(index.get(preset));
        Gen.beforeBiomes = Dump::forget;

        file(dir, "random.txt", Dump::random);
        file(dir, "noise.txt", Dump::noise);
        StringBuilder parameters = new StringBuilder();
        for (var p : preset.values()) {
            var q = p.getFirst();
            parameters.append(path(p.getSecond()));
            for (var i : List.of(q.temperature(), q.humidity(), q.continentalness(), q.erosion(), q.depth(), q.weirdness())) parameters.append(' ').append(i.min()).append(' ').append(i.max());
            parameters.append(' ').append(q.offset()).append('\n');
        }

        // 挑区块：每个种子由近到远找，各种特殊地表各一个，再加几个固定位置
        List<String> wanted = List.of("badlands", "eroded_badlands", "wooded_badlands", "frozen_ocean", "deep_frozen_ocean", "desert", "swamp", "mangrove_swamp", "snowy_slopes",
            "grove", "frozen_peaks", "jagged_peaks", "stony_peaks", "windswept_gravelly_hills", "stony_shore", "mushroom_fields", "ice_spikes", "old_growth_pine_taiga", "warm_ocean");
        class Seed { final StringBuilder list = new StringBuilder(), router = new StringBuilder(), biomes = new StringBuilder(); final Map<String, String> entries = new LinkedHashMap<>(); }
        file(dir, "chunks.txt", list -> {
            // 每个种子一个线程，结果按种子的次序写
            Seed[] parts = java.util.stream.IntStream.range(0, SEEDS.length).parallel().mapToObj(s -> {
                Seed out = new Seed();
                var router = out.router;
                var biomes = out.biomes;
                long seed = SEEDS[s];
                Gen f = new Gen(seed, Gen.settings(vanilla, full)), b = new Gen(seed, Gen.settings(vanilla, solid));
                var resolver = f.generator.getBiomeSource().createUncachedResolver(f.state);
                var functions = router(vanilla.noiseRouter(), solid);
                List<int[]> chunks = new ArrayList<>(List.of(new int[]{0, 0}, new int[]{-1, -1}, new int[]{-93751, 62500}));
                List<String> why = new ArrayList<>(List.of("origin", "negative", "far"));
                for (int w = s; w < wanted.size(); w += SEEDS.length) {
                    String want = "minecraft:" + wanted.get(w);
                    int[] hit = null;
                    for (int r = 1; r < 64 && hit == null; r++) for (int i = -r; i <= r && hit == null; i++) for (int[] d : new int[][]{{i, -r}, {i, r}, {-r, i}, {r, i}}) {
                        int cx = d[0] * 16, cz = d[1] * 16;
                        forget();
                        if (path(resolver.getNoiseBiome(cx * 4 + 2, 18, cz * 4 + 2)).equals(want) && shows(f, want, cx, cz)) { hit = new int[]{cx, cz}; break; }
                    }
                    if (hit == null) { System.err.println("种子 " + seed + " 附近没有 " + want); continue; }
                    chunks.add(hit);
                    why.add(want);
                }
                // 单点
                List<int[]> points = new ArrayList<>(List.of(POINTS));
                Random jitter = new Random(seed);
                for (int[] c : chunks) for (int i = 0; i < 6; i++) points.add(new int[]{c[0] * 16 + jitter.nextInt(16), jitter.nextInt(384) - 64, c[1] * 16 + jitter.nextInt(16)});
                for (var e : functions.entrySet()) for (int[] p : points)
                    router.append("value ").append(seed).append(' ').append(e.getKey()).append(' ').append(p[0]).append(' ').append(p[1]).append(' ').append(p[2]).append(' ')
                        .append(hex(f.state.getSampler(e.getValue()).sampleValue(SamplerContext.EMPTY_UNCACHED, p[0], p[1], p[2]))).append('\n');
                for (int[] p : points) {
                    forget();
                    biomes.append("quart ").append(seed).append(' ').append(p[0] >> 2).append(' ').append(p[1] >> 2).append(' ').append(p[2] >> 2).append(' ')
                        .append(path(resolver.getNoiseBiome(p[0] >> 2, p[1] >> 2, p[2] >> 2))).append('\n');
                }
                for (int k = 0; k < chunks.size(); k++) {
                    int cx = chunks.get(k)[0], cz = chunks.get(k)[1];
                    out.list.append(seed + " " + cx + " " + cz + " " + why.get(k) + "\n");
                    String at = seed + "/" + cx + "_" + cz + "/";
                    // 整块采样：每项单独一个新的带缓存的环境
                    if (k < 5) for (var e : functions.entrySet()) {
                        var volume = new DensityVolume(16, 384, 16, cx * 16, -64, cz * 16);
                        DensityBuffer buffer = DensityBuffer.createUnpooled(volume.size());
                        f.state.getSampler(e.getValue()).sampleVolume(SamplerContext.builder().enableCaches().build(), buffer, volume);
                        long hash = 0xcbf29ce484222325L;
                        StringBuilder some = new StringBuilder();
                        for (int i = 0; i < volume.size(); i++) {
                            hash = (hash ^ (Float.floatToRawIntBits(buffer.get(i)) & 0xffffffffL)) * 0x100000001b3L;
                            if (i % 4999 == 0) some.append(' ').append(i).append(':').append(hex(buffer.get(i)));
                        }
                        router.append("volume ").append(seed).append(' ').append(e.getKey()).append(' ').append(cx).append(' ').append(cz).append(' ').append(Long.toHexString(hash)).append(some).append('\n');
                    }
                    // 群系
                    forget();
                    var bc = f.biomeChunk(cx, cz);
                    Map<String, Integer> palette = new LinkedHashMap<>();
                    StringBuilder q = new StringBuilder();
                    for (int z = 0; z < 4; z++) for (int x = 0; x < 4; x++) {
                        for (int y = 0; y < 96; y++) q.append(palette.computeIfAbsent(path(bc.getNoiseBiome(cx * 4 + x, y - 16, cz * 4 + z)), n -> palette.size())).append(' ');
                        q.append('\n');
                    }
                    out.entries.put(at + "biomes.txt", String.join(" ", palette.keySet()) + "\n" + q);
                    for (int i = 0; i < 12; i++) {
                        int x = cx * 16 + jitter.nextInt(16), y = jitter.nextInt(384) - 64, z = cz * 16 + jitter.nextInt(16);
                        biomes.append("block ").append(seed).append(' ').append(x).append(' ').append(y).append(' ').append(z).append(' ').append(path(f.biomeManager.getBiome(x, y, z))).append('\n');
                    }
                    // 放大以后和所在四分之一格不同的，专门找几个
                    for (int i = 0, found = 0; i < 600 && found < 6; i++) {
                        int x = cx * 16 + jitter.nextInt(16), y = jitter.nextInt(384) - 64, z = cz * 16 + jitter.nextInt(16);
                        String at2 = path(f.biomeManager.getBiome(x, y, z));
                        if (at2.equals(path(bc.getNoiseBiome(x >> 2, y >> 2, z >> 2)))) continue;
                        found++;
                        biomes.append("block ").append(seed).append(' ').append(x).append(' ').append(y).append(' ').append(z).append(' ').append(at2).append('\n');
                    }
                    // 方块
                    for (int i = -1; i <= 1; i++) for (int j = -1; j <= 1; j++) f.biomeChunk(cx + i, cz + j);
                    b.biomes.putAll(f.biomes);   // 两种取法的群系一样，不重算
                    for (var way : List.of(Map.entry("full", f), Map.entry("solid", b))) {
                        Gen g = way.getValue();
                        try (NoiseChunk n = g.noiseChunk(cx, cz)) {
                            var c = g.fill(n, cx, cz);
                            out.entries.put(at + way.getKey() + "_fill.txt", blocks(c, -64, 384));
                            forget();
                            g.surface(n, c);
                            out.entries.put(at + way.getKey() + "_surface.txt", blocks(c, -64, 384));
                        }
                    }
                }
                return out;
            }).toArray(Seed[]::new);
            StringBuilder router = new StringBuilder(), biomes = new StringBuilder();
            try (var zip = new ZipOutputStream(new FileOutputStream(dir.resolve("chunks.zip").toFile()))) {
                zip.setLevel(9);
                entry(zip, "biome_parameters.txt", parameters.toString());
                for (Seed p : parts) {
                    list.print(p.list);
                    router.append(p.router);
                    biomes.append(p.biomes);
                    for (var e : p.entries.entrySet()) entry(zip, e.getKey(), e.getValue());
                }
            }
            for (String biome : List.of("frozen_ocean", "deep_frozen_ocean", "snowy_slopes", "grove", "taiga", "windswept_hills", "desert", "stony_peaks", "jagged_peaks")) {
                Biome v = Gen.<Biome>get(Registries.BIOME, biome).value();
                Random jitter = new Random(7);
                for (int i = 0; i < 40; i++) {
                    BlockPos p = new BlockPos(jitter.nextInt(4000) - 2000, jitter.nextInt(384) - 64, jitter.nextInt(4000) - 2000);
                    biomes.append("cold minecraft:").append(biome).append(' ').append(p.getX()).append(' ').append(p.getY()).append(' ').append(p.getZ()).append(' ').append(v.coldEnoughToSnow(p, 63)).append('\n');
                }
            }
            Files.writeString(dir.resolve("router.txt"), router);
            Files.writeString(dir.resolve("biomes.txt"), biomes);
        });
    }
}
