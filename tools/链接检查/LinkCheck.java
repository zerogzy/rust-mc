// 链接检查：模组 jar 引用、重写的每个原版和 NeoForge 的类、方法、字段，兼容桥的 Java 那一半里有没有，描述符对不对。
// 只读类文件的字节，不加载、不执行 jar 里的任何东西。用法和各项检查的意思见同目录 README.md。
//
// 退出码：0 全部对上；1 有缺的或对不上的；2 输入有问题（没查成，不能当通过）。

import java.io.IOException;
import java.io.PrintStream;
import java.lang.classfile.Annotation;
import java.lang.classfile.AnnotationElement;
import java.lang.classfile.AnnotationValue;
import java.lang.classfile.Attributes;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassHierarchyResolver;
import java.lang.classfile.ClassModel;
import java.lang.classfile.CodeElement;
import java.lang.classfile.MethodModel;
import java.lang.classfile.Opcode;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.classfile.constantpool.MethodHandleEntry;
import java.lang.classfile.constantpool.PoolEntry;
import java.lang.classfile.instruction.FieldInstruction;
import java.lang.classfile.instruction.InvokeDynamicInstruction;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.MethodTypeDesc;
import java.lang.reflect.AccessFlag;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.nio.file.FileSystem;
import java.nio.file.FileSystems;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

public final class LinkCheck {
    static final int ACC_PUBLIC = 1, ACC_PRIVATE = 2, ACC_PROTECTED = 4, ACC_STATIC = 8, ACC_FINAL = 16, ACC_BRIDGE = 0x40,
        ACC_INTERFACE = 0x200, ACC_ABSTRACT = 0x400, ACC_SYNTHETIC = 0x1000, ACC_ENUM = 0x4000;

    /** 桥里比原版多出来的公开成员要带这个注解（只看简单名），没带的当写错了。 */
    static final String EXTRA_ANNOTATION = "/Extra;";

    static final class InputError extends RuntimeException {
        private static final long serialVersionUID = 1L;

        InputError(String message) {
            super(message);
        }
    }

    record Member(String owner, String name, String desc, int flags, boolean extra) {
        boolean is(int flag) {
            return (flags & flag) != 0;
        }

        String key() {
            return name + desc;
        }

        String kind() {
            return desc.startsWith("(") ? "方法" : "字段";
        }
    }

    /** 一个类的声明：继承关系、成员。`model` 只有模组的类留着，要看它的指令。 */
    record Decl(String name, int flags, String parent, List<String> interfaces, Map<String, Member> methods,
                Map<String, Member> fields, boolean extra, ClassModel model) {
        boolean is(int flag) {
            return (flags & flag) != 0;
        }

        List<String> parents() {
            List<String> out = new ArrayList<>();
            if (parent != null) {
                out.add(parent);
            }
            out.addAll(interfaces);
            return out;
        }

        List<String> enumConstants() {
            return fields.values().stream().filter(f -> f.is(ACC_ENUM)).map(Member::name).toList();
        }
    }

    interface Universe {
        /** 找不到返回 null。 */
        Decl find(String name);
    }

    static Decl parse(byte[] bytes, String where, boolean keep) {
        ClassModel m;
        Map<String, Member> methods = new LinkedHashMap<>();
        Map<String, Member> fields = new LinkedHashMap<>();
        try {
            m = ClassFile.of().parse(bytes);
            String self = m.thisClass().asInternalName();
            for (var x : m.methods()) {
                Member e = new Member(self, x.methodName().stringValue(), x.methodType().stringValue(), x.flags().flagsMask(),
                    isExtra(x.findAttribute(Attributes.runtimeInvisibleAnnotations()).map(a -> a.annotations()).orElse(List.of())));
                methods.put(e.key(), e);
            }
            for (var x : m.fields()) {
                Member e = new Member(self, x.fieldName().stringValue(), x.fieldType().stringValue(), x.flags().flagsMask(),
                    isExtra(x.findAttribute(Attributes.runtimeInvisibleAnnotations()).map(a -> a.annotations()).orElse(List.of())));
                fields.put(e.name() + ":" + e.desc(), e);
            }
            // 嵌套类真正的访问标志在 InnerClasses 里，类头上的 protected、private、static 会丢
            int flags = m.flags().flagsMask();
            var inner = m.findAttribute(Attributes.innerClasses());
            if (inner.isPresent()) {
                for (var i : inner.get().classes()) {
                    if (i.innerClass().asInternalName().equals(self)) {
                        flags = i.flagsMask() | (flags & 0x20);
                    }
                }
            }
            return new Decl(self, flags, m.superclass().map(ClassEntry::asInternalName).orElse(null),
                m.interfaces().stream().map(ClassEntry::asInternalName).toList(), methods, fields,
                isExtra(m.findAttribute(Attributes.runtimeInvisibleAnnotations()).map(a -> a.annotations()).orElse(List.of())),
                keep ? m : null);
        } catch (IllegalArgumentException | IndexOutOfBoundsException e) {
            throw new InputError("类文件读不了：" + where + "：" + e.getMessage());
        }
    }

    static boolean isExtra(List<Annotation> annotations) {
        return annotations.stream().anyMatch(a -> a.className().stringValue().endsWith(EXTRA_ANNOTATION));
    }

    /** 读一个 jar 或者一个 class 目录里的全部类。一个类都没有就报错，免得空跑通过。 */
    static Map<String, Decl> readAll(Path source, boolean keep) {
        Map<String, Decl> out = new TreeMap<>();
        try {
            if (Files.isDirectory(source)) {
                List<Path> files;
                try (Stream<Path> walk = Files.walk(source)) {
                    files = walk.filter(p -> p.toString().endsWith(".class")).sorted().toList();
                }
                for (Path p : files) {
                    Decl d = parse(Files.readAllBytes(p), p.toString(), keep);
                    out.put(d.name(), d);
                }
            } else if (Files.isRegularFile(source)) {
                try (ZipFile zip = new ZipFile(source.toFile())) {
                    for (Enumeration<? extends ZipEntry> en = zip.entries(); en.hasMoreElements(); ) {
                        ZipEntry e = en.nextElement();
                        // 多版本 jar 的 META-INF/versions/ 不看：试点 jar 都没有
                        if (e.isDirectory() || !e.getName().endsWith(".class") || e.getName().startsWith("META-INF/")) {
                            continue;
                        }
                        try (var in = zip.getInputStream(e)) {
                            Decl d = parse(in.readAllBytes(), source + "!" + e.getName(), keep);
                            out.put(d.name(), d);
                        }
                    }
                }
            } else {
                throw new InputError("找不到：" + source);
            }
        } catch (IOException e) {
            throw new InputError("读不了 " + source + "：" + e.getMessage());
        }
        if (out.isEmpty()) {
            throw new InputError("里面一个类都没有：" + source);
        }
        return out;
    }

    /** JDK 自己的类，从正在跑的这个 JDK 的 jrt 里读。 */
    static final class Jdk implements Universe {
        private final FileSystem jrt = FileSystems.getFileSystem(URI.create("jrt:/"));
        private final Map<String, Decl> cache = new HashMap<>();

        @Override
        public Decl find(String name) {
            if (cache.containsKey(name)) {
                return cache.get(name);
            }
            Decl d = null;
            int slash = name.lastIndexOf('/');
            if (slash > 0) {
                Path pkg = jrt.getPath("/packages/" + name.substring(0, slash).replace('/', '.'));
                if (Files.isDirectory(pkg)) {
                    try (var modules = Files.newDirectoryStream(pkg)) {
                        for (Path module : modules) {
                            Path p = jrt.getPath("/modules/" + module.getFileName() + "/" + name + ".class");
                            if (Files.exists(p)) {
                                d = parse(Files.readAllBytes(p), p.toString(), false);
                                break;
                            }
                        }
                    } catch (IOException e) {
                        throw new InputError("读不了 JDK 的类 " + name + "：" + e.getMessage());
                    }
                }
            }
            cache.put(name, d);
            return d;
        }
    }

    /** 从前往后找，先找到的算。 */
    static Universe chain(Universe... parts) {
        return name -> {
            for (Universe u : parts) {
                Decl d = u.find(name);
                if (d != null) {
                    return d;
                }
            }
            return null;
        };
    }

    /** 一个类的全部祖先（不含自己）：先父类一路到头，再接口。祖先找不到的跳过，缺类另外报。 */
    static List<Decl> ancestors(Universe u, Decl start) {
        LinkedHashMap<String, Decl> supers = new LinkedHashMap<>();
        LinkedHashMap<String, Decl> all = new LinkedHashMap<>();
        for (Decl d = start; d != null && d.parent() != null; ) {
            d = u.find(d.parent());
            if (d == null || supers.putIfAbsent(d.name(), d) != null) {
                break;
            }
        }
        all.putAll(supers);
        List<Decl> queue = new ArrayList<>(supers.values());
        queue.add(0, start);
        for (int i = 0; i < queue.size(); i++) {
            for (String n : queue.get(i).interfaces()) {
                Decl d = u.find(n);
                if (d != null && all.putIfAbsent(d.name(), d) == null) {
                    queue.add(d);
                }
            }
        }
        return List.copyOf(all.values());
    }

    static boolean isSubclass(Universe u, String sub, String sup) {
        if (sub.equals(sup)) {
            return true;
        }
        Decl d = u.find(sub);
        return d != null && ancestors(u, d).stream().anyMatch(a -> a.name().equals(sup));
    }

    /** 照 JVMS 5.4.3 找成员：自己、父类、接口。构造函数和类初始化只看自己。 */
    static Member resolve(Universe u, Decl owner, String name, String desc) {
        boolean method = desc.startsWith("(");
        String key = method ? name + desc : name + ":" + desc;
        Member own = (method ? owner.methods() : owner.fields()).get(key);
        if (own != null || name.equals("<init>")) {
            return own;
        }
        for (Decl a : ancestors(u, owner)) {
            Member m = (method ? a.methods() : a.fields()).get(key);
            if (m != null) {
                return m;
            }
        }
        // 接口的引用可以指到 Object 的方法
        if (method && owner.is(ACC_INTERFACE)) {
            return u.find("java/lang/Object").methods().get(key);
        }
        return null;
    }

    static boolean isGame(String name) {
        return name.startsWith("net/minecraft/") || name.startsWith("com/mojang/") || name.startsWith("net/neoforged/");
    }

    static String packageOf(String name) {
        return name.substring(0, Math.max(0, name.lastIndexOf('/')));
    }

    static final Pattern DESC_CLASS = Pattern.compile("L([^;<>]+);");

    static Set<String> classesIn(String desc) {
        Set<String> out = new LinkedHashSet<>();
        Matcher m = DESC_CLASS.matcher(desc);
        while (m.find()) {
            out.add(m.group(1));
        }
        return out;
    }

    /** 一条查出来的问题，同一条被几个 jar 的几个类碰到时合成一行。 */
    static final class Report {
        final Map<String, Map<String, Set<String>>> problems = new TreeMap<>();
        final Map<String, Map<String, Set<String>>> notes = new TreeMap<>();

        /** 报过几次，同一条重复报也算：用来判断某个类有没有问题。 */
        int hits;

        void problem(String kind, String what, String jar, String cls) {
            hits++;
            add(problems, kind, what, jar, cls);
        }

        void note(String kind, String what, String jar, String cls) {
            add(notes, kind, what, jar, cls);
        }

        private static void add(Map<String, Map<String, Set<String>>> to, String kind, String what, String jar, String cls) {
            to.computeIfAbsent(kind, k -> new TreeMap<>()).computeIfAbsent(what, k -> new TreeSet<>())
                .add(jar + "!" + cls.substring(cls.lastIndexOf('/') + 1));
        }

        int count() {
            return problems.values().stream().mapToInt(Map::size).sum();
        }

        static void print(PrintStream out, Map<String, Map<String, Set<String>>> from) {
            from.forEach((kind, items) -> {
                out.println("== " + kind + "（" + items.size() + "）");
                items.forEach((what, users) -> {
                    List<String> list = List.copyOf(users);
                    String shown = String.join("、", list.subList(0, Math.min(3, list.size())));
                    out.println("  " + what + "  ← " + shown + (list.size() > 3 ? " 等 " + list.size() + " 处" : ""));
                });
            });
        }
    }

    final Universe jdk = new Jdk();
    final Map<String, Decl> bridge;
    final Map<String, Decl> vanilla;
    /** NeoForge 给原版类加的扩展接口 → 里面的方法名。只按名字对，因为手上只有源码没有类文件。 */
    final Map<String, Set<String>> neoExtensions;
    final Report report = new Report();

    LinkCheck(Map<String, Decl> bridge, Map<String, Decl> vanilla, Map<String, Set<String>> neoExtensions) {
        this.bridge = bridge;
        this.vanilla = vanilla;
        this.neoExtensions = neoExtensions;
    }

    void checkMod(String jar, Map<String, Decl> mod) {
        for (String name : mod.keySet()) {
            if (bridge.containsKey(name)) {
                report.problem("模组里有和桥同名的类", name, jar, name);
            }
        }
        Universe real = chain(mod::get, bridge::get, jdk);
        Universe game = chain(mod::get, vanilla::get, bridge::get, jdk);
        for (Decl d : mod.values()) {
            int before = report.hits;
            checkClasses(jar, d, real);
            checkCode(jar, d, real, game);
            checkOverrides(jar, d, real, game);
            // 缺东西时校验器会跟着报一串，先补缺的
            if (report.hits == before) {
                verify(jar, d, real);
            }
        }
    }

    /** 常量池、成员描述符、注解里提到的每个类都要有。 */
    void checkClasses(String jar, Decl d, Universe real) {
        Set<String> names = new TreeSet<>();
        for (PoolEntry e : d.model().constantPool()) {
            switch (e) {
                case ClassEntry c -> {
                    String n = c.asInternalName();
                    if (n.startsWith("[")) {
                        names.addAll(classesIn(n));
                    } else {
                        names.add(n);
                    }
                }
                case java.lang.classfile.constantpool.NameAndTypeEntry t -> names.addAll(classesIn(t.type().stringValue()));
                case java.lang.classfile.constantpool.MethodTypeEntry t -> names.addAll(classesIn(t.descriptor().stringValue()));
                default -> {
                }
            }
        }
        Stream.concat(d.methods().values().stream(), d.fields().values().stream()).forEach(m -> names.addAll(classesIn(m.desc())));
        List<Annotation> annotations = new ArrayList<>();
        d.model().findAttribute(Attributes.runtimeVisibleAnnotations()).ifPresent(a -> annotations.addAll(a.annotations()));
        for (var m : d.model().methods()) {
            m.findAttribute(Attributes.runtimeVisibleAnnotations()).ifPresent(a -> annotations.addAll(a.annotations()));
        }
        for (var f : d.model().fields()) {
            f.findAttribute(Attributes.runtimeVisibleAnnotations()).ifPresent(a -> annotations.addAll(a.annotations()));
        }
        for (Annotation a : annotations) {
            checkAnnotation(jar, d, a, real, names);
        }
        for (String n : names) {
            Decl c = real.find(n);
            if (c == null) {
                report.problem("缺类", n, jar, d.name());
            } else if (isGame(n) && !c.is(ACC_PUBLIC) && !c.is(ACC_PROTECTED)) {
                report.problem("类不是公开的", n, jar, d.name());
            }
        }
        for (String n : d.interfaces()) {
            Decl c = real.find(n);
            if (c != null && !c.is(ACC_INTERFACE)) {
                report.problem("类和接口弄反", n + " 应该是接口", jar, d.name());
            }
        }
        Decl parent = d.parent() == null ? null : real.find(d.parent());
        if (parent != null && !d.is(ACC_INTERFACE) && (parent.is(ACC_INTERFACE) || parent.is(ACC_FINAL))) {
            report.problem("父类不能继承", parent.name(), jar, d.name());
        }
    }

    void checkAnnotation(String jar, Decl d, Annotation a, Universe real, Set<String> names) {
        Set<String> self = classesIn(a.className().stringValue());
        names.addAll(self);
        for (String n : self) {
            Decl c = real.find(n);
            for (AnnotationElement e : a.elements()) {
                if (c != null && c.methods().values().stream().noneMatch(m -> m.name().equals(e.name().stringValue()))) {
                    report.problem("缺方法", n + "." + e.name().stringValue() + "（注解的参数）", jar, d.name());
                }
                if (e.value() instanceof AnnotationValue.OfEnum v) {
                    names.addAll(classesIn(v.className().stringValue()));
                }
            }
        }
    }

    void checkCode(String jar, Decl d, Universe real, Universe game) {
        for (MethodModel m : d.model().methods()) {
            if (m.code().isEmpty()) {
                continue;
            }
            for (CodeElement e : m.code().get()) {
                switch (e) {
                    case InvokeInstruction i -> checkRef(jar, d, real, game, i.owner().asInternalName(), i.name().stringValue(),
                        i.type().stringValue(), i.opcode() == Opcode.INVOKESTATIC, i.isInterface());
                    case FieldInstruction f -> checkRef(jar, d, real, game, f.owner().asInternalName(), f.name().stringValue(),
                        f.type().stringValue(), f.opcode() == Opcode.GETSTATIC || f.opcode() == Opcode.PUTSTATIC, null);
                    case InvokeDynamicInstruction i -> checkLambda(jar, d, real, game, i);
                    default -> {
                    }
                }
            }
        }
    }

    void checkRef(String jar, Decl from, Universe real, Universe game, String owner, String name, String desc, boolean isStatic, Boolean isInterface) {
        if (owner.startsWith("[")) {
            return; // 数组的 clone 之类
        }
        Decl o = real.find(owner);
        Member m = o == null ? null : resolve(real, o, name, desc);
        String kind = desc.startsWith("(") ? "方法" : "字段";
        String what = owner + "." + name + " " + desc;
        if (m == null) {
            // MethodHandle.invokeExact、VarHandle 这类签名多态的方法，描述符随调用处变
            if (owner.startsWith("java/lang/invoke/")) {
                return;
            }
            // 引用写的多半是模组自己的子类，按原版里真正声明它的类报，照着补才方便
            Decl g = game.find(owner);
            Member in = g == null ? null : resolve(game, g, name, desc);
            report.problem("缺" + kind, in == null ? what : (in.is(ACC_STATIC) ? "static " : "") + in.owner() + "." + name + " " + desc,
                jar, from.name());
            return;
        }
        if (isInterface != null && isInterface != o.is(ACC_INTERFACE)) {
            report.problem("类和接口弄反", owner + (isInterface ? " 应该是接口" : " 应该是类"), jar, from.name());
        }
        if (m.is(ACC_STATIC) != isStatic) {
            report.problem("静态和实例弄反", what + (isStatic ? " 应该是静态的" : " 应该是实例的"), jar, from.name());
        }
        boolean ok = m.is(ACC_PUBLIC) || packageOf(m.owner()).equals(packageOf(from.name())) && !m.is(ACC_PRIVATE)
            || m.is(ACC_PROTECTED) && isSubclass(real, from.name(), m.owner())
            || m.owner().split("\\$")[0].equals(from.name().split("\\$")[0])
            || m.owner().equals("java/lang/Object");
        if (!ok) {
            report.problem("访问不到", what + "（在 " + m.owner() + " 里不够公开）", jar, from.name());
        }
    }

    /** lambda 和方法引用：接口要有、是接口，唯一的抽象方法名字和描述符对得上；指到的方法也要有。 */
    void checkLambda(String jar, Decl from, Universe real, Universe game, InvokeDynamicInstruction i) {
        for (var arg : i.invokedynamic().bootstrap().arguments()) {
            if (arg instanceof MethodHandleEntry h) {
                var ref = h.reference();
                int k = h.kind();
                checkRef(jar, from, real, game, ref.owner().asInternalName(), ref.name().stringValue(), ref.type().stringValue(),
                    k == 2 || k == 4 || k == 6, null);
            }
        }
        String boot = i.invokedynamic().bootstrap().bootstrapMethod().reference().owner().asInternalName();
        if (!boot.equals("java/lang/invoke/LambdaMetafactory")) {
            return;
        }
        String iface = MethodTypeDesc.ofDescriptor(i.type().stringValue()).returnType().descriptorString();
        iface = iface.substring(1, iface.length() - 1);
        Decl d = real.find(iface);
        if (d == null) {
            return;
        }
        String erased = ((java.lang.classfile.constantpool.MethodTypeEntry) i.invokedynamic().bootstrap().arguments().get(0))
            .descriptor().stringValue();
        Member m = resolve(real, d, i.name().stringValue(), erased);
        if (!d.is(ACC_INTERFACE) || m == null || !m.is(ACC_ABSTRACT)) {
            report.problem("函数接口对不上", iface + "." + i.name().stringValue() + " " + erased, jar, from.name());
        }
    }

    /** 模组类重写的方法不在常量池里：在原版里重写了谁，桥里就要有谁，不然引擎调不到它。 */
    void checkOverrides(String jar, Decl d, Universe real, Universe game) {
        List<Decl> gameAncestors = ancestors(game, d);
        List<Decl> realAncestors = ancestors(real, d);
        if (gameAncestors.stream().noneMatch(a -> isGame(a.name()))) {
            return;
        }
        for (Member m : d.methods().values()) {
            if (m.is(ACC_STATIC) || m.is(ACC_PRIVATE) || m.name().startsWith("<")) {
                continue;
            }
            Member inGame = overridden(gameAncestors, m);
            Member inReal = overridden(realAncestors, m);
            String what = m.name() + " " + m.desc();
            if (inReal != null && inReal.is(ACC_FINAL)) {
                report.problem("重写不了", inReal.owner() + "." + what + " 在桥里是 final", jar, d.name());
            }
            if (inReal != null) {
                continue;
            }
            if (inGame != null && isGame(inGame.owner())) {
                report.problem("缺方法（模组重写了它）", inGame.owner() + "." + what, jar, d.name());
            } else if (inGame == null && !m.is(ACC_SYNTHETIC)) {
                // Block 的扩展接口叫 IBlockExtension，别的照推；只看祖先自己的那几个，免得碰巧同名
                String ext = gameAncestors.stream()
                    .map(a -> "I" + a.name().substring(a.name().lastIndexOf('/') + 1) + "Extension")
                    .filter(i -> neoExtensions.getOrDefault(i, Set.of()).contains(m.name())).findFirst().orElse(null);
                if (ext != null) {
                    report.problem("缺方法（模组重写了它）", "NeoForge 的 " + ext + "." + what, jar, d.name());
                } else if (gameAncestors.stream().filter(a -> isGame(a.name()))
                    .anyMatch(a -> a.methods().values().stream().anyMatch(x -> x.name().equals(m.name()) && !x.is(ACC_PRIVATE)))) {
                    // 名字一样描述符不一样：多半是模组自己的重载，也可能是 NeoForge 改过签名，要人看一眼
                    report.note("和原版方法同名、描述符不同，原版 26.3 不会调它", what, jar, d.name());
                }
            }
        }
        if (!d.is(ACC_ABSTRACT) && !d.is(ACC_INTERFACE)) {
            List<Decl> chain = new ArrayList<>(realAncestors);
            chain.add(0, d);
            for (Decl a : realAncestors) {
                for (Member m : a.methods().values()) {
                    if (m.is(ACC_ABSTRACT) && isGame(a.name()) && chain.stream().map(c -> c.methods().get(m.key()))
                        .noneMatch(x -> x != null && !x.is(ACC_ABSTRACT) && !x.is(ACC_STATIC))) {
                        report.problem("模组没实现的抽象方法", m.owner() + "." + m.name() + " " + m.desc(), jar, d.name());
                    }
                }
            }
        }
    }

    static Member overridden(List<Decl> ancestors, Member m) {
        for (Decl a : ancestors) {
            Member x = a.methods().get(m.key());
            if (x != null && !x.is(ACC_STATIC) && !x.is(ACC_PRIVATE)
                && (x.is(ACC_PUBLIC) || x.is(ACC_PROTECTED) || packageOf(a.name()).equals(packageOf(m.owner())))) {
                return x;
            }
        }
        return null;
    }

    /** 用 JDK 的校验器照桥的继承关系核一遍类型：桥里漏写了一个接口、父类写错，会在这里露出来。 */
    void verify(String jar, Decl d, Universe real) {
        ClassHierarchyResolver resolver = desc -> {
            String n = desc.descriptorString();
            Decl c = n.startsWith("L") ? real.find(n.substring(1, n.length() - 1)) : null;
            if (c == null) {
                return null;
            }
            return c.is(ACC_INTERFACE) ? ClassHierarchyResolver.ClassHierarchyInfo.ofInterface()
                : ClassHierarchyResolver.ClassHierarchyInfo.ofClass(c.parent() == null ? null : ClassDesc.ofInternalName(c.parent()));
        };
        for (VerifyError e : ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(resolver)).verify(d.model())) {
            report.problem("校验不过", e.getMessage().lines().findFirst().orElse("?"), jar, d.name());
        }
        // 校验器把接口当 Object，不查对象实现了没有；桥里漏写接口由 checkBridge 的「漏了继承」查
    }

    /** 桥里 net.minecraft 的类要和原版 26.3 对得上：不许有原版没有的公开成员，继承关系和枚举的顺序不许错。 */
    void checkBridge() {
        Universe real = chain(bridge::get, jdk);
        Universe game = chain(vanilla::get, bridge::get, jdk);
        for (Decl b : bridge.values()) {
            if (!b.name().startsWith("net/minecraft/") && !b.name().startsWith("com/mojang/")) {
                continue;
            }
            boolean anonymous = b.name().matches(".*\\$\\d.*") || b.is(ACC_SYNTHETIC);
            Decl v = vanilla.get(b.name());
            if (v == null) {
                if (!b.extra() && !anonymous && (b.is(ACC_PUBLIC) || b.is(ACC_PROTECTED))) {
                    report.problem("桥里多出来的类", b.name(), "桥", b.name());
                }
                continue;
            }
            if (anonymous) {
                continue;
            }
            if (b.is(ACC_INTERFACE) != v.is(ACC_INTERFACE)) {
                report.problem("桥和原版对不上", b.name() + (v.is(ACC_INTERFACE) ? " 原版是接口" : " 原版是类"), "桥", b.name());
            }
            if (b.is(ACC_ABSTRACT) != v.is(ACC_ABSTRACT) && !v.is(ACC_ENUM)) {
                report.problem("桥和原版对不上", b.name() + (v.is(ACC_ABSTRACT) ? " 原版是抽象的" : " 原版不是抽象的"), "桥", b.name());
            }
            for (String p : b.parents()) {
                Decl pd = real.find(p);
                if (!v.parents().contains(p) && !isSubclass(game, b.name(), p) && !(pd != null && pd.extra())) {
                    report.problem("桥和原版对不上", b.name() + " 在原版里不是 " + p + " 的子类", "桥", b.name());
                }
            }
            for (Decl a : ancestors(game, v)) {
                // 桥里没写的祖先不要紧；写了却没继承，模组把它当那个祖先用时会在运行中才出错
                if (bridge.containsKey(a.name()) && !isSubclass(real, b.name(), a.name())) {
                    report.problem("桥里漏了继承", b.name() + " 在原版里是 " + a.name() + " 的子类", "桥", b.name());
                }
            }
            if (v.is(ACC_ENUM) && !b.enumConstants().equals(v.enumConstants())) {
                report.problem("桥和原版对不上", b.name() + " 的枚举常量或顺序不同，原版是 " + v.enumConstants(), "桥", b.name());
            }
            for (Collection<Member> members : List.of(b.methods().values(), b.fields().values())) {
                for (Member m : members) {
                    if (m.extra() || m.is(ACC_SYNTHETIC) || m.name().equals("<clinit>") || !(m.is(ACC_PUBLIC) || m.is(ACC_PROTECTED))) {
                        continue;
                    }
                    Member x = m.name().equals("<init>") ? v.methods().get(m.key()) : resolve(game, v, m.name(), m.desc());
                    String what = b.name() + "." + m.name() + " " + m.desc();
                    if (x == null) {
                        report.problem("桥里多出来的" + m.kind(), what, "桥", b.name());
                    } else if (x.is(ACC_STATIC) != m.is(ACC_STATIC)) {
                        report.problem("桥和原版对不上", what + (x.is(ACC_STATIC) ? " 原版是静态的" : " 原版是实例的"), "桥", b.name());
                    } else if (m.is(ACC_FINAL) && !x.is(ACC_FINAL) && !v.is(ACC_FINAL) && m.desc().startsWith("(")) {
                        report.problem("桥和原版对不上", what + " 原版不是 final", "桥", b.name());
                    }
                }
            }
        }
    }

    /** 从 NeoForge 源码的 common/extensions/ 里取扩展接口的方法名。 */
    static Map<String, Set<String>> readExtensions(Path neoforge) {
        Path dir = neoforge.resolve("src/main/java/net/neoforged/neoforge/common/extensions");
        if (!Files.isDirectory(dir)) {
            throw new InputError("找不到 NeoForge 的扩展接口目录：" + dir);
        }
        Pattern method = Pattern.compile("^    (?:default |static |@Nullable |public )*[\\w<>\\[\\], ?.@]+ (\\w+)\\(", Pattern.MULTILINE);
        Map<String, Set<String>> out = new TreeMap<>();
        try (Stream<Path> files = Files.list(dir)) {
            for (Path p : files.filter(x -> x.toString().endsWith(".java")).sorted().toList()) {
                String iface = p.getFileName().toString().replace(".java", "");
                Matcher m = method.matcher(Files.readString(p, StandardCharsets.UTF_8));
                while (m.find()) {
                    out.computeIfAbsent(iface, k -> new TreeSet<>()).add(m.group(1));
                }
            }
        } catch (IOException e) {
            throw new InputError("读不了 " + dir + "：" + e.getMessage());
        }
        // 认得出几个肯定有的，防止目录结构变了以后正则一个都没抓到还照样往下走
        for (String known : List.of("getSoundType", "getFriction")) {
            if (!out.getOrDefault("IBlockExtension", Set.of()).contains(known)) {
                throw new InputError("从 " + dir + " 里没认出 " + known + "，目录或写法变了");
            }
        }
        return out;
    }

    static int run(String[] args, PrintStream out) {
        Path bridge = null, vanilla = null, neoforge = null;
        boolean notes = false;
        List<Path> mods = new ArrayList<>();
        try {
            for (int i = 0; i < args.length; i++) {
                switch (args[i]) {
                    case "--bridge", "--vanilla", "--neoforge" -> {
                        if (i + 1 >= args.length) {
                            throw new InputError(args[i] + " 后面要跟路径");
                        }
                        Path p = Path.of(args[i + 1]);
                        switch (args[i++]) {
                            case "--bridge" -> bridge = p;
                            case "--vanilla" -> vanilla = p;
                            default -> neoforge = p;
                        }
                    }
                    case "--notes" -> notes = true;
                    default -> {
                        if (args[i].startsWith("-")) {
                            throw new InputError("不认识的选项：" + args[i]);
                        }
                        mods.add(Path.of(args[i]));
                    }
                }
            }
            if (bridge == null || vanilla == null || neoforge == null || mods.isEmpty()) {
                throw new InputError("用法：java LinkCheck.java --bridge <桥的 class 目录或 jar> --vanilla <26.3.jar> --neoforge <NeoForge 源码目录> [--notes] <模组 jar>...");
            }
            Map<String, Decl> vanillaClasses = readAll(vanilla, false);
            if (!vanillaClasses.containsKey("net/minecraft/world/level/block/Block")) {
                throw new InputError("不是没混淆的原版 jar（没有 net.minecraft.world.level.block.Block）：" + vanilla);
            }
            LinkCheck check = new LinkCheck(readAll(bridge, false), vanillaClasses, readExtensions(neoforge));
            check.checkBridge();
            int classes = 0;
            for (Path p : mods) {
                Map<String, Decl> mod = readAll(p, true);
                classes += mod.size();
                check.checkMod(p.getFileName().toString(), mod);
            }
            Report.print(out, check.report.problems);
            if (notes) {
                Report.print(out, check.report.notes);
            }
            int n = check.report.count();
            out.println(n == 0 ? "通过：" + mods.size() + " 个 jar、" + classes + " 个类，引用和重写的都对上了"
                : "没通过：" + mods.size() + " 个 jar、" + classes + " 个类，" + n + " 条");
            return n == 0 ? 0 : 1;
        } catch (InputError e) {
            out.println("没查成：" + e.getMessage());
            return 2;
        }
    }

    public static void main(String[] args) {
        PrintStream out = new PrintStream(System.out, true, StandardCharsets.UTF_8);
        System.exit(run(args, out));
    }
}
