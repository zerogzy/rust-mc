package com.mojang.logging.annotations;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;
import net.rmc.Extra;

/**
 * 模组的类文件里引用的注解。26.3 带的日志库（logging 1.7.12）里没有这个类，jar 里带的注册库是照旧版编的；
 * 注解类找不到时 JVM 只是当它没写，所以放一个空的对行为没有影响。
 */
@Extra
@Retention(RetentionPolicy.RUNTIME)
public @interface MethodsReturnNonnullByDefault {
}
