package net.rmc;

import org.apache.logging.log4j.Logger;
import rmc.bridge.Native;

/** 写进引擎日志的 log4j Logger；调试级的不写。 */
public final class GameLogger implements Logger {
    private final String name;

    public GameLogger(String name) {
        this.name = name;
    }

    /** 依次把 {} 换成参数，最后多出来的异常接在后面。 */
    private void log(int level, String message, Object... params) {
        StringBuilder out = new StringBuilder("[").append(this.name).append("] ");
        int at = 0;
        int used = 0;
        for (int hole; used < params.length && (hole = message.indexOf("{}", at)) >= 0; at = hole + 2) {
            out.append(message, at, hole).append(params[used++]);
        }
        out.append(message.substring(at));
        if (used < params.length && params[params.length - 1] instanceof Throwable t) {
            out.append("：").append(t);
        }
        Native.log(level, out.toString());
    }

    @Override
    public void info(String message) {
        this.log(0, message);
    }

    @Override
    public void info(String message, Object... params) {
        this.log(0, message, params);
    }

    @Override
    public void warn(String message) {
        this.log(1, message);
    }

    @Override
    public void warn(String message, Object... params) {
        this.log(1, message, params);
    }

    @Override
    public void error(String message) {
        this.log(2, message);
    }

    @Override
    public void error(String message, Object... params) {
        this.log(2, message, params);
    }

    @Override
    public void error(String message, Throwable throwable) {
        this.log(2, message, throwable);
    }

    @Override
    public void debug(String message) {}

    @Override
    public void debug(String message, Object... params) {}
}
