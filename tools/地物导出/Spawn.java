// 导出原版 26.3 的出生区块和世界出生点（openspec 变更 vanilla-spawn）。用法见 导出.sh
// 出生区块直接叫原版的 getOrigin。世界出生点照 MinecraftServer.setInitialSpawn、PlayerSpawnFinder.getSpawnPosInChunk 走一遍：
// 那两个要一个真的 ServerLevel，这里换成 Dump.World 的区块（去掉洞穴的地形，加地表的地物），高度图和碰撞箱用原版的。
import java.io.PrintStream;
import java.nio.file.Path;
import java.util.*;
import java.util.stream.*;
import net.minecraft.core.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.*;
import net.minecraft.world.level.biome.FeatureSorter;
import net.minecraft.world.level.block.Block;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.chunk.ProtoChunk;
import net.minecraft.world.level.levelgen.*;

public class Spawn {
    static final long[] SEEDS = {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 42, 123, 777, 2024, 12345, 65535, 1000000, 123456789, 2147483647L, 2147483648L, 3000000000L, 3141592653L, 4000000007L, 4294967295L,
        225, 315, 490, 543, 901}; // 这一行的出生区块站不住，要转圈

    /** 装饰过的区块：先按次序装饰它和周围八个。 */
    static ProtoChunk decorated(Dump.World world, List<FeatureSorter.StepFeatureData> steps, Set<Long> done, int cx, int cz) {
        for (int dz = -1; dz <= 1; dz++) for (int dx = -1; dx <= 1; dx++) if (done.add(ChunkPos.pack(cx + dx, cz + dz))) Dump.decorate(world, steps, cx + dx, cz + dz);
        return world.chunk(cx, cz);
    }

    /** PlayerSpawnFinder.getLevelRespawnPos，没有天花板的世界。 */
    static BlockPos respawn(ProtoChunk chunk, int x, int z) {
        int top = chunk.getHeight(Heightmap.Types.MOTION_BLOCKING, x & 15, z & 15);
        if (top < chunk.getMinY()) return null;
        int surface = chunk.getHeight(Heightmap.Types.WORLD_SURFACE, x & 15, z & 15);
        if (surface <= top && surface > chunk.getHeight(Heightmap.Types.OCEAN_FLOOR, x & 15, z & 15)) return null;
        BlockPos.MutableBlockPos pos = new BlockPos.MutableBlockPos();
        for (int y = top + 1; y >= chunk.getMinY(); y--) {
            pos.set(x, y, z);
            BlockState s = chunk.getBlockState(pos);
            if (!s.getFluidState().isEmpty()) break;
            if (Block.isFaceFull(s.getCollisionShape(EmptyBlockGetter.INSTANCE, pos), Direction.UP)) return pos.above().immutable();
        }
        return null;
    }

    static String one(long seed, NoiseGeneratorSettings overworld, NoiseGeneratorSettings solid) {
        ChunkPos origin = new Gen(seed, overworld).generator.getOrigin(RandomState.create(Gen.world.lookupOrThrow(Registries.NOISE), seed, overworld));
        return seed + " " + origin.x() + " " + origin.z() + " " + search(seed, solid, origin, true) + " " + search(seed, solid, origin, false);
    }

    /** 位置和试了几个区块。features = 放不放地物。 */
    static String search(long seed, NoiseGeneratorSettings solid, ChunkPos origin, boolean features) {
        Gen gen = new Gen(seed, solid);
        Dump.World world = new Dump.World(gen);
        Set<Long> done = new HashSet<>();
        BlockPos spawn = origin.getWorldPosition().offset(8, 64, 8);
        int x = 0, z = 0, dx = 0, dz = -1, tried = 0;
        try {
            var steps = Dump.order(gen);
            search:
            for (int i = 0; i < 121; i++) {
                if (x >= -5 && x <= 5 && z >= -5 && z <= 5) {
                    tried++;
                    ChunkPos c = new ChunkPos(origin.x() + x, origin.z() + z);
                    ProtoChunk chunk = !features ? world.chunk(c.x(), c.z()) : decorated(world, steps, done, c.x(), c.z());
                    for (int bx = c.getMinBlockX(); bx <= c.getMaxBlockX(); bx++) for (int bz = c.getMinBlockZ(); bz <= c.getMaxBlockZ(); bz++) {
                        BlockPos p = respawn(chunk, bx, bz);
                        if (p != null) { spawn = p; break search; }
                    }
                }
                if (x == z || x < 0 && x == -z || x > 0 && x == 1 - z) { int old = dx; dx = -dz; dz = old; }
                x += dx;
                z += dz;
            }
        } catch (Exception e) { throw new RuntimeException(e); }
        return spawn.getX() + " " + spawn.getY() + " " + spawn.getZ() + " " + tried;
    }

    public static void main(String[] args) throws Exception {
        long start = System.nanoTime();
        Dump.boot();
        NoiseGeneratorSettings overworld = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
        NoiseGeneratorSettings solid = Gen.settings(overworld, Gen.withoutCaves(overworld.noiseRouter().finalDensity()));
        Region.generator(new Gen(0, solid).generator);
        var lines = LongStream.of(SEEDS).parallel().mapToObj(s -> one(s, overworld, solid)).toList();
        try (PrintStream o = Dump.open(Path.of(args[0]))) {
            o.println("# 种子 出生区块x z 世界出生点x y z 试了几个区块 不放地物时的x y z 试了几个；tools/地物导出/导出.sh spawn 导出");
            lines.forEach(o::println);
        }
        System.err.println(lines.size() + " 个种子，" + (System.nanoTime() - start) / 1000000000 + " 秒");
        System.exit(0);
    }
}
