package net.rmc;

import java.util.List;
import java.util.Optional;
import net.minecraft.world.level.block.state.properties.Property;

/** 原版方块的壳上的属性：只有名字和取值的名字，按引擎的顺序。 */
public final class NameProperty extends Property<String> {
    private final List<String> values;

    public NameProperty(String name, List<String> values) {
        super(name, String.class);
        this.values = List.copyOf(values);
        this.rmcVanilla = true;
    }

    @Override
    public List<String> getPossibleValues() {
        return this.values;
    }

    @Override
    public String getName(String value) {
        return value;
    }

    @Override
    public Optional<String> getValue(String name) {
        return this.values.contains(name) ? Optional.of(name) : Optional.empty();
    }

    @Override
    public int getInternalIndex(String value) {
        return this.values.indexOf(value);
    }
}
