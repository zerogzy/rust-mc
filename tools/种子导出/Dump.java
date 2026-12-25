// 导出种子框的解析对照（openspec 变更 vanilla-parity-2，design.md D5、D6）。用法见 导出.sh
//   seeds.tsv：每行 <输入>\t<结果>。输入逐个 UTF-16 单元写成 4 位十六进制，空格隔开；空的输入写 -。结果是十进制，empty 是用随机的。
//   digits.txt：基本平面里 Character.digit 认的十进制数字，每组的零点（十六进制），一行一个。
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;
import net.minecraft.world.level.levelgen.WorldOptions;

public class Dump {
    static String units(String s) {
        if (s.isEmpty()) return "-";
        StringJoiner j = new StringJoiner(" ");
        for (char c : s.toCharArray()) j.add(String.format("%04x", (int) c));
        return j.toString();
    }

    public static void main(String[] a) throws Exception {
        Path dir = Path.of(a[0]);
        StringBuilder digits = new StringBuilder();
        List<Character> zeros = new ArrayList<>();
        for (int c = 0; c < 0x10000; c++) {
            int d = Character.digit((char) c, 10);
            if (d < 0) continue;
            // 每组十个连着，从零开始；不是这样就不能只记零点
            if (d == 0) zeros.add((char) c);
            else if (zeros.isEmpty() || zeros.getLast() + d != c) throw new IllegalStateException("数字不是十个连着：" + Integer.toHexString(c));
        }
        for (char z : zeros) {
            for (int d = 0; d < 10; d++) if (Character.digit((char) (z + d), 10) != d) throw new IllegalStateException("缺数字：" + Integer.toHexString(z + d));
            digits.append(String.format("%04x\n", (int) z));
        }
        List<String> in = new ArrayList<>(List.of(
            "", " ", "\t\n\r ", "\u0000\u001f ", "\u3000", "\u00a0",
            "0", "-0", "+0", "00012", "1", "-1", "+5", "-5", "12345", " 12345 ", "\t-77\n", "\u300012", "\u00a012",
            "2147483647", "2147483648", "-2147483648", "-2147483649", "4294967295", "4294967296", "-4294967296",
            "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809", "+9223372036854775807", "+9223372036854775808",
            "00000000000000000000000000000001", "99999999999999999999", "1234567890123456789", "-4172144997902289642",
            "+", "-", "+-1", "--1", "- 1", "1 2", "1_000", "1,000", "1.0", "1e5", "0x10", "12L", "NaN",
            "hello", "Hello", "a", "polygenelubricants", "gargamel", "glacier", "North Carolina", "404", "世界", "你好，世界", "é", "e\u0301", "😀", "a😀b", "\ud800",
            "１２３", "-１２", "１2３", "٣٤", "-٣٤", "१२३", "\ud835\udfce", "²", "Ⅷ", "½", "一二三"));
        for (char z : zeros) in.add("" + (char) (z + 4) + (char) (z + 2));
        StringBuilder seeds = new StringBuilder();
        for (String s : in) {
            OptionalLong r = WorldOptions.parseSeed(s);
            seeds.append(units(s)).append('\t').append(r.isPresent() ? Long.toString(r.getAsLong()) : "empty").append('\n');
        }
        Files.write(dir.resolve("digits.txt"), digits.toString().getBytes(StandardCharsets.UTF_8));
        Files.write(dir.resolve("seeds.tsv"), seeds.toString().getBytes(StandardCharsets.UTF_8));
        System.out.println(in.size() + " 个输入，" + zeros.size() + " 组数字");
    }
}
