package com.google.common.base;

import java.util.Objects;

/** Guava 的同名类，只有模组用到的 memoize、ofInstance。 */
public final class Suppliers {
    private Suppliers() {}

    /** 第一次 get 时算一次，之后一直返回那个值；多个线程同时来也只算一次。 */
    public static <T> Supplier<T> memoize(Supplier<T> delegate) {
        Objects.requireNonNull(delegate);
        if (delegate instanceof Memoizing<T>) {
            return delegate;
        }
        return new Memoizing<>(delegate);
    }

    public static <T> Supplier<T> ofInstance(T instance) {
        return () -> instance;
    }

    private static final class Memoizing<T> implements Supplier<T> {
        private Supplier<T> delegate;
        private volatile boolean done;
        private T value;

        Memoizing(Supplier<T> delegate) {
            this.delegate = delegate;
        }

        @Override
        public T get() {
            if (!this.done) {
                synchronized (this) {
                    if (!this.done) {
                        this.value = this.delegate.get();
                        this.done = true;
                        this.delegate = null;
                    }
                }
            }
            return this.value;
        }

        @Override
        public String toString() {
            return "Suppliers.memoize(" + (this.done ? "<supplier that returned " + this.value + ">" : this.delegate) + ")";
        }
    }
}
