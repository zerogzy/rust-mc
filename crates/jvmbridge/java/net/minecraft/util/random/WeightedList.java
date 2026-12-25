package net.minecraft.util.random;

import com.mojang.serialization.Codec;
import com.mojang.serialization.MapCodec;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;
import java.util.Optional;
import net.minecraft.util.RandomSource;

/**
 * 原版的同名类：带权重的一列东西，按权重随机取。
 * 取的结果和原版一样（原版的两种查表只是快慢不同，都是按顺序数权重）；
 * of(E...)、of(E)、map、nonEmptyCodec、streamCodec 没做。
 */
public final class WeightedList<E> {
    private final int totalWeight;
    private final List<Weighted<E>> items;

    private WeightedList(List<? extends Weighted<E>> items) {
        this.items = List.copyOf(items);
        long total = 0;
        for (Weighted<E> item : this.items) {
            total += item.weight();
        }
        if (total > Integer.MAX_VALUE) {
            throw new IllegalArgumentException("Sum of weights must be <= 2147483647");
        }
        this.totalWeight = (int) total;
    }

    public static <E> WeightedList<E> of() {
        return new WeightedList<>(List.of());
    }

    @SafeVarargs
    public static <E> WeightedList<E> of(Weighted<E>... items) {
        return new WeightedList<>(List.of(items));
    }

    public static <E> WeightedList<E> of(List<Weighted<E>> items) {
        return new WeightedList<>(items);
    }

    public static <E> WeightedList.Builder<E> builder() {
        return new WeightedList.Builder<>();
    }

    public boolean isEmpty() {
        return this.totalWeight == 0;
    }

    public Optional<E> getRandom(RandomSource random) {
        if (this.totalWeight == 0) {
            return Optional.empty();
        } else {
            return Optional.of(this.get(random.nextInt(this.totalWeight)));
        }
    }

    public E getRandomOrThrow(RandomSource random) {
        if (this.totalWeight == 0) {
            throw new IllegalStateException("Weighted list has no elements");
        } else {
            return this.get(random.nextInt(this.totalWeight));
        }
    }

    private E get(int selection) {
        for (Weighted<E> entry : this.items) {
            selection -= entry.weight();
            if (selection < 0) {
                return entry.value();
            }
        }
        throw new IllegalStateException(selection + " exceeded total weight");
    }

    public List<Weighted<E>> unwrap() {
        return this.items;
    }

    private static <E> Codec<WeightedList<E>> entryToListCodec(Codec<Weighted<E>> weightedElementCodec) {
        return weightedElementCodec.listOf().xmap(WeightedList::of, WeightedList::unwrap);
    }

    public static <E> Codec<WeightedList<E>> codec(Codec<E> elementCodec) {
        return entryToListCodec(Weighted.codec(elementCodec));
    }

    public static <E> Codec<WeightedList<E>> codec(MapCodec<E> elementCodec) {
        return entryToListCodec(Weighted.codec(elementCodec));
    }

    public boolean contains(E value) {
        for (Weighted<E> item : this.items) {
            if (item.value().equals(value)) {
                return true;
            }
        }
        return false;
    }

    @Override
    public boolean equals(Object obj) {
        if (this == obj) {
            return true;
        } else {
            return !(obj instanceof WeightedList<?> list) ? false : this.totalWeight == list.totalWeight && Objects.equals(this.items, list.items);
        }
    }

    @Override
    public int hashCode() {
        int result = this.totalWeight;
        return 31 * result + this.items.hashCode();
    }

    public static class Builder<E> {
        private final List<Weighted<E>> result = new ArrayList<>();

        public WeightedList.Builder<E> add(E item) {
            return this.add(item, 1);
        }

        public WeightedList.Builder<E> add(E item, int weight) {
            this.result.add(new Weighted<>(item, weight));
            return this;
        }

        public WeightedList.Builder<E> addAll(WeightedList<E> other) {
            this.result.addAll(other.unwrap());
            return this;
        }

        public WeightedList<E> build() {
            return new WeightedList<>(this.result);
        }
    }
}
