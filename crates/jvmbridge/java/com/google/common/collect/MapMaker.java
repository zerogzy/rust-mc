package com.google.common.collect;

import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ConcurrentMap;

/**
 * Guava 的同名类，只有模组用到的几个方法。
 * 没做的：weakKeys、weakValues 只是记下来，造出来的还是普通的 ConcurrentHashMap（键按 equals 比、值不会被回收）。
 * 模组拿它当"按名字只建一个"的缓存，条目不多，不回收只是多占一点内存。
 */
public final class MapMaker {
    private int initialCapacity = 16;

    public MapMaker() {}

    public MapMaker initialCapacity(int initialCapacity) {
        this.initialCapacity = initialCapacity;
        return this;
    }

    public MapMaker concurrencyLevel(int concurrencyLevel) {
        return this;
    }

    public MapMaker weakKeys() {
        return this;
    }

    public MapMaker weakValues() {
        return this;
    }

    public <K, V> ConcurrentMap<K, V> makeMap() {
        return new ConcurrentHashMap<>(this.initialCapacity);
    }
}
