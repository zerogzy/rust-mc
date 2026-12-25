package com.mojang.datafixers.util;

import com.mojang.datafixers.kinds.App;
import com.mojang.datafixers.kinds.K1;
import java.util.Objects;
import java.util.Optional;
import java.util.function.Consumer;
import java.util.function.Function;
import net.rmc.Extra;

/** DFU 的同名类：两种里的一种。方法照 DFU 10.0.21；Instance（Traversable 那一套）没做。 */
@Extra
public abstract class Either<L, R> implements App<Either.Mu<R>, L> {
    @Extra
    public static final class Mu<R> implements K1 {
        private Mu() {}
    }

    private Either() {}

    public abstract <C, D> Either<C, D> mapBoth(Function<? super L, ? extends C> f1, Function<? super R, ? extends D> f2);

    public abstract <T> T map(Function<? super L, ? extends T> l, Function<? super R, ? extends T> r);

    public abstract Either<L, R> ifLeft(Consumer<? super L> consumer);

    public abstract Either<L, R> ifRight(Consumer<? super R> consumer);

    public abstract Optional<L> left();

    public abstract Optional<R> right();

    public <T> Either<T, R> mapLeft(Function<? super L, ? extends T> l) {
        return this.map(t -> left(l.apply(t)), Either::right);
    }

    public <T> Either<L, T> mapRight(Function<? super R, ? extends T> l) {
        return this.map(Either::left, t -> right(l.apply(t)));
    }

    public static <L, R> Either<L, R> left(L value) {
        return new Left<>(value);
    }

    public static <L, R> Either<L, R> right(R value) {
        return new Right<>(value);
    }

    public L orThrow() {
        return this.map(l -> l, r -> {
            if (r instanceof Throwable t) {
                throw new RuntimeException(t);
            }
            throw new RuntimeException(r.toString());
        });
    }

    public Either<R, L> swap() {
        return this.map(Either::right, Either::left);
    }

    public <L2> Either<L2, R> flatMap(Function<L, Either<L2, R>> function) {
        return this.map(function, Either::right);
    }

    public static <U> U unwrap(Either<? extends U, ? extends U> either) {
        return either.map(Function.identity(), Function.identity());
    }

    private static final class Left<L, R> extends Either<L, R> {
        private final L value;

        Left(L value) {
            this.value = value;
        }

        @Override
        public <C, D> Either<C, D> mapBoth(Function<? super L, ? extends C> f1, Function<? super R, ? extends D> f2) {
            return new Left<>(f1.apply(this.value));
        }

        @Override
        public <T> T map(Function<? super L, ? extends T> l, Function<? super R, ? extends T> r) {
            return l.apply(this.value);
        }

        @Override
        public Either<L, R> ifLeft(Consumer<? super L> consumer) {
            consumer.accept(this.value);
            return this;
        }

        @Override
        public Either<L, R> ifRight(Consumer<? super R> consumer) {
            return this;
        }

        @Override
        public Optional<L> left() {
            return Optional.of(this.value);
        }

        @Override
        public Optional<R> right() {
            return Optional.empty();
        }

        @Override
        public String toString() {
            return "Left[" + this.value + "]";
        }

        @Override
        public boolean equals(Object o) {
            return this == o || o instanceof Left<?, ?> other && Objects.equals(this.value, other.value);
        }

        @Override
        public int hashCode() {
            return Objects.hash(this.value);
        }
    }

    private static final class Right<L, R> extends Either<L, R> {
        private final R value;

        Right(R value) {
            this.value = value;
        }

        @Override
        public <C, D> Either<C, D> mapBoth(Function<? super L, ? extends C> f1, Function<? super R, ? extends D> f2) {
            return new Right<>(f2.apply(this.value));
        }

        @Override
        public <T> T map(Function<? super L, ? extends T> l, Function<? super R, ? extends T> r) {
            return r.apply(this.value);
        }

        @Override
        public Either<L, R> ifLeft(Consumer<? super L> consumer) {
            return this;
        }

        @Override
        public Either<L, R> ifRight(Consumer<? super R> consumer) {
            consumer.accept(this.value);
            return this;
        }

        @Override
        public Optional<L> left() {
            return Optional.empty();
        }

        @Override
        public Optional<R> right() {
            return Optional.of(this.value);
        }

        @Override
        public String toString() {
            return "Right[" + this.value + "]";
        }

        @Override
        public boolean equals(Object o) {
            return this == o || o instanceof Right<?, ?> other && Objects.equals(this.value, other.value);
        }

        @Override
        public int hashCode() {
            return Objects.hash(this.value);
        }
    }
}
