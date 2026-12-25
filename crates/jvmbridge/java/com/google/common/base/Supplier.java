package com.google.common.base;

/** Guava 的同名接口：模组的类文件里引用了它，正式环境由原版带的库提供。 */
@FunctionalInterface
public interface Supplier<T> extends java.util.function.Supplier<T> {
    @Override
    T get();
}
