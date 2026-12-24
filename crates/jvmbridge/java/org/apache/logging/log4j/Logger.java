package org.apache.logging.log4j;

/** 只有模组用到的几个方法，写进引擎的日志。 */
public interface Logger {
    void info(String message);

    void info(String message, Object... params);

    void warn(String message);

    void warn(String message, Object... params);

    void error(String message);

    void error(String message, Object... params);

    void error(String message, Throwable throwable);

    void debug(String message);

    void debug(String message, Object... params);
}
