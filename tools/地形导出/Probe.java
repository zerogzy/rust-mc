// 量底层取法（去掉洞穴密度）和完整取法的地表差多少，给 design.md D7 用。不产生文件。
import java.util.*;
import net.minecraft.core.registries.Registries;
import net.minecraft.world.level.block.Blocks;
import net.minecraft.world.level.levelgen.*;
import net.minecraft.world.level.levelgen.densityfunction.*;
import net.minecraft.world.level.levelgen.densityfunction.op.*;

public class Probe {
    static int[] tops(Gen g, int cx, int cz) {
        try (NoiseChunk n = g.noiseChunk(cx, cz)) {
            var c = g.fill(n, cx, cz);
            var pos = new net.minecraft.core.BlockPos.MutableBlockPos();
            int[] t = new int[256];
            for (int z = 0; z < 16; z++) for (int x = 0; x < 16; x++) {
                int y = 319;
                while (y >= -64 && !c.getBlockState(pos.set(x, y, z)).is(Blocks.STONE)) y--;
                t[z * 16 + x] = y;
            }
            return t;
        }
    }

    /** 把 range_choice 换成 min(sloped_cheese, cap)。 */
    static DensityFunction capped(DensityFunction base, float cap) {
        return new DfRewriteRule() {
            public DensityFunction rewrite(DensityFunction g) {
                if (g instanceof DensityFunctions.HolderHolder h) return h.function().unwrapKey().get().identifier().getPath().endsWith("sloped_cheese") ? DensityFunctions.min(g, DensityFunctions.constant(cap)) : g;
                return g.rewriteChildren(this);
            }
        }.rewrite(base);
    }

    public static void main(String[] a) throws Exception {
        Gen.boot();
        NoiseGeneratorSettings vanilla = Gen.<NoiseGeneratorSettings>get(Registries.NOISE_SETTINGS, "overworld").value();
        DensityFunction full = vanilla.noiseRouter().finalDensity(), base = Gen.withoutCaves(full);
        Map<String, DensityFunction> ways = new LinkedHashMap<>();
        ways.put("sloped_cheese", base);
        for (float cap : new float[]{0.6f, 0.8f, 1f, 1.5625f}) ways.put("min(sloped_cheese," + cap + ")", capped(base, cap));
        ways.entrySet().parallelStream().forEach(e -> {
            TreeMap<Integer, Integer> hist = new TreeMap<>();
            int total = 0;
            for (long seed : new long[]{0, 12345, -4172144997902289642L}) {
                Gen f = new Gen(seed, Gen.settings(vanilla, full)), b = new Gen(seed, Gen.settings(vanilla, e.getValue()));
                for (int i = 0; i < 16; i++) {
                    int cx = (i % 4) * 74 - 130, cz = (i / 4) * 82 - 150;
                    int[] p = tops(f, cx, cz), q = tops(b, cx, cz);
                    for (int k = 0; k < 256; k++) { hist.merge(Math.max(-9, Math.min(9, q[k] - p[k])), 1, Integer::sum); total++; }
                }
            }
            System.out.println(e.getKey() + " 列数 " + total + " 底层减完整：" + hist);
        });
    }
}
