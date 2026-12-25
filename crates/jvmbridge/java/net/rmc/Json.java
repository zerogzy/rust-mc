package net.rmc;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Optional;
import java.util.stream.Stream;
import java.util.Iterator;
import net.minecraft.world.level.storage.ValueInput;
import net.minecraft.world.level.storage.ValueOutput;

/**
 * 方块实体的存档数据（compat-bridge-3 design.md D3）：引擎存的是 json，这里读写它，套上原版的 ValueInput、ValueOutput。
 * 对象是 Map，数组是 List，整数是 Long，小数是 Double。
 */
public final class Json {
    private Json() {}

    // ---- 写 ----

    public static String write(Object value) {
        StringBuilder out = new StringBuilder();
        write(value, out);
        return out.toString();
    }

    private static void write(Object value, StringBuilder out) {
        switch (value) {
            case Map<?, ?> m -> {
                out.append('{');
                String sep = "";
                for (Map.Entry<?, ?> e : m.entrySet()) {
                    out.append(sep);
                    string((String) e.getKey(), out);
                    out.append(':');
                    write(e.getValue(), out);
                    sep = ",";
                }
                out.append('}');
            }
            case List<?> l -> {
                out.append('[');
                String sep = "";
                for (Object o : l) {
                    out.append(sep);
                    write(o, out);
                    sep = ",";
                }
                out.append(']');
            }
            case String s -> string(s, out);
            // json 没有这几个数，读的时候按缺了算
            case Double d when d.isNaN() || d.isInfinite() -> out.append("null");
            default -> out.append(value);
        }
    }

    private static void string(String s, StringBuilder out) {
        out.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') {
                out.append('\\').append(c);
            } else if (c < 0x20 || Character.isSurrogate(c)) {
                out.append(String.format("\\u%04x", (int) c));
            } else {
                out.append(c);
            }
        }
        out.append('"');
    }

    // ---- 读 ----

    /** 引擎给的总是合法的 json 对象。 */
    @SuppressWarnings("unchecked")
    public static Map<String, Object> read(String text) {
        return (Map<String, Object>) new Reader(text).value();
    }

    private static final class Reader {
        private final String s;
        private int at;

        Reader(String s) {
            this.s = s;
        }

        private char peek() {
            while (Character.isWhitespace(this.s.charAt(this.at))) {
                this.at++;
            }
            return this.s.charAt(this.at);
        }

        private boolean skip(char c) {
            if (this.peek() == c) {
                this.at++;
                return true;
            }
            return false;
        }

        private void need(char c) {
            if (!this.skip(c)) {
                throw new IllegalArgumentException("json 第 " + this.at + " 个字应是 " + c);
            }
        }

        Object value() {
            switch (this.peek()) {
                case '{': {
                    this.at++;
                    Map<String, Object> out = new LinkedHashMap<>();
                    while (!this.skip('}')) {
                        String key = this.string();
                        this.need(':');
                        out.put(key, this.value());
                        this.skip(',');
                    }
                    return out;
                }
                case '[': {
                    this.at++;
                    List<Object> out = new ArrayList<>();
                    while (!this.skip(']')) {
                        out.add(this.value());
                        this.skip(',');
                    }
                    return out;
                }
                case '"':
                    return this.string();
                default: {
                    int from = this.at;
                    while (this.at < this.s.length() && ",]} \t\r\n".indexOf(this.s.charAt(this.at)) < 0) {
                        this.at++;
                    }
                    String word = this.s.substring(from, this.at);
                    return switch (word) {
                        case "true" -> true;
                        case "false" -> false;
                        case "null" -> null;
                        default -> number(word);
                    };
                }
            }
        }

        private static Object number(String word) {
            if (word.matches("-?\\d+")) {
                try {
                    return Long.valueOf(word);
                } catch (NumberFormatException e) {
                    // 超过 long 的当小数
                }
            }
            return Double.valueOf(word);
        }

        private String string() {
            this.need('"');
            StringBuilder out = new StringBuilder();
            while (true) {
                char c = this.s.charAt(this.at++);
                if (c == '"') {
                    return out.toString();
                }
                if (c != '\\') {
                    out.append(c);
                    continue;
                }
                char e = this.s.charAt(this.at++);
                switch (e) {
                    case 'n' -> out.append('\n');
                    case 't' -> out.append('\t');
                    case 'r' -> out.append('\r');
                    case 'b' -> out.append('\b');
                    case 'f' -> out.append('\f');
                    case 'u' -> {
                        out.append((char) Integer.parseInt(this.s.substring(this.at, this.at + 4), 16));
                        this.at += 4;
                    }
                    default -> out.append(e);
                }
            }
        }
    }

    // ---- 套上原版的接口 ----

    /** 缺的、类型不对的都按没有算，和原版一样。 */
    public static final class Input implements ValueInput {
        private final Map<String, Object> map;

        public Input(Map<String, Object> map) {
            this.map = map;
        }

        private Optional<Number> number(String name) {
            return this.map.get(name) instanceof Number n ? Optional.of(n) : Optional.empty();
        }

        @SuppressWarnings("unchecked")
        private static ValueInput of(Object o) {
            return new Input((Map<String, Object>) o);
        }

        @Override
        public Optional<ValueInput> child(String name) {
            return this.map.get(name) instanceof Map<?, ?> m ? Optional.of(of(m)) : Optional.empty();
        }

        @Override
        public ValueInput childOrEmpty(String name) {
            return this.child(name).orElseGet(() -> new Input(Map.of()));
        }

        @Override
        public Optional<ValueInputList> childrenList(String name) {
            if (!(this.map.get(name) instanceof List<?> l)) {
                return Optional.empty();
            }
            List<ValueInput> all = l.stream().filter(Map.class::isInstance).map(Input::of).toList();
            return Optional.of(new ValueInputList() {
                @Override
                public boolean isEmpty() {
                    return all.isEmpty();
                }

                @Override
                public Stream<ValueInput> stream() {
                    return all.stream();
                }

                @Override
                public Iterator<ValueInput> iterator() {
                    return all.iterator();
                }
            });
        }

        @Override
        public ValueInputList childrenListOrEmpty(String name) {
            return this.childrenList(name).orElseGet(() -> new Input(Map.of(name, List.of())).childrenList(name).orElseThrow());
        }

        /** 布尔在 nbt 里是 0 和 1，旧存档可能是数。 */
        @Override
        public boolean getBooleanOr(String name, boolean defaultValue) {
            return this.map.get(name) instanceof Boolean b ? b : this.number(name).map(n -> n.byteValue() != 0).orElse(defaultValue);
        }

        @Override
        public byte getByteOr(String name, byte defaultValue) {
            return this.number(name).map(Number::byteValue).orElse(defaultValue);
        }

        @Override
        public int getShortOr(String name, short defaultValue) {
            return this.number(name).map(Number::shortValue).orElse(defaultValue);
        }

        @Override
        public Optional<Integer> getInt(String name) {
            return this.number(name).map(Number::intValue);
        }

        @Override
        public int getIntOr(String name, int defaultValue) {
            return this.getInt(name).orElse(defaultValue);
        }

        @Override
        public Optional<Long> getLong(String name) {
            return this.number(name).map(Number::longValue);
        }

        @Override
        public long getLongOr(String name, long defaultValue) {
            return this.getLong(name).orElse(defaultValue);
        }

        @Override
        public float getFloatOr(String name, float defaultValue) {
            return this.number(name).map(Number::floatValue).orElse(defaultValue);
        }

        @Override
        public double getDoubleOr(String name, double defaultValue) {
            return this.number(name).map(Number::doubleValue).orElse(defaultValue);
        }

        @Override
        public Optional<String> getString(String name) {
            return this.map.get(name) instanceof String s ? Optional.of(s) : Optional.empty();
        }

        @Override
        public String getStringOr(String name, String defaultValue) {
            return this.getString(name).orElse(defaultValue);
        }

        @Override
        public Optional<int[]> getIntArray(String name) {
            return this.map.get(name) instanceof List<?> l && l.stream().allMatch(Number.class::isInstance)
                    ? Optional.of(l.stream().mapToInt(n -> ((Number) n).intValue()).toArray())
                    : Optional.empty();
        }
    }

    public static final class Output implements ValueOutput {
        public final Map<String, Object> map = new LinkedHashMap<>();

        @Override
        public void putBoolean(String name, boolean value) {
            this.map.put(name, value);
        }

        @Override
        public void putByte(String name, byte value) {
            this.map.put(name, (long) value);
        }

        @Override
        public void putShort(String name, short value) {
            this.map.put(name, (long) value);
        }

        @Override
        public void putInt(String name, int value) {
            this.map.put(name, (long) value);
        }

        @Override
        public void putLong(String name, long value) {
            this.map.put(name, value);
        }

        @Override
        public void putFloat(String name, float value) {
            this.map.put(name, (double) value);
        }

        @Override
        public void putDouble(String name, double value) {
            this.map.put(name, value);
        }

        @Override
        public void putString(String name, String value) {
            this.map.put(name, value);
        }

        @Override
        public void putIntArray(String name, int[] value) {
            List<Object> l = new ArrayList<>();
            for (int v : value) {
                l.add((long) v);
            }
            this.map.put(name, l);
        }

        @Override
        public ValueOutput child(String name) {
            Output c = new Output();
            this.map.put(name, c.map);
            return c;
        }

        @Override
        public ValueOutputList childrenList(String name) {
            List<Object> l = new ArrayList<>();
            this.map.put(name, l);
            return new ValueOutputList() {
                @Override
                public ValueOutput addChild() {
                    Output c = new Output();
                    l.add(c.map);
                    return c;
                }

                @Override
                public void discardLast() {
                    l.removeLast();
                }

                @Override
                public boolean isEmpty() {
                    return l.isEmpty();
                }
            };
        }

        @Override
        public void discard(String name) {
            this.map.remove(name);
        }

        @Override
        public boolean isEmpty() {
            return this.map.isEmpty();
        }
    }
}
