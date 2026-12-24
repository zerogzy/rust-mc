package net.minecraft.world.level.block.state.properties;

import java.util.List;
import java.util.Optional;
import java.util.stream.Stream;
import net.minecraft.world.level.block.state.StateHolder;
import net.rmc.Extra;

public abstract class Property<T extends Comparable<T>> {
    private final String name;
    private final Class<T> clazz;
    /**
     * 是不是 BlockStateProperties 里的。原版按对象找属性，模组自己建的同名属性在原版方块上问不到；
     * 原版方块的壳按名字找，靠这个标记分开两种。
     */
    @Extra
    public boolean rmcVanilla;

    protected Property(String name, Class<T> clazz) {
        this.name = name;
        this.clazz = clazz;
    }

    public String getName() {
        return this.name;
    }

    public Class<T> getValueClass() {
        return this.clazz;
    }

    public abstract List<T> getPossibleValues();

    public abstract String getName(T value);

    public abstract Optional<T> getValue(String name);

    /** 不在取值里的返回负数。 */
    public abstract int getInternalIndex(T value);

    public Value<T> value(T value) {
        return new Value<>(this, value);
    }

    public Value<T> value(StateHolder<?, ?> stateHolder) {
        return new Value<>(this, stateHolder.getValue(this));
    }

    public Stream<Value<T>> getAllValues() {
        return this.getPossibleValues().stream().map(this::value);
    }

    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof Property<?> that && this.clazz.equals(that.clazz) && this.name.equals(that.name);
    }

    @Override
    public final int hashCode() {
        return this.generateHashCode();
    }

    public int generateHashCode() {
        return 31 * this.clazz.hashCode() + this.name.hashCode();
    }

    @Override
    public String toString() {
        return this.getClass().getSimpleName() + "{name=" + this.name + ", clazz=" + this.clazz + ", values=" + this.getPossibleValues() + "}";
    }

    public record Value<T extends Comparable<T>>(Property<T> property, T value) {
        public Value {
            if (!property.getPossibleValues().contains(value)) {
                throw new IllegalArgumentException("Value " + value + " does not belong to property " + property);
            }
        }

        public String valueName() {
            return this.property.getName(this.value);
        }

        @Override
        public String toString() {
            return this.property.getName() + "=" + this.valueName();
        }
    }
}
