package com.mojang.serialization;

import com.mojang.datafixers.kinds.App;
import com.mojang.datafixers.kinds.K1;
import java.util.Optional;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Supplier;
import java.util.function.UnaryOperator;
import net.rmc.Extra;

/**
 * DFU 的同名接口：解码的结果，要么是值，要么是一句错误。方法名和签名照 DFU 10.0.21。
 * 没做的：部分结果（error 带的那个值丢掉，getPartialOrThrow、resultOrPartial 等同于没有部分结果）、Lifecycle、ap/apply2。
 */
@Extra
public interface DataResult<R> extends App<DataResult.Mu, R> {
    @Extra
    final class Mu implements K1 {
        private Mu() {}
    }

    static <R> DataResult<R> success(R result) {
        return new Success<>(result);
    }

    static <R> DataResult<R> error(Supplier<String> message) {
        return new Error<>(message);
    }

    /** 部分结果不留。 */
    static <R> DataResult<R> error(Supplier<String> message, R partialResult) {
        return new Error<>(message);
    }

    Optional<R> result();

    Optional<Error<R>> error();

    boolean hasResultOrPartial();

    /** 出错时把错误交给 onError，返回空。 */
    Optional<R> resultOrPartial(Consumer<String> onError);

    Optional<R> resultOrPartial();

    <E extends Throwable> R getOrThrow(Function<String, E> exceptionSupplier) throws E;

    <E extends Throwable> R getPartialOrThrow(Function<String, E> exceptionSupplier) throws E;

    default R getOrThrow() {
        return this.getOrThrow(IllegalStateException::new);
    }

    default R getPartialOrThrow() {
        return this.getPartialOrThrow(IllegalStateException::new);
    }

    <T> DataResult<T> map(Function<? super R, ? extends T> function);

    <T> T mapOrElse(Function<? super R, ? extends T> successFunction, Function<? super Error<R>, ? extends T> errorFunction);

    DataResult<R> ifSuccess(Consumer<? super R> ifSuccess);

    DataResult<R> ifError(Consumer<? super Error<R>> ifError);

    DataResult<R> promotePartial(Consumer<String> onError);

    <R2> DataResult<R2> flatMap(Function<? super R, ? extends DataResult<R2>> function);

    DataResult<R> mapError(UnaryOperator<String> function);

    boolean isSuccess();

    default boolean isError() {
        return !this.isSuccess();
    }

    @Extra
    record Success<R>(R value) implements DataResult<R> {
        @Override
        public Optional<R> result() {
            return Optional.of(this.value);
        }

        @Override
        public Optional<Error<R>> error() {
            return Optional.empty();
        }

        @Override
        public boolean hasResultOrPartial() {
            return true;
        }

        @Override
        public Optional<R> resultOrPartial(Consumer<String> onError) {
            return Optional.of(this.value);
        }

        @Override
        public Optional<R> resultOrPartial() {
            return Optional.of(this.value);
        }

        @Override
        public <E extends Throwable> R getOrThrow(Function<String, E> exceptionSupplier) {
            return this.value;
        }

        @Override
        public <E extends Throwable> R getPartialOrThrow(Function<String, E> exceptionSupplier) {
            return this.value;
        }

        @Override
        public <T> DataResult<T> map(Function<? super R, ? extends T> function) {
            return new Success<>(function.apply(this.value));
        }

        @Override
        public <T> T mapOrElse(Function<? super R, ? extends T> successFunction, Function<? super Error<R>, ? extends T> errorFunction) {
            return successFunction.apply(this.value);
        }

        @Override
        public DataResult<R> ifSuccess(Consumer<? super R> ifSuccess) {
            ifSuccess.accept(this.value);
            return this;
        }

        @Override
        public DataResult<R> ifError(Consumer<? super Error<R>> ifError) {
            return this;
        }

        @Override
        public DataResult<R> promotePartial(Consumer<String> onError) {
            return this;
        }

        @Override
        public <R2> DataResult<R2> flatMap(Function<? super R, ? extends DataResult<R2>> function) {
            return function.apply(this.value);
        }

        @Override
        public DataResult<R> mapError(UnaryOperator<String> function) {
            return this;
        }

        @Override
        public boolean isSuccess() {
            return true;
        }

        @Override
        public String toString() {
            return "DataResult.Success[" + this.value + "]";
        }
    }

    @Extra
    record Error<R>(Supplier<String> messageSupplier) implements DataResult<R> {
        public String message() {
            return this.messageSupplier.get();
        }

        @SuppressWarnings("unchecked")
        private <T> Error<T> cast() {
            return (Error<T>) this;
        }

        @Override
        public Optional<R> result() {
            return Optional.empty();
        }

        @Override
        public Optional<Error<R>> error() {
            return Optional.of(this);
        }

        @Override
        public boolean hasResultOrPartial() {
            return false;
        }

        @Override
        public Optional<R> resultOrPartial(Consumer<String> onError) {
            onError.accept(this.message());
            return Optional.empty();
        }

        @Override
        public Optional<R> resultOrPartial() {
            return Optional.empty();
        }

        @Override
        public <E extends Throwable> R getOrThrow(Function<String, E> exceptionSupplier) throws E {
            throw exceptionSupplier.apply(this.message());
        }

        @Override
        public <E extends Throwable> R getPartialOrThrow(Function<String, E> exceptionSupplier) throws E {
            throw exceptionSupplier.apply(this.message());
        }

        @Override
        public <T> DataResult<T> map(Function<? super R, ? extends T> function) {
            return this.cast();
        }

        @Override
        public <T> T mapOrElse(Function<? super R, ? extends T> successFunction, Function<? super Error<R>, ? extends T> errorFunction) {
            return errorFunction.apply(this);
        }

        @Override
        public DataResult<R> ifSuccess(Consumer<? super R> ifSuccess) {
            return this;
        }

        @Override
        public DataResult<R> ifError(Consumer<? super Error<R>> ifError) {
            ifError.accept(this);
            return this;
        }

        @Override
        public DataResult<R> promotePartial(Consumer<String> onError) {
            onError.accept(this.message());
            return this;
        }

        @Override
        public <R2> DataResult<R2> flatMap(Function<? super R, ? extends DataResult<R2>> function) {
            return this.cast();
        }

        @Override
        public DataResult<R> mapError(UnaryOperator<String> function) {
            return new Error<>(() -> function.apply(this.message()));
        }

        @Override
        public boolean isSuccess() {
            return false;
        }

        @Override
        public String toString() {
            return "DataResult.Error['" + this.message() + "']";
        }
    }
}
