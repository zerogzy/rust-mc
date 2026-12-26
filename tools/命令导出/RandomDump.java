// 导出 `random` 命令带序列名时原版抽出来的数（openspec 变更 commands-scoreboard，design.md D8）。用法见 随机序列.sh
//   random_sequences.tsv：每行 <世界种子>\t<序列名>\t<盐>\t<含世界种子>\t<含序列名>\t<下限>\t<上限>\t<20 个数，空格隔开>
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import net.minecraft.resources.Identifier;
import net.minecraft.util.Mth;
import net.minecraft.util.RandomSource;
import net.minecraft.world.RandomSequences;

public class RandomDump {
    public static void main(String[] a) throws Exception {
        StringBuilder out = new StringBuilder();
        long[] seeds = {0, 1, -7, 9223372036854775807L, -4172144997902289642L};
        String[] names = {"minecraft:a", "t:loot/deep", "demo:x"};
        // 盐、含世界种子、含序列名：第一行是默认
        Object[][] modes = {{0, true, true}, {5, true, true}, {5, false, true}, {-3, true, false}};
        int[][] ranges = {{1, 100}, {-5, 2147483641}, {0, 1}};
        for (long seed : seeds) for (String name : names) for (Object[] m : modes) for (int[] r : ranges) {
            RandomSequences s = new RandomSequences();
            s.setSeedDefaults((Integer) m[0], (Boolean) m[1], (Boolean) m[2]);
            RandomSource src = s.get(Identifier.parse(name), seed);
            StringJoiner j = new StringJoiner(" ");
            for (int i = 0; i < 20; i++) j.add(Integer.toString(Mth.randomBetweenInclusive(src, r[0], r[1])));
            out.append(seed).append('\t').append(name).append('\t').append(m[0]).append('\t').append(m[1]).append('\t').append(m[2])
                .append('\t').append(r[0]).append('\t').append(r[1]).append('\t').append(j).append('\n');
        }
        Files.write(Path.of(a[0]), out.toString().getBytes(StandardCharsets.UTF_8));
    }
}
