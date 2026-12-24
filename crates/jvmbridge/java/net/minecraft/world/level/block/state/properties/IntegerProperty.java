package net.minecraft.world.level.block.state.properties;

import java.util.List;
import java.util.Optional;
import java.util.stream.IntStream;

public final class IntegerProperty extends Property<Integer> {
    private final List<Integer> values;
    private final int min;
    private final int max;

    private IntegerProperty(String name, int min, int max) {
        super(name, Integer.class);
        if (min < 0) {
            throw new IllegalArgumentException("Min value of " + name + " must be 0 or greater");
        }
        if (max <= min) {
            throw new IllegalArgumentException("Max value of " + name + " must be greater than min (" + min + ")");
        }
        this.min = min;
        this.max = max;
        this.values = IntStream.rangeClosed(min, max).boxed().toList();
    }

    public static IntegerProperty create(String name, int min, int max) {
        return new IntegerProperty(name, min, max);
    }

    @Override
    public List<Integer> getPossibleValues() {
        return this.values;
    }

    @Override
    public Optional<Integer> getValue(String name) {
        try {
            int value = Integer.parseInt(name);
            return value >= this.min && value <= this.max ? Optional.of(value) : Optional.empty();
        } catch (NumberFormatException e) {
            return Optional.empty();
        }
    }

    @Override
    public String getName(Integer value) {
        return value.toString();
    }

    @Override
    public int getInternalIndex(Integer value) {
        return value <= this.max ? value - this.min : -1;
    }

    @Override
    public boolean equals(Object o) {
        return this == o || o instanceof IntegerProperty that && super.equals(o) && this.values.equals(that.values);
    }

    @Override
    public int generateHashCode() {
        return 31 * super.generateHashCode() + this.values.hashCode();
    }
}
