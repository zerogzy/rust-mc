package com.mojang.logging;

import net.rmc.Extra;
import net.rmc.Slf4jLogger;
import org.slf4j.Logger;

/** Mojang 日志库的同名类（不在原版 jar 里，是它带的库），只有 getLogger：名字取调用它的那个类。 */
@Extra
public class LogUtils {
    private static final StackWalker WALKER = StackWalker.getInstance(StackWalker.Option.RETAIN_CLASS_REFERENCE);

    public static Logger getLogger() {
        return new Slf4jLogger(WALKER.getCallerClass().getName());
    }
}
