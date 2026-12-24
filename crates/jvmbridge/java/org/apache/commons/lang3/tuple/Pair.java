package org.apache.commons.lang3.tuple;

import java.util.Map;

/** 只有 ModConfigSpec.Builder.configure 用到的这几样。 */
public abstract class Pair<L, R> implements Map.Entry<L, R> {
    public static <L, R> Pair<L, R> of(L left, R right) {
        return ImmutablePair.of(left, right);
    }

    public abstract L getLeft();

    public abstract R getRight();

    @Override
    public final L getKey() {
        return this.getLeft();
    }

    @Override
    public R getValue() {
        return this.getRight();
    }
}
