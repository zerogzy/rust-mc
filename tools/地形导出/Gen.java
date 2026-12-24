// 26.3 世界生成的公共部分：从官方 jar 自己的 data/ 载入注册表，造噪声设置、区块，按原版的步骤填石头、铺地表。
// Dump.java（导出对照数据）和 Probe.java（量底层取法和完整取法差多少）都用它。用法见 导出.sh
import java.lang.reflect.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.stream.*;
import net.minecraft.SharedConstants;
import net.minecraft.core.*;
import net.minecraft.core.registries.*;
import net.minecraft.resources.*;
import net.minecraft.server.*;
import net.minecraft.server.packs.*;
import net.minecraft.server.packs.repository.ServerPacksSource;
import net.minecraft.server.packs.resources.*;
import net.minecraft.tags.TagLoader;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.*;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.blending.Blender;
import net.minecraft.world.level.levelgen.densityfunction.*;
import net.minecraft.world.level.levelgen.densityfunction.op.*;
import net.minecraft.world.level.levelgen.material.rule.MaterialRule;
import net.minecraft.world.level.levelgen.synth.NormalNoise;

public class Gen {
    static RegistryAccess.Frozen world;

    static void boot() throws Exception {
        SharedConstants.tryDetectVersion();
        Bootstrap.bootStrap();
        PackResources pack = ServerPacksSource.createVanillaPackSource().fullResources();
        var resources = new MultiPackResourceManager(PackType.SERVER_DATA, List.of(pack));
        var layers = RegistryLayer.createRegistryAccess();
        var tags = TagLoader.loadTagsForExistingRegistries(resources, layers.getLayer(RegistryLayer.STATIC));
        var context = TagLoader.buildUpdatedLookups(layers.getAccessForLoading(RegistryLayer.WORLD), tags);
        ExecutorService pool = Executors.newFixedThreadPool(2);
        world = RegistryDataLoader.load(resources, context, RegistryDataLoader.WORLD_REGISTRIES, pool).get();
        pool.shutdown();
    }

    static <T> Holder.Reference<T> get(ResourceKey<? extends Registry<? extends T>> registry, String name) {
        ResourceKey<T> key = ResourceKey.create((ResourceKey<? extends Registry<T>>) (ResourceKey<?>) registry, Identifier.withDefaultNamespace(name));
        return (Holder.Reference<T>) world.lookupOrThrow((ResourceKey<? extends Registry<T>>) (ResourceKey<?>) registry).getOrThrow(key);
    }

    /** 底层取法：去掉洞穴（奶酪洞、意面洞、洞口）和面条洞。规则和 Rust 那边 router::without_caves 一样，design.md D7。 */
    static DensityFunction withoutCaves(DensityFunction f) {
        int[] hits = new int[2];
        DfRewriteRule rule = new DfRewriteRule() {
            public DensityFunction rewrite(DensityFunction g) {
                if (g instanceof RangeChoiceFunction r && r.whenInRange() instanceof BinaryFunction b && b.type() == BinaryFunction.Type.MIN && b.left().equals(r.input())) {
                    hits[0]++;
                    return r.input();
                }
                if (g instanceof BinaryFunction b && b.type() == BinaryFunction.Type.MIN && b.right() instanceof DensityFunctions.HolderHolder h
                    && h.function().unwrapKey().orElseThrow().identifier().getPath().endsWith("caves/noodle")) {
                    hits[1]++;
                    return rewrite(b.left());
                }
                return g instanceof DensityFunctions.HolderHolder ? g : g.rewriteChildren(this);
            }
        };
        DensityFunction top = f instanceof DensityFunctions.HolderHolder h ? h.function().value() : f;
        DensityFunction out = rule.rewrite(top);
        if (hits[0] != 1 || hits[1] != 1) throw new IllegalStateException("final_density 的样子变了：" + hits[0] + " " + hits[1]);
        return out;
    }

    /** 噪声设置：去掉含水层（本变更不做），final 换成给定的。 */
    static NoiseGeneratorSettings settings(NoiseGeneratorSettings s, DensityFunction finalDensity) {
        NoiseRouter r = s.noiseRouter();
        NoiseRouter router = new NoiseRouter(r.temperature(), r.vegetation(), r.continents(), r.erosion(), r.depth(), r.ridges(), r.chunkSurfaceLevel(), finalDensity);
        return new NoiseGeneratorSettings(s.noiseSettings(), s.defaultBlock(), s.defaultFluid(), router, s.materialRule(), s.spawnTarget(), s.seaLevel(),
            s.disableMobGeneration(), Optional.empty(), s.useLegacyRandomSource(), s.debugFunctions());
    }

    final long seed;
    final RandomState state;
    final NoiseBasedChunkGenerator generator;
    final NoiseGeneratorSettings settings;
    final PalettedContainerFactory containers = PalettedContainerFactory.create(world);
    final LevelHeightAccessor height;
    final Map<Long, ProtoChunk> biomes = new HashMap<>();
    final BiomeManager biomeManager;

    Gen(long seed, NoiseGeneratorSettings settings) {
        this.seed = seed;
        this.settings = settings;
        this.height = LevelHeightAccessor.create(settings.noiseSettings().minY(), settings.noiseSettings().height());
        this.state = RandomState.create(world.lookupOrThrow(Registries.NOISE), seed, settings);
        var preset = Gen.<MultiNoiseBiomeSourceParameterList>get(Registries.MULTI_NOISE_BIOME_SOURCE_PARAMETER_LIST, "overworld");
        this.generator = new NoiseBasedChunkGenerator(MultiNoiseBiomeSource.createFromPreset(preset), Holder.direct(settings));
        this.biomeManager = new BiomeManager((x, y, z) -> biomeChunk(x >> 2, z >> 2).getNoiseBiome(x, y, z), BiomeManager.obfuscateSeed(seed));
    }

    static Object call(Class<?> c, Object self, String name, Object... args) {
        try {
            for (Method m : c.getDeclaredMethods()) {
                if (m.getName().equals(name) && m.getParameterCount() == args.length) {
                    m.setAccessible(true);
                    return m.invoke(self, args);
                }
            }
        } catch (ReflectiveOperationException e) {
            throw new RuntimeException(e);
        }
        throw new RuntimeException("没有方法 " + name);
    }

    ProtoChunk emptyChunk(int cx, int cz) {
        return new ProtoChunk(new ChunkPos(cx, cz), UpgradeData.EMPTY, height, containers, null);
    }

    /** 每个区块算群系之前跑：Dump 用它清掉群系搜索记着的上一次结果。 */
    static Runnable beforeBiomes = () -> {};

    /** 一个区块的群系（原版 doCreateBiomes：整块按体积采样）。 */
    ProtoChunk biomeChunk(int cx, int cz) {
        return biomes.computeIfAbsent(ChunkPos.pack(cx, cz), k -> {
            ProtoChunk c = emptyChunk(cx, cz);
            beforeBiomes.run();
            call(ChunkGenerator.class, generator, "doCreateBiomes", Blender.empty(), state, c);
            c.setPersistedStatus(net.minecraft.world.level.chunk.status.ChunkStatus.BIOMES);
            return c;
        });
    }

    NoiseChunk noiseChunk(int cx, int cz) {
        var n = settings.noiseSettings();
        var picker = (Aquifer.FluidPicker) call(NoiseBasedChunkGenerator.class, null, "createFluidPicker", settings);
        return new NoiseChunk(state, null, settings, picker, Blender.empty(), new DensityVolume(16, n.height(), 16, cx * 16, n.minY(), cz * 16));
    }

    /** 填石头、水、岩浆、空气（原版 doFill）。 */
    ProtoChunk fill(NoiseChunk noise, int cx, int cz) {
        ProtoChunk c = emptyChunk(cx, cz);
        call(NoiseBasedChunkGenerator.class, generator, "doFill", noise, c);
        return c;
    }

    /** 铺地表（原版 buildSurface）。possibleBiomes 照原版取周围 3×3 个区块里有的群系。 */
    void surface(NoiseChunk noise, ProtoChunk c) {
        Set<Holder<Biome>> possible = new HashSet<>();
        ChunkPos p = c.getPos();
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) biomeChunk(p.x() + dx, p.z() + dz).collectBiomesInPalette(possible);
        MaterialRule rule = settings.materialRule().value();
        call(NoiseBasedChunkGenerator.class, generator, "buildSurface", c, noise, state, biomeManager, possible, rule);
    }

    static String name(BlockState s) {
        String t = s.toString();   // Block{minecraft:grass_block}[snowy=false]
        return t.replace("Block{", "").replace("}", "");
    }
}
