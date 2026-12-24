package it.unimi.dsi.fastutil.ints;

import java.util.Objects;

public class IntObjectImmutablePair<V> implements IntObjectPair<V> {
    protected final int left;
    protected final V right;

    public IntObjectImmutablePair(int left, V right) {
        this.left = left;
        this.right = right;
    }

    public static <V> IntObjectImmutablePair<V> of(int left, V right) {
        return new IntObjectImmutablePair<>(left, right);
    }

    @Override
    public int leftInt() {
        return this.left;
    }

    @Override
    public V right() {
        return this.right;
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof IntObjectPair<?> p && this.left == p.leftInt() && Objects.equals(this.right, p.right());
    }

    @Override
    public int hashCode() {
        return this.left * 19 + Objects.hashCode(this.right);
    }

    @Override
    public String toString() {
        return "<" + this.left + "," + this.right + ">";
    }
}
