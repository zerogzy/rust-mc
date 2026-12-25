package net.minecraft.core;

import java.util.Optional;
import java.util.function.Predicate;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.minecraft.tags.TagKey;
import net.rmc.Extra;
import net.rmc.Tags;

public sealed interface Holder<T> extends net.neoforged.neoforge.common.extensions.IHolderExtension<T> permits Holder.Direct, Holder.Reference {
    T value();

    boolean isBound();

    boolean is(Identifier key);

    boolean is(ResourceKey<T> key);

    boolean is(Predicate<ResourceKey<T>> predicate);

    boolean is(TagKey<T> tag);

    boolean is(Holder<T> holder);

    Optional<ResourceKey<T>> unwrapKey();

    Kind kind();

    default String getRegisteredName() {
        return this.unwrapKey().map(key -> key.identifier().toString()).orElse("[unregistered]");
    }

    static <T> Holder<T> direct(T value) {
        return new Direct<>(value);
    }

    enum Kind {
        REFERENCE,
        DIRECT
    }

    final class Direct<T> implements Holder<T> {
        private final T value;

        private Direct(T value) {
            this.value = value;
        }

        @Override
        public T value() {
            return this.value;
        }

        @Override
        public boolean isBound() {
            return true;
        }

        @Override
        public boolean is(Identifier key) {
            return false;
        }

        @Override
        public boolean is(ResourceKey<T> key) {
            return false;
        }

        @Override
        public boolean is(Predicate<ResourceKey<T>> predicate) {
            return false;
        }

        @Override
        public boolean is(TagKey<T> tag) {
            return false;
        }

        @Override
        public boolean is(Holder<T> holder) {
            return this.value.equals(holder.value());
        }

        @Override
        public Optional<ResourceKey<T>> unwrapKey() {
            return Optional.empty();
        }

        @Override
        public Kind kind() {
            return Kind.DIRECT;
        }

        @Override
        public String toString() {
            return "Direct{" + this.value + "}";
        }
    }

    non-sealed class Reference<T> implements Holder<T> {
        private final ResourceKey<T> key;
        private final T value;

        /** 原版还要一个注册表做主人，这里标签直接问引擎，用不着。 */
        @Extra
        public Reference(ResourceKey<T> key, T value) {
            this.key = key;
            this.value = value;
        }

        public ResourceKey<T> key() {
            return this.key;
        }

        @Override
        public T value() {
            if (this.value == null) {
                throw new IllegalStateException("Trying to access unbound value '" + this.key + "'");
            }
            return this.value;
        }

        @Override
        public boolean isBound() {
            return this.value != null;
        }

        @Override
        public boolean is(Identifier key) {
            return this.key.identifier().equals(key);
        }

        @Override
        public boolean is(ResourceKey<T> key) {
            return this.key == key;
        }

        @Override
        public boolean is(Predicate<ResourceKey<T>> predicate) {
            return predicate.test(this.key);
        }

        @Override
        public boolean is(TagKey<T> tag) {
            return Tags.has(this.key, tag);
        }

        @Override
        public boolean is(Holder<T> holder) {
            return holder.is(this.key);
        }

        @Override
        public Optional<ResourceKey<T>> unwrapKey() {
            return Optional.of(this.key);
        }

        @Override
        public Kind kind() {
            return Kind.REFERENCE;
        }

        @Override
        public String toString() {
            return "Reference{" + this.key + "=" + this.value + "}";
        }
    }
}
