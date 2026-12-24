package org.apache.logging.log4j;

import net.rmc.GameLogger;

public class LogManager {
    public static Logger getLogger(Class<?> clazz) {
        return new GameLogger(clazz.getName());
    }

    public static Logger getLogger(String name) {
        return new GameLogger(name);
    }
}
