package net.minecraft.world.level.block.state;

import java.util.Collection;
import java.util.List;
import java.util.Optional;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import net.minecraft.world.level.block.state.properties.Property;
import net.rmc.Extra;

/** 一个状态只记它在表里的位置，属性的值由位置算出来。 */
public abstract class StateHolder<O, S> {
    protected final O owner;
    private final StateDefinition<O, ?> definition;
    /** 在 getPossibleStates() 里的位置。 */
    @Extra
    public final int index;

    @Extra
    protected StateHolder(O owner, StateDefinition<O, ?> definition, int index) {
        this.owner = owner;
        this.definition = definition;
        this.index = index;
    }

    public Collection<Property<?>> getProperties() {
        return this.definition.getProperties();
    }

    public boolean hasProperty(Property<?> property) {
        return this.definition.find(property) >= 0;
    }

    public <T extends Comparable<T>> T getValue(Property<T> property) {
        int at = this.definition.find(property);
        if (at < 0) {
            throw new IllegalArgumentException("Cannot get property " + property + " as it does not exist in " + this.owner);
        }
        return this.definition.valueAt(this.index, at, property);
    }

    public <T extends Comparable<T>> Optional<T> getOptionalValue(Property<T> property) {
        return Optional.ofNullable(this.getValueOrElse(property, null));
    }

    public <T extends Comparable<T>> T getValueOrElse(Property<T> property, T defaultValue) {
        int at = this.definition.find(property);
        return at < 0 ? defaultValue : this.definition.valueAt(this.index, at, property);
    }

    public <T extends Comparable<T>, V extends T> S setValue(Property<T> property, V value) {
        int at = this.definition.find(property);
        if (at < 0) {
            throw new IllegalArgumentException("Cannot set property " + property + " as it does not exist in " + this.owner);
        }
        return this.with(at, property, value);
    }

    /** 没有这个属性时原样返回。 */
    @SuppressWarnings("unchecked")
    public <T extends Comparable<T>, V extends T> S trySetValue(Property<T> property, V value) {
        int at = this.definition.find(property);
        return at < 0 ? (S) this : this.with(at, property, value);
    }

    @SuppressWarnings("unchecked")
    private <T extends Comparable<T>> S with(int at, Property<T> property, T value) {
        Object next = this.definition.with(this.index, at, property, value);
        if (next == null) {
            throw new IllegalArgumentException(
                    "Cannot set property " + property + " to " + value + " on " + this.owner + ", it is not an allowed value");
        }
        return (S) next;
    }

    /** 换成取值里的下一个，最后一个之后回到第一个。 */
    public <T extends Comparable<T>> S cycle(Property<T> property) {
        List<T> values = property.getPossibleValues();
        int next = values.indexOf(this.getValue(property)) + 1;
        return this.setValue(property, values.get(next == values.size() ? 0 : next));
    }

    public boolean isSingletonState() {
        return this.definition.isSingletonState();
    }

    public Stream<Property.Value<?>> getValues() {
        return this.getProperties().stream().map(property -> property.value(this));
    }

    @Override
    public final boolean equals(Object obj) {
        return super.equals(obj);
    }

    @Override
    public int hashCode() {
        return super.hashCode();
    }

    @Override
    public String toString() {
        return this.isSingletonState()
                ? this.owner.toString()
                : this.owner + this.getValues().map(Property.Value::toString).collect(Collectors.joining(",", "[", "]"));
    }
}
