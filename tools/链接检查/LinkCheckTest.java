// LinkCheck 的自测：现编几组小的"原版、桥、模组"，每种毛病各弄坏一处，看查不查得出来。不用任何本机文件，CI 上也能跑。
// 用法见同目录 README.md。全过退出 0，有不对的退出 1。

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.stream.Stream;
import javax.tools.ToolProvider;

public final class LinkCheckTest {
    static final String BLOCK = """
        package net.minecraft.world.level.block;
        public class Block implements net.minecraft.Named {
            public static final int LIMIT = Integer.parseInt("16");
            public Block() {}
            public void step(int x) {}
            protected void onPlace(String s) {}
            public static int count() { return 0; }
            public String name() { return ""; }
        }
        """;
    static final String NAMED = "package net.minecraft; public interface Named { String name(); }";
    static final String COLOR = "package net.minecraft; public enum Color { RED, BLUE }";
    static final String TASK = "package net.minecraft; public interface Task { int run(Color c); }";
    static final String EXTRA = "package rmc; public @interface Extra {}";
    static final String MOD = """
        package mod;
        import net.minecraft.*;
        import net.minecraft.world.level.block.Block;
        public class My extends Block {
            @Override protected void onPlace(String s) { super.onPlace(s); step(LIMIT + count()); }
            static int use(Task t) { return t.run(Color.BLUE); }
            static int go() { Named n = new My(); return use(c -> c.ordinal()) + n.name().length(); }
        }
        """;

    static Path root;
    static int next;
    static final List<String> failures = new ArrayList<>();
    static int passed;

    static Path compile(Path classpath, String... sources) throws IOException {
        Path dir = Files.createDirectory(root.resolve("c" + next++));
        Path src = Files.createDirectory(dir.resolve("src"));
        Path out = Files.createDirectory(dir.resolve("out"));
        List<String> args = new ArrayList<>(List.of("-encoding", "UTF-8", "-proc:none", "-d", out.toString()));
        if (classpath != null) {
            args.addAll(List.of("-cp", classpath.toString()));
        }
        for (String s : sources) {
            String name = s.replaceAll("(?s).*?(?:class|@interface|interface|enum) (\\w+).*", "$1");
            args.add(Files.writeString(src.resolve(name + ".java"), s).toString());
        }
        ByteArrayOutputStream err = new ByteArrayOutputStream();
        if (ToolProvider.getSystemJavaCompiler().run(null, err, err, args.toArray(String[]::new)) != 0) {
            throw new IllegalStateException("自测的源码编不过：" + err.toString(StandardCharsets.UTF_8));
        }
        return out;
    }

    /** 跑一遍，要求退出码是 `code`、输出里有 `text`。 */
    static void expect(String what, int code, String text, Object... args) {
        ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        int got = LinkCheck.run(Stream.of(args).map(Object::toString).toArray(String[]::new),
            new PrintStream(buffer, true, StandardCharsets.UTF_8));
        String out = buffer.toString(StandardCharsets.UTF_8);
        if (got == code && out.contains(text)) {
            passed++;
        } else {
            failures.add(what + "：要退出码 " + code + " 和「" + text + "」，得到 " + got + "：\n" + out);
        }
    }

    public static void main(String[] args) throws IOException {
        PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
        root = Files.createTempDirectory("rmc-test-link-");
        try {
            run();
        } finally {
            try (Stream<Path> walk = Files.walk(root)) {
                for (Path p : walk.sorted(Comparator.reverseOrder()).toList()) {
                    Files.delete(p);
                }
            }
        }
        failures.forEach(out::println);
        out.println("自测：过 " + passed + "，没过 " + failures.size());
        System.exit(failures.isEmpty() ? 0 : 1);
    }

    static void run() throws IOException {
        Path neo = root.resolve("neo");
        Path ext = Files.createDirectories(neo.resolve("src/main/java/net/neoforged/neoforge/common/extensions"));
        Files.writeString(ext.resolve("IBlockExtension.java"), """
            public interface IBlockExtension {
                default SoundType getSoundType(BlockState state) {
                default float getFriction(BlockState state) {
                default PushReaction getPush(BlockState state) {
            """);
        Path vanilla = compile(null, BLOCK, NAMED, COLOR, TASK);
        Path mod = compile(vanilla, MOD);
        Object[] ok = {"--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, mod};
        expect("一样的桥要通过", 0, "通过：1 个 jar", ok);

        // 每一条：把桥弄坏一处
        bridge("缺方法", vanilla, neo, mod, "缺方法（1）", BLOCK.replace("public void step(int x)", "void other(int x)"));
        bridge("描述符不对也是缺方法", vanilla, neo, mod, "net/minecraft/world/level/block/Block.step (I)V",
            BLOCK.replace("step(int x)", "step(long x)"));
        bridge("缺字段", vanilla, neo, mod, "缺字段（1）", BLOCK.replace("int LIMIT", "long LIMIT"));
        bridge("缺重写的方法", vanilla, neo, mod, "缺方法（模组重写了它）（1）", BLOCK.replace("void onPlace(String s)", "void onPlace(Object s)"));
        bridge("静态和实例弄反", vanilla, neo, mod, "静态和实例弄反", BLOCK.replace("static int count", "int count"));
        bridge("不够公开", vanilla, neo, mod, "访问不到", BLOCK.replace("public static int count", "static int count"));
        bridge("重写不了", vanilla, neo, mod, "重写不了", BLOCK.replace("protected void onPlace", "protected final void onPlace"));
        bridge("漏了接口", vanilla, neo, mod, "桥里漏了继承", BLOCK.replace("implements net.minecraft.Named", ""));
        bridge("多出来的公开成员", vanilla, neo, mod, "桥里多出来的方法", BLOCK.replace("public Block() {}", "public Block() {} public void mine() {}"));
        bridge("枚举顺序", vanilla, neo, mod, "枚举常量或顺序不同", COLOR.replace("RED, BLUE", "BLUE, RED"));
        bridge("函数接口", vanilla, neo, mod, "函数接口对不上", TASK.replace("run(Color c);", "run(Object c); default int run(Color c) { return 0; }"));
        bridge("接口变成类", vanilla, neo, mod, "类和接口弄反", TASK.replace("interface Task { int", "abstract class Task { public abstract int"));
        bridge("多出来的抽象方法", vanilla, neo, mod, "模组没实现的抽象方法", NAMED.replace("name();", "name(); int more();"),
            BLOCK.replace("public class", "public abstract class"));

        // 带 @Extra 的多余成员放行
        Path marked = compile(null, EXTRA, NAMED, COLOR, TASK, BLOCK.replace("public Block() {}", "public Block() {} @rmc.Extra public void mine() {}"));
        expect("带 Extra 的放行", 0, "通过", "--bridge", marked, "--vanilla", vanilla, "--neoforge", neo, mod);

        // 桥里没有的类
        Path noTask = compile(null, BLOCK, NAMED, COLOR);
        expect("缺类", 1, "缺类（1）", "--bridge", noTask, "--vanilla", vanilla, "--neoforge", neo, mod);

        // 规格 compat-bridge「链接检查 / 缺了会报」
        Path richer = compile(null, NAMED, COLOR, TASK, BLOCK.replace("public Block() {}", "public Block() {} public void rmcMissing() {}"));
        Path caller = compile(richer, "package mod; class Three { static void go(net.minecraft.world.level.block.Block b) { b.rmcMissing(); } }");
        expect("缺了会报", 1, "rmcMissing", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, caller);

        // 重写了 NeoForge 扩展接口的方法、和原版方法同名不同参数
        Path over = compile(vanilla, "package mod; public class Two extends net.minecraft.world.level.block.Block { public void getPush(int s) {} public void step(String s) {} }");
        expect("NeoForge 的扩展方法", 1, "NeoForge 的 IBlockExtension.getPush", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, over);
        expect("同名不同参数给提示", 1, "原版 26.3 不会调它（1）", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, "--notes", over);

        // 输入有问题的一律退出 2，不能当通过
        Path empty = Files.createDirectory(root.resolve("empty"));
        Path text = Files.writeString(root.resolve("a.jar"), "不是 jar");
        Path broken = Files.createDirectory(root.resolve("broken"));
        Files.writeString(broken.resolve("X.class"), "不是类文件");
        expect("没有参数", 2, "用法");
        expect("没给模组", 2, "用法", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo);
        expect("选项后面没路径", 2, "后面要跟路径", "--bridge");
        expect("不认识的选项", 2, "不认识的选项", "--brige", vanilla);
        expect("找不到文件", 2, "找不到", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, root.resolve("没有.jar"));
        expect("空目录", 2, "一个类都没有", "--bridge", empty, "--vanilla", vanilla, "--neoforge", neo, mod);
        expect("坏 jar", 2, "读不了", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, text);
        expect("坏类文件", 2, "类文件读不了", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", neo, broken);
        expect("原版 jar 给错", 2, "不是没混淆的原版 jar", "--bridge", vanilla, "--vanilla", mod, "--neoforge", neo, mod);
        expect("NeoForge 目录给错", 2, "找不到 NeoForge", "--bridge", vanilla, "--vanilla", vanilla, "--neoforge", empty, mod);
    }

    /** 用改过的几份源码换掉原版里同名的，编成桥，再查。 */
    static void bridge(String what, Path vanilla, Path neo, Path mod, String text, String... changed) throws IOException {
        List<String> sources = new ArrayList<>(List.of(BLOCK, NAMED, COLOR, TASK));
        for (String c : changed) {
            String head = c.lines().findFirst().orElseThrow().split(";")[0];
            int at = -1;
            for (int i = 0; i < sources.size(); i++) {
                String s = sources.get(i);
                if (s.startsWith(head) && s.replaceAll("(?s).*?(?:class|interface|enum) (\\w+).*", "$1")
                    .equals(c.replaceAll("(?s).*?(?:class|interface|enum) (\\w+).*", "$1"))) {
                    at = i;
                }
            }
            if (at < 0 || sources.get(at).equals(c)) {
                throw new IllegalStateException(what + "：这一条没改到东西");
            }
            sources.set(at, c);
        }
        Path b = compile(null, sources.toArray(String[]::new));
        expect(what, 1, text, "--bridge", b, "--vanilla", vanilla, "--neoforge", neo, mod);
    }
}
