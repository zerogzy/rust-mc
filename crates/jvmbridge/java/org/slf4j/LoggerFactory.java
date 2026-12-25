package org.slf4j;

import net.rmc.Slf4jLogger;

/** SLF4J 的同名类，只有 getLogger。 */
public final class LoggerFactory {
    private LoggerFactory() {}

    public static Logger getLogger(String name) {
        return new Slf4jLogger(name);
    }

    public static Logger getLogger(Class<?> clazz) {
        return new Slf4jLogger(clazz.getName());
    }
}
