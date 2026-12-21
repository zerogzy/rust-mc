package modelref;

import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/** 极简 JSON 写出：Map / List / Number / String / Boolean / null / float[] / double[] / int[]。 */
public final class Json {
    private Json() {}

    public static Map<String, Object> obj() {
        return new LinkedHashMap<>();
    }

    public static List<Object> arr() {
        return new ArrayList<>();
    }

    public static String write(Object o) {
        StringBuilder sb = new StringBuilder(1 << 16);
        put(sb, o, 0);
        sb.append('\n');
        return sb.toString();
    }

    private static void indent(StringBuilder sb, int n) {
        sb.append('\n');
        for (int i = 0; i < n; i++) sb.append("  ");
    }

    /** 只含数字的短数组写成一行，省地方。 */
    private static boolean flat(List<?> l) {
        for (Object o : l) {
            if (!(o instanceof Number) && !(o instanceof String) && !(o instanceof Boolean) && o != null) return false;
        }
        return true;
    }

    @SuppressWarnings("unchecked")
    private static void put(StringBuilder sb, Object o, int d) {
        if (o == null) {
            sb.append("null");
        } else if (o instanceof String s) {
            str(sb, s);
        } else if (o instanceof Boolean b) {
            sb.append(b);
        } else if (o instanceof Float f) {
            num(sb, f.doubleValue());
        } else if (o instanceof Double x) {
            num(sb, x);
        } else if (o instanceof Number n) {
            sb.append(n.longValue());
        } else if (o instanceof float[] a) {
            List<Object> l = new ArrayList<>();
            for (float v : a) l.add(v);
            put(sb, l, d);
        } else if (o instanceof double[] a) {
            List<Object> l = new ArrayList<>();
            for (double v : a) l.add(v);
            put(sb, l, d);
        } else if (o instanceof int[] a) {
            List<Object> l = new ArrayList<>();
            for (int v : a) l.add(v);
            put(sb, l, d);
        } else if (o instanceof Map<?, ?> m) {
            if (m.isEmpty()) {
                sb.append("{}");
                return;
            }
            sb.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> e : m.entrySet()) {
                if (!first) sb.append(',');
                first = false;
                indent(sb, d + 1);
                str(sb, String.valueOf(e.getKey()));
                sb.append(": ");
                put(sb, e.getValue(), d + 1);
            }
            indent(sb, d);
            sb.append('}');
        } else if (o instanceof List<?> l) {
            if (l.isEmpty()) {
                sb.append("[]");
                return;
            }
            sb.append('[');
            if (flat(l)) {
                for (int i = 0; i < l.size(); i++) {
                    if (i > 0) sb.append(", ");
                    put(sb, l.get(i), d);
                }
            } else {
                for (int i = 0; i < l.size(); i++) {
                    if (i > 0) sb.append(',');
                    indent(sb, d + 1);
                    put(sb, l.get(i), d + 1);
                }
                indent(sb, d);
            }
            sb.append(']');
        } else {
            str(sb, o.toString());
        }
    }

    private static void num(StringBuilder sb, double v) {
        if (Double.isNaN(v) || Double.isInfinite(v)) {
            sb.append("null");
            return;
        }
        if (v == Math.rint(v) && Math.abs(v) < 1e15) {
            sb.append((long) v);
            return;
        }
        // 7 位有效数字够 float 用，比对时有容差。
        String s = String.format(java.util.Locale.ROOT, "%.7g", v);
        if (s.contains("e") || s.contains("E")) {
            sb.append(s);
            return;
        }
        if (s.indexOf('.') >= 0) {
            int end = s.length();
            while (end > 0 && s.charAt(end - 1) == '0') end--;
            if (end > 0 && s.charAt(end - 1) == '.') end--;
            s = s.substring(0, end);
        }
        sb.append(s);
    }

    private static void str(StringBuilder sb, String s) {
        sb.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"' -> sb.append("\\\"");
                case '\\' -> sb.append("\\\\");
                case '\n' -> sb.append("\\n");
                case '\r' -> sb.append("\\r");
                case '\t' -> sb.append("\\t");
                default -> {
                    if (c < 0x20) sb.append(String.format("\\u%04x", (int) c));
                    else sb.append(c);
                }
            }
        }
        sb.append('"');
    }
}
