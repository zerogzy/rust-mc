package net.rmc;

import org.slf4j.Logger;
import rmc.bridge.Native;

/**
 * 写进引擎日志的 SLF4J Logger：info 是 0 级、warn 是 1 级、error 是 2 级；trace、debug 不写（和 GameLogger 一样）。
 */
public final class Slf4jLogger implements Logger {
    private final String name;

    public Slf4jLogger(String name) {
        this.name = name;
    }

    /**
     * 照 SLF4J 的规则拼消息：依次把 {} 换成参数，\{} 是写出来的 {}；参数比 {} 多、最后一个又是异常时，把它接在后面。
     * 数组参数按内容写。不碰引擎，单独拿出来好测。
     */
    public static String format(String message, Object... args) {
        if (message == null) {
            return "null";
        }
        if (args == null) {
            args = new Object[] {null};
        }
        StringBuilder out = new StringBuilder();
        int at = 0;
        int used = 0;
        while (used < args.length) {
            int hole = message.indexOf("{}", at);
            if (hole < 0) {
                break;
            }
            if (hole > 0 && message.charAt(hole - 1) == '\\') {
                // 转义的：去掉反斜杠，原样留下 {}
                out.append(message, at, hole - 1).append("{}");
            } else {
                out.append(message, at, hole).append(text(args[used++]));
            }
            at = hole + 2;
        }
        out.append(message.substring(at));
        if (used < args.length && args[args.length - 1] instanceof Throwable t) {
            out.append("：").append(t);
        }
        return out.toString();
    }

    private static String text(Object o) {
        if (o instanceof Object[] a) {
            return java.util.Arrays.deepToString(a);
        }
        if (o != null && o.getClass().isArray()) {
            // 基本类型的数组
            String s = java.util.Arrays.deepToString(new Object[] {o});
            return s.substring(1, s.length() - 1);
        }
        return String.valueOf(o);
    }

    private void log(int level, String message, Object... args) {
        Native.log(level, "[" + this.name + "] " + format(message, args));
    }

    @Override
    public String getName() {
        return this.name;
    }

    // ---- trace、debug：不写 ----

    @Override
    public boolean isTraceEnabled() {
        return false;
    }

    @Override
    public void trace(String msg) {}

    @Override
    public void trace(String format, Object arg) {}

    @Override
    public void trace(String format, Object arg1, Object arg2) {}

    @Override
    public void trace(String format, Object... arguments) {}

    @Override
    public void trace(String msg, Throwable t) {}

    @Override
    public boolean isDebugEnabled() {
        return false;
    }

    @Override
    public void debug(String msg) {}

    @Override
    public void debug(String format, Object arg) {}

    @Override
    public void debug(String format, Object arg1, Object arg2) {}

    @Override
    public void debug(String format, Object... arguments) {}

    @Override
    public void debug(String msg, Throwable t) {}

    // ---- info ----

    @Override
    public boolean isInfoEnabled() {
        return true;
    }

    @Override
    public void info(String msg) {
        this.log(0, msg);
    }

    @Override
    public void info(String format, Object arg) {
        this.log(0, format, arg);
    }

    @Override
    public void info(String format, Object arg1, Object arg2) {
        this.log(0, format, arg1, arg2);
    }

    @Override
    public void info(String format, Object... arguments) {
        this.log(0, format, arguments);
    }

    @Override
    public void info(String msg, Throwable t) {
        this.log(0, msg, t);
    }

    // ---- warn ----

    @Override
    public boolean isWarnEnabled() {
        return true;
    }

    @Override
    public void warn(String msg) {
        this.log(1, msg);
    }

    @Override
    public void warn(String format, Object arg) {
        this.log(1, format, arg);
    }

    @Override
    public void warn(String format, Object... arguments) {
        this.log(1, format, arguments);
    }

    @Override
    public void warn(String format, Object arg1, Object arg2) {
        this.log(1, format, arg1, arg2);
    }

    @Override
    public void warn(String msg, Throwable t) {
        this.log(1, msg, t);
    }

    // ---- error ----

    @Override
    public boolean isErrorEnabled() {
        return true;
    }

    @Override
    public void error(String msg) {
        this.log(2, msg);
    }

    @Override
    public void error(String format, Object arg) {
        this.log(2, format, arg);
    }

    @Override
    public void error(String format, Object arg1, Object arg2) {
        this.log(2, format, arg1, arg2);
    }

    @Override
    public void error(String format, Object... arguments) {
        this.log(2, format, arguments);
    }

    @Override
    public void error(String msg, Throwable t) {
        this.log(2, msg, t);
    }
}
