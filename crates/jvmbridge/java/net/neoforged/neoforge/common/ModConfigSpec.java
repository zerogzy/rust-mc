package net.neoforged.neoforge.common;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.function.BooleanSupplier;
import java.util.function.DoubleSupplier;
import java.util.function.Function;
import java.util.function.IntSupplier;
import java.util.function.LongSupplier;
import java.util.function.Predicate;
import java.util.function.Supplier;
import net.neoforged.fml.config.IConfigSpec;
import net.rmc.Extra;
import net.rmc.Todo;
import org.apache.commons.lang3.tuple.Pair;
import rmc.bridge.Native;

/**
 * 模组配置的声明（compat-bridge-2 design.md D4）。这里只记下写了什么，注册时重放到引擎的 mod-config；读写文件、改正都在引擎里，
 * 读完以后把值交回来。
 */
public class ModConfigSpec implements IConfigSpec {
    // 种类，和 Rust 的 config::kind 一一对应
    private static final int PLAIN = 0;
    private static final int RANGE = 1;
    private static final int IN_LIST = 2;
    private static final int LIST = 3;
    private static final int LIST_ALLOW_EMPTY = 4;
    private static final int NAMES = 5;

    /** 一步声明：注释、进分类、退分类、一项。 */
    private interface Step {
        void replay();
    }

    private final List<Step> steps;
    private final List<ConfigValue<?>> values;
    private boolean loaded;

    private ModConfigSpec(List<Step> steps, List<ConfigValue<?>> values) {
        this.steps = steps;
        this.values = values;
    }

    @Override
    public boolean isEmpty() {
        return this.values.isEmpty();
    }

    public boolean isLoaded() {
        return this.loaded;
    }

    public void save() {
        Todo.once("保存配置（ModConfigSpec.save）");
    }

    /** 把声明交给引擎。 */
    @Extra
    public void rmcReplay() {
        this.steps.forEach(Step::replay);
    }

    /** 引擎读完文件了：取值。 */
    @Extra
    public void rmcLoad() {
        for (ConfigValue<?> v : this.values) {
            v.load();
        }
        this.loaded = true;
    }

    /** STARTUP：引擎没有这一类，一直是默认值。 */
    @Extra
    public void rmcDefaults() {
        for (ConfigValue<?> v : this.values) {
            v.loadDefault();
        }
        this.loaded = true;
    }

    /** 带校验函数的项，按引擎给的编号。 */
    private static final Map<Integer, ConfigValue<?>> CHECKED = new HashMap<>();

    /** 引擎问：这个值（列表是一个元素）过不过得了校验函数。 */
    @Extra
    public static boolean rmcTest(int index, String value) {
        ConfigValue<?> v = CHECKED.get(index);
        // 登记的过程中引擎就会拿默认值来问，这时编号还没给回来
        return v == null ? testing == null || testing.accepts(value) : v.accepts(value);
    }

    /** 正在登记的那一项。 */
    private static ConfigValue<?> testing;

    // ---- 值的类型 ----

    /** 引擎认的几种，序号和 Rust 的 config::value 一一对应。 */
    private enum Type {
        BOOL {
            @Override
            Object parse(String s) {
                return Boolean.valueOf(s);
            }
        },
        INT {
            @Override
            Object parse(String s) {
                return Integer.valueOf(s);
            }
        },
        LONG {
            @Override
            Object parse(String s) {
                return Long.valueOf(s);
            }
        },
        DOUBLE {
            @Override
            Object parse(String s) {
                return Double.valueOf(s);
            }
        },
        STRING {
            @Override
            Object parse(String s) {
                return s;
            }
        };

        abstract Object parse(String s);

        static Type of(Object o, String path) {
            return switch (o) {
                case Boolean b -> BOOL;
                case Integer i -> INT;
                case Long l -> LONG;
                case Double d -> DOUBLE;
                case String s -> STRING;
                default -> throw new IllegalArgumentException("配置项 " + path + " 的值是 " + o.getClass().getName() + "，兼容桥只认布尔、整数、长整数、双精度、文字、枚举和它们的列表");
            };
        }
    }

    private static String[] texts(Collection<?> values) {
        return values.stream().map(v -> v instanceof Enum<?> e ? e.name() : String.valueOf(v)).toArray(String[]::new);
    }

    // ---- 声明 ----

    public static class Builder {
        private final List<Step> steps = new ArrayList<>();
        private final List<ConfigValue<?>> values = new ArrayList<>();
        private final List<String> currentPath = new ArrayList<>();
        /** 攒着的注释还没用掉。 */
        private boolean dangling;

        private <V extends ConfigValue<?>> V add(V v) {
            this.dangling = false;
            this.values.add(v);
            this.steps.add(((ConfigValue<?>) v)::declare);
            return v;
        }

        private List<String> full(List<String> path) {
            List<String> out = new ArrayList<>(this.currentPath);
            out.addAll(path);
            return out;
        }

        private static List<String> split(String path) {
            return Arrays.asList(path.split("\\.", -1));
        }

        /** 每项的声明都到这里。 */
        private <T> Spec<T> spec(int kind, List<String> path, Supplier<? extends T> def, Collection<?> more, Predicate<Object> validator) {
            return new Spec<>(this, kind, this.full(path), String.join(".", path), def, more, validator);
        }

        @SuppressWarnings("unchecked")
        private <T> ConfigValue<T> plain(List<String> path, Supplier<T> def, Predicate<Object> validator) {
            Object value = def.get();
            if (value instanceof Enum<?> e) {
                // 校验函数收的是枚举值；过不了的不列进允许的值
                return (ConfigValue<T>) this.names(path, (Supplier<Enum<?>>) def, e.getDeclaringClass(), validator);
            }
            if (value instanceof List<?>) {
                // 校验函数收的是整个列表，引擎只能一个一个元素问
                if (validator != null) {
                    Todo.once("define(列表, 校验函数) 的校验");
                }
                return this.add(new ConfigValue<>(this.spec(LIST_ALLOW_EMPTY, path, def, List.of(), null)));
            }
            return this.add(new ConfigValue<>(this.spec(PLAIN, path, def, List.of(), validator)));
        }

        @SuppressWarnings({"unchecked", "rawtypes"})
        private EnumValue names(List<String> path, Supplier<? extends Enum<?>> def, Class<?> type, Predicate<Object> validator) {
            List<Object> ok = Arrays.stream(type.getEnumConstants()).filter(c -> validator == null || validator.test(c)).map(c -> (Object) c).toList();
            return this.add(new EnumValue(this.spec(NAMES, path, def, ok, null), type));
        }

        public <T> ConfigValue<T> define(String path, T defaultValue) {
            return this.define(split(path), defaultValue);
        }

        public <T> ConfigValue<T> define(List<String> path, T defaultValue) {
            return this.plain(path, () -> defaultValue, null);
        }

        public <T> ConfigValue<T> define(String path, T defaultValue, Predicate<Object> validator) {
            return this.define(split(path), defaultValue, validator);
        }

        public <T> ConfigValue<T> define(List<String> path, T defaultValue, Predicate<Object> validator) {
            return this.plain(path, () -> defaultValue, validator);
        }

        public <T> ConfigValue<T> define(String path, Supplier<T> defaultSupplier, Predicate<Object> validator) {
            return this.define(split(path), defaultSupplier, validator);
        }

        public <T> ConfigValue<T> define(List<String> path, Supplier<T> defaultSupplier, Predicate<Object> validator) {
            return this.plain(path, defaultSupplier, validator);
        }

        public <V extends Comparable<? super V>> ConfigValue<V> defineInRange(String path, V defaultValue, V min, V max, Class<V> clazz) {
            return this.defineInRange(split(path), (Supplier<V>) () -> defaultValue, min, max, clazz);
        }

        public <V extends Comparable<? super V>> ConfigValue<V> defineInRange(List<String> path, V defaultValue, V min, V max, Class<V> clazz) {
            return this.defineInRange(path, (Supplier<V>) () -> defaultValue, min, max, clazz);
        }

        public <V extends Comparable<? super V>> ConfigValue<V> defineInRange(String path, Supplier<V> defaultSupplier, V min, V max, Class<V> clazz) {
            return this.defineInRange(split(path), defaultSupplier, min, max, clazz);
        }

        public <V extends Comparable<? super V>> ConfigValue<V> defineInRange(List<String> path, Supplier<V> defaultSupplier, V min, V max, Class<V> clazz) {
            return this.add(new ConfigValue<>(this.range(path, defaultSupplier, min, max)));
        }

        private <V extends Comparable<? super V>> Spec<V> range(List<String> path, Supplier<V> def, V min, V max) {
            if (min.compareTo(max) > 0) {
                throw new IllegalArgumentException("Range min must be less then max.");
            }
            return this.spec(RANGE, path, def, List.of(min, max), null);
        }

        public <T> ConfigValue<T> defineInList(String path, T defaultValue, Collection<? extends T> acceptableValues) {
            return this.defineInList(split(path), () -> defaultValue, acceptableValues);
        }

        public <T> ConfigValue<T> defineInList(String path, Supplier<T> defaultSupplier, Collection<? extends T> acceptableValues) {
            return this.defineInList(split(path), defaultSupplier, acceptableValues);
        }

        public <T> ConfigValue<T> defineInList(List<String> path, T defaultValue, Collection<? extends T> acceptableValues) {
            return this.defineInList(path, () -> defaultValue, acceptableValues);
        }

        public <T> ConfigValue<T> defineInList(List<String> path, Supplier<T> defaultSupplier, Collection<? extends T> acceptableValues) {
            return this.add(new ConfigValue<>(this.spec(IN_LIST, path, defaultSupplier, acceptableValues, null)));
        }

        private <T> ConfigValue<List<? extends T>> list(int kind, List<String> path, Supplier<List<? extends T>> def, Predicate<Object> elementValidator) {
            return this.add(new ConfigValue<>(this.spec(kind, path, def, List.of(), elementValidator)));
        }

        public <T> ConfigValue<List<? extends T>> defineList(String path, List<? extends T> defaultValue, Predicate<Object> elementValidator) {
            return this.list(LIST, split(path), () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                String path, List<? extends T> defaultValue, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, split(path), () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                String path, Supplier<List<? extends T>> defaultSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, split(path), defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                String path, Supplier<List<? extends T>> defaultSupplier, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, split(path), defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(List<String> path, List<? extends T> defaultValue, Predicate<Object> elementValidator) {
            return this.list(LIST, path, () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                List<String> path, List<? extends T> defaultValue, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, path, () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                List<String> path, Supplier<List<? extends T>> defaultSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, path, defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineList(
                List<String> path, Supplier<List<? extends T>> defaultSupplier, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST, path, defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(String path, List<? extends T> defaultValue, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, split(path), () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                String path, List<? extends T> defaultValue, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, split(path), () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                String path, Supplier<List<? extends T>> defaultSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, split(path), defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                String path, Supplier<List<? extends T>> defaultSupplier, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, split(path), defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                List<String> path, List<? extends T> defaultValue, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, path, () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                List<String> path, List<? extends T> defaultValue, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, path, () -> defaultValue, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                List<String> path, Supplier<List<? extends T>> defaultSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, path, defaultSupplier, elementValidator);
        }

        public <T> ConfigValue<List<? extends T>> defineListAllowEmpty(
                List<String> path, Supplier<List<? extends T>> defaultSupplier, Supplier<T> newElementSupplier, Predicate<Object> elementValidator) {
            return this.list(LIST_ALLOW_EMPTY, path, defaultSupplier, elementValidator);
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(String path, V defaultValue) {
            return this.defineEnum(split(path), defaultValue);
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(List<String> path, V defaultValue) {
            return this.defineEnum(path, defaultValue, defaultValue.getDeclaringClass().getEnumConstants());
        }

        @SafeVarargs
        public final <V extends Enum<V>> EnumValue<V> defineEnum(String path, V defaultValue, V... acceptableValues) {
            return this.defineEnum(split(path), defaultValue, acceptableValues);
        }

        @SafeVarargs
        public final <V extends Enum<V>> EnumValue<V> defineEnum(List<String> path, V defaultValue, V... acceptableValues) {
            return this.defineEnum(path, defaultValue, Arrays.asList(acceptableValues));
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(String path, V defaultValue, Collection<V> acceptableValues) {
            return this.defineEnum(split(path), defaultValue, acceptableValues);
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(List<String> path, V defaultValue, Collection<V> acceptableValues) {
            return this.defineEnum(path, defaultValue, acceptableValues::contains);
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(String path, V defaultValue, Predicate<Object> validator) {
            return this.defineEnum(split(path), defaultValue, validator);
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(List<String> path, V defaultValue, Predicate<Object> validator) {
            return this.defineEnum(path, () -> defaultValue, validator, defaultValue.getDeclaringClass());
        }

        public <V extends Enum<V>> EnumValue<V> defineEnum(String path, Supplier<V> defaultSupplier, Predicate<Object> validator, Class<V> clazz) {
            return this.defineEnum(split(path), defaultSupplier, validator, clazz);
        }

        @SuppressWarnings("unchecked")
        public <V extends Enum<V>> EnumValue<V> defineEnum(List<String> path, Supplier<V> defaultSupplier, Predicate<Object> validator, Class<V> clazz) {
            return (EnumValue<V>) this.names(path, defaultSupplier, clazz, validator);
        }

        public BooleanValue define(String path, boolean defaultValue) {
            return this.define(split(path), defaultValue);
        }

        public BooleanValue define(List<String> path, boolean defaultValue) {
            return this.define(path, (Supplier<Boolean>) () -> defaultValue);
        }

        public BooleanValue define(String path, Supplier<Boolean> defaultSupplier) {
            return this.define(split(path), defaultSupplier);
        }

        public BooleanValue define(List<String> path, Supplier<Boolean> defaultSupplier) {
            return this.add(new BooleanValue(this.spec(PLAIN, path, defaultSupplier, List.of(), null)));
        }

        public DoubleValue defineInRange(String path, double defaultValue, double min, double max) {
            return this.defineInRange(split(path), defaultValue, min, max);
        }

        public DoubleValue defineInRange(List<String> path, double defaultValue, double min, double max) {
            return this.defineInRange(path, (Supplier<Double>) () -> defaultValue, min, max);
        }

        public DoubleValue defineInRange(String path, Supplier<Double> defaultSupplier, double min, double max) {
            return this.defineInRange(split(path), defaultSupplier, min, max);
        }

        public DoubleValue defineInRange(List<String> path, Supplier<Double> defaultSupplier, double min, double max) {
            return this.add(new DoubleValue(this.range(path, defaultSupplier, min, max)));
        }

        public IntValue defineInRange(String path, int defaultValue, int min, int max) {
            return this.defineInRange(split(path), defaultValue, min, max);
        }

        public IntValue defineInRange(List<String> path, int defaultValue, int min, int max) {
            return this.defineInRange(path, (Supplier<Integer>) () -> defaultValue, min, max);
        }

        public IntValue defineInRange(String path, Supplier<Integer> defaultSupplier, int min, int max) {
            return this.defineInRange(split(path), defaultSupplier, min, max);
        }

        public IntValue defineInRange(List<String> path, Supplier<Integer> defaultSupplier, int min, int max) {
            return this.add(new IntValue(this.range(path, defaultSupplier, min, max)));
        }

        public LongValue defineInRange(String path, long defaultValue, long min, long max) {
            return this.defineInRange(split(path), defaultValue, min, max);
        }

        public LongValue defineInRange(List<String> path, long defaultValue, long min, long max) {
            return this.defineInRange(path, (Supplier<Long>) () -> defaultValue, min, max);
        }

        public LongValue defineInRange(String path, Supplier<Long> defaultSupplier, long min, long max) {
            return this.defineInRange(split(path), defaultSupplier, min, max);
        }

        public LongValue defineInRange(List<String> path, Supplier<Long> defaultSupplier, long min, long max) {
            return this.add(new LongValue(this.range(path, defaultSupplier, min, max)));
        }

        public Builder comment(String comment) {
            this.dangling = true;
            this.steps.add(() -> Native.configComment(comment));
            return this;
        }

        public Builder comment(String... comment) {
            for (String line : comment) {
                this.comment(line);
            }
            return this;
        }

        /** 翻译键只有配置界面用，引擎没有。 */
        public Builder translation(String translationKey) {
            return this;
        }

        public Builder worldRestart() {
            return this;
        }

        public Builder gameRestart() {
            return this;
        }

        public Builder push(String path) {
            return this.push(split(path));
        }

        public Builder push(List<String> path) {
            this.dangling = false;
            this.currentPath.addAll(path);
            String all = String.join(".", path);
            this.steps.add(() -> Native.configPush(all));
            return this;
        }

        public Builder pop() {
            return this.pop(1);
        }

        public Builder pop(int count) {
            if (count > this.currentPath.size()) {
                throw new IllegalArgumentException("Attempted to pop " + count + " elements when we only had: " + this.currentPath);
            }
            for (int i = 0; i < count; i++) {
                this.currentPath.removeLast();
                this.steps.add(Native::configPop);
            }
            return this;
        }

        public <T> Pair<T, ModConfigSpec> configure(Function<Builder, T> consumer) {
            T o = consumer.apply(this);
            return Pair.of(o, this.build());
        }

        public ModConfigSpec build() {
            if (this.dangling) {
                throw new IllegalStateException("Non-empty comment when empty expected");
            }
            ModConfigSpec spec = new ModConfigSpec(List.copyOf(this.steps), List.copyOf(this.values));
            this.values.forEach(v -> v.owner = spec);
            return spec;
        }
    }

    /** 一项的声明。 */
    private record Spec<T>(
            Builder parent, int kind, List<String> path, String name, Supplier<? extends T> def, Collection<?> more, Predicate<Object> validator) {}

    // ---- 值 ----

    public static class ConfigValue<T> implements Supplier<T> {
        private final Spec<T> spec;
        private ModConfigSpec owner;
        /** 引擎给的编号。 */
        private int index = -1;
        private T value;

        private ConfigValue(Spec<T> spec) {
            this.spec = spec;
        }

        public List<String> getPath() {
            return new ArrayList<>(this.spec.path());
        }

        private boolean isList() {
            return this.spec.kind() == LIST || this.spec.kind() == LIST_ALLOW_EMPTY;
        }

        /** 列表看第一个元素；空列表看不出来，按文字。 */
        private Type type() {
            T def = this.spec.def().get();
            Object one = def instanceof List<?> l ? l.isEmpty() ? "" : l.getFirst() : def;
            return one instanceof Enum<?> ? Type.STRING : Type.of(one, this.spec.name());
        }

        private void declare() {
            T def = this.spec.def().get();
            testing = this.spec.validator() == null ? null : this;
            try {
                this.index = Native.configValue(this.spec.kind(), this.type().ordinal(), this.spec.name(),
                        texts(def instanceof List<?> l ? l : List.of(def)), texts(this.spec.more()), this.spec.validator() != null);
            } finally {
                testing = null;
            }
            if (this.spec.validator() != null) {
                CHECKED.put(this.index, this);
            }
        }

        private boolean accepts(String text) {
            return this.spec.validator().test(this.type().parse(text));
        }

        @SuppressWarnings("unchecked")
        private void load() {
            String[] now = Native.configRead(this.index);
            Type type = this.type();
            this.value = this.isList() ? (T) Arrays.stream(now).map(type::parse).toList() : this.parse(type, now[0]);
        }

        @SuppressWarnings("unchecked")
        T parse(Type type, String text) {
            return (T) type.parse(text);
        }

        private void loadDefault() {
            this.value = this.getDefault();
        }

        @Override
        public T get() {
            return this.getRaw();
        }

        public T getRaw() {
            if (this.owner == null) {
                throw new NullPointerException("Cannot get config value before spec is built");
            }
            if (this.value == null) {
                throw new IllegalStateException("Cannot get config value before config is loaded.");
            }
            return this.value;
        }

        public T getDefault() {
            return this.spec.def().get();
        }

        public Builder next() {
            return this.spec.parent();
        }

        /** 只改内存里的，不写文件。 */
        public void set(T value) {
            if (this.owner == null || !this.owner.loaded) {
                throw new NullPointerException("Cannot set config value without assigned Config object present");
            }
            this.value = value;
        }

        public void save() {
            Todo.once("保存配置（ConfigValue.save）");
        }

        public void clearCache() {}
    }

    public static class BooleanValue extends ConfigValue<Boolean> implements BooleanSupplier {
        private BooleanValue(Spec<Boolean> spec) {
            super(spec);
        }

        @Override
        public boolean getAsBoolean() {
            return this.get();
        }

        public boolean isTrue() {
            return this.getAsBoolean();
        }

        public boolean isFalse() {
            return !this.getAsBoolean();
        }
    }

    public static class IntValue extends ConfigValue<Integer> implements IntSupplier {
        private IntValue(Spec<Integer> spec) {
            super(spec);
        }

        @Override
        public int getAsInt() {
            return this.get();
        }
    }

    public static class LongValue extends ConfigValue<Long> implements LongSupplier {
        private LongValue(Spec<Long> spec) {
            super(spec);
        }

        @Override
        public long getAsLong() {
            return this.get();
        }
    }

    public static class DoubleValue extends ConfigValue<Double> implements DoubleSupplier {
        private DoubleValue(Spec<Double> spec) {
            super(spec);
        }

        @Override
        public double getAsDouble() {
            return this.get();
        }
    }

    public static class EnumValue<T extends Enum<T>> extends ConfigValue<T> {
        private final Class<T> clazz;

        private EnumValue(Spec<T> spec, Class<T> clazz) {
            super(spec);
            this.clazz = clazz;
        }

        @Override
        T parse(Type type, String text) {
            return Enum.valueOf(this.clazz, text);
        }
    }
}
