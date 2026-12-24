package it.unimi.dsi.fastutil.ints;

/** 只有模组用到的几个方法。 */
public interface IntObjectPair<V> {
    int leftInt();

    V right();

    default int firstInt() {
        return this.leftInt();
    }

    default V second() {
        return this.right();
    }

    static <V> IntObjectPair<V> of(int left, V right) {
        return new IntObjectImmutablePair<>(left, right);
    }
}
