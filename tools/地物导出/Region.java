// 装饰一个区块时读写的世界：3×3 个区块，不起服务器。读写、高度图照原版 WorldGenRegion，
// 去掉兴趣点、后处理和要服务器的部分。实例用 Unsafe 造，不走 WorldGenRegion 的构造函数（它要一个真的 ServerLevel）。
import java.lang.reflect.Field;
import java.util.*;
import java.util.function.Predicate;
import net.minecraft.core.*;
import net.minecraft.nbt.*;
import net.minecraft.resources.Identifier;
import net.minecraft.server.dedicated.DedicatedServer;
import net.minecraft.server.level.*;
import net.minecraft.util.RandomSource;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.*;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.*;
import net.minecraft.world.level.chunk.status.ChunkStatus;
import net.minecraft.world.level.chunk.status.ChunkPyramid;
import net.minecraft.world.level.levelgen.Heightmap;
import net.minecraft.world.level.levelgen.structure.templatesystem.*;
import net.minecraft.world.level.lighting.LevelLightEngine;
import net.minecraft.world.level.material.*;
import net.minecraft.world.ticks.*;

public class Region extends WorldGenRegion {
    static final sun.misc.Unsafe UNSAFE;
    static final ServerLevel LEVEL;
    static final LevelLightEngine DARK;
    static final int SEA_LEVEL = 63;

    static {
        try {
            Field f = sun.misc.Unsafe.class.getDeclaredField("theUnsafe");
            f.setAccessible(true);
            UNSAFE = (sun.misc.Unsafe) f.get(null);
            LEVEL = (ServerLevel) UNSAFE.allocateInstance(ServerLevel.class);
            DedicatedServer server = (DedicatedServer) UNSAFE.allocateInstance(DedicatedServer.class);
            set(ServerLevel.class, LEVEL, "server", server);
            StructureTemplateManager templates = (StructureTemplateManager) UNSAFE.allocateInstance(StructureTemplateManager.class);
            set(net.minecraft.server.MinecraftServer.class, server, "structureTemplateManager", templates);
            Map<Identifier, Optional<StructureTemplate>> known = new java.util.concurrent.ConcurrentHashMap<>();
            for (String name : new String[]{"desert_well/well", "desert_well/suspicious_sand"}) {
                try (var in = Region.class.getResourceAsStream("/data/minecraft/structure/" + name + ".nbt")) {
                    StructureTemplate t = new StructureTemplate();
                    t.load(net.minecraft.core.registries.BuiltInRegistries.BLOCK, NbtIo.readCompressed(in, NbtAccounter.unlimitedHeap()));
                    known.put(Identifier.withDefaultNamespace(name), Optional.of(t));
                }
            }
            set(StructureTemplateManager.class, templates, "structureRepository", known);
            // 从没算过光照的光照引擎：方块光 0、天空光 15，和原版装饰时读到的一样（design.md D5）
            DARK = new LevelLightEngine(new LightChunkGetter() {
                public LightChunk getChunkForLighting(int x, int z) { return null; }
                public BlockGetter getLevel() { return EmptyBlockGetter.INSTANCE; }
            }, true, true);
        } catch (Exception e) {
            throw new ExceptionInInitializerError(e);
        }
    }

    static void set(Class<?> c, Object self, String name, Object value) throws ReflectiveOperationException {
        Field f = c.getDeclaredField(name);
        UNSAFE.putObject(self, UNSAFE.objectFieldOffset(f), value);
    }

    /** 苍白苔藓从世界里取生成器去放苔藓块（PaleMossDecorator），只传给地物、不会用到里面的种子。先调一次。 */
    static void generator(net.minecraft.world.level.chunk.ChunkGenerator generator) throws ReflectiveOperationException {
        var map = UNSAFE.allocateInstance(net.minecraft.server.level.ChunkMap.class);
        set(net.minecraft.server.level.ChunkMap.class, map, "worldGenContext", new net.minecraft.world.level.chunk.status.WorldGenContext(LEVEL, generator, null, null, null, null));
        var source = UNSAFE.allocateInstance(net.minecraft.server.level.ServerChunkCache.class);
        set(net.minecraft.server.level.ServerChunkCache.class, source, "chunkMap", map);
        set(ServerLevel.class, LEVEL, "chunkSource", source);
    }

    private Map<Long, ProtoChunk> chunks;
    private ChunkPos center;
    private RandomSource random;
    private long seed;
    private BiomeManager biomes;
    private LevelHeightAccessor height;
    /** 改过的位置原来是什么，按改的先后。 */
    Map<BlockPos, BlockState> before;

    private Region() { super(null, null, null, null); }

    private void number(String field, int value) throws ReflectiveOperationException {
        UNSAFE.putInt(this, UNSAFE.objectFieldOffset(WorldGenRegion.class.getDeclaredField(field)), value);
    }

    static Region of(Map<Long, ProtoChunk> chunks, ChunkPos center, long seed, RandomSource random, BiomeManager biomes) {
        try {
            Region r = (Region) UNSAFE.allocateInstance(Region.class);
            r.chunks = chunks;
            r.center = center;
            // 幽匿斑块用 findBlocksIn 数附近的感测体和尖啸体，原版会先检查读取范围。
            var step = ChunkPyramid.GENERATION_PYRAMID.getStepTo(ChunkStatus.FEATURES);
            set(WorldGenRegion.class, r, "generatingStep", step);
            r.number("centerChunkX", center.x());
            r.number("centerChunkZ", center.z());
            r.number("writeRadius", step.blockStateWriteRadius());
            r.seed = seed;
            r.random = random;
            r.biomes = biomes;
            r.height = chunks.values().iterator().next();
            r.before = new LinkedHashMap<>();
            return r;
        } catch (ReflectiveOperationException e) {
            throw new RuntimeException(e);
        }
    }

    private boolean near(int cx, int cz) { return Math.abs(cx - center.x()) <= 1 && Math.abs(cz - center.z()) <= 1; }

    @Override public ProtoChunk getChunk(int cx, int cz, ChunkStatus status, boolean load) {
        ProtoChunk c = near(cx, cz) ? chunks.get(ChunkPos.pack(cx, cz)) : null;
        if (c == null) throw new IllegalStateException("读到了 3×3 以外的区块 " + cx + " " + cz);
        return c;
    }
    @Override public ProtoChunk getChunk(int cx, int cz) { return getChunk(cx, cz, ChunkStatus.EMPTY, true); }
    @Override public boolean hasChunk(int cx, int cz) { return near(cx, cz); }
    @Override public BlockState getBlockState(BlockPos p) { return getChunk(p.getX() >> 4, p.getZ() >> 4).getBlockState(p); }
    @Override public FluidState getFluidState(BlockPos p) { return getBlockState(p).getFluidState(); }
    @Override public boolean isStateAtPosition(BlockPos p, Predicate<BlockState> t) { return t.test(getBlockState(p)); }
    @Override public boolean isFluidAtPosition(BlockPos p, Predicate<FluidState> t) { return t.test(getFluidState(p)); }
    @Override public boolean isWithinWriteZone(BlockPos p) { return near(p.getX() >> 4, p.getZ() >> 4); }
    @Override public boolean ensureCanWrite(BlockPos p) { return isWithinWriteZone(p); }
    @Override public boolean setBlock(BlockPos pos, BlockState state, int flags, int limit) {
        if (!ensureCanWrite(pos)) return false;
        ProtoChunk c = getChunk(pos.getX() >> 4, pos.getZ() >> 4);
        if (!height.isOutsideBuildHeight(pos.getY())) before.putIfAbsent(pos.immutable(), c.getBlockState(pos));
        BlockState old = c.setBlockState(pos, state, flags);
        if (state.hasBlockEntity()) {
            CompoundTag tag = new CompoundTag();
            tag.putInt("x", pos.getX());
            tag.putInt("y", pos.getY());
            tag.putInt("z", pos.getZ());
            tag.putString("id", "DUMMY");
            c.setBlockEntityNbt(tag);
        } else if (old != null && old.hasBlockEntity()) {
            c.removeBlockEntity(pos);
        }
        return true;
    }
    @Override public int getHeight(Heightmap.Types type, int x, int z) { return getChunk(x >> 4, z >> 4).getHeight(type, x & 15, z & 15) + 1; }
    @Override public int getMinY() { return height.getMinY(); }
    @Override public int getHeight() { return height.getHeight(); }
    @Override public int getSeaLevel() { return SEA_LEVEL; }
    @Override public long getSeed() { return seed; }
    @Override public RandomSource getRandom() { return random; }
    @Override public BiomeManager getBiomeManager() { return biomes; }
    @Override public LevelLightEngine getLightEngine() { return DARK; }
    @Override public RegistryAccess registryAccess() { return Gen.world; }
    @Override public ServerLevel getLevel() { return LEVEL; }
    @Override public LevelTickAccess<Block> getBlockTicks() { return BlackholeTickAccess.emptyLevelList(); }
    @Override public LevelTickAccess<Fluid> getFluidTicks() { return BlackholeTickAccess.emptyLevelList(); }
    @Override public long nextSubTickCount() { return 0; }
    @Override public long getGameTime() { return 0; }

    /** 和开始时不一样的方块：状态 → 位置（按 x、y、z 排）。状态按名字排。 */
    SortedMap<String, List<BlockPos>> changes() {
        SortedMap<String, List<BlockPos>> out = new TreeMap<>();
        for (var e : before.entrySet()) {
            BlockState now = getBlockState(e.getKey());
            if (now != e.getValue()) out.computeIfAbsent(name(now), k -> new ArrayList<>()).add(e.getKey());
        }
        Comparator<BlockPos> order = Comparator.<BlockPos>comparingInt(BlockPos::getX).thenComparingInt(BlockPos::getY).thenComparingInt(BlockPos::getZ);
        for (var l : out.values()) l.sort(order);
        return out;
    }

    /** 方块名；默认状态不写属性，别的写全部属性，次序照原版的属性表。 */
    static String name(BlockState s) {
        String id = net.minecraft.core.registries.BuiltInRegistries.BLOCK.getKey(s.getBlock()).toString();
        if (s == s.getBlock().defaultBlockState()) return id;
        StringJoiner j = new StringJoiner(",", id + "[", "]");
        for (var p : s.getBlock().getStateDefinition().getProperties()) j.add(p.getName() + "=" + value(s, p));
        return j.toString();
    }

    static <T extends Comparable<T>> String value(BlockState s, net.minecraft.world.level.block.state.properties.Property<T> p) { return p.getName(s.getValue(p)); }
}
