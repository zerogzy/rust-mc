package net.minecraft.world.level.block.state;

import java.util.AbstractList;
import java.util.Collection;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.regex.Pattern;
import net.minecraft.world.level.block.state.properties.Property;
import net.rmc.Extra;
import net.rmc.NameProperty;

/**
 * 一个方块（或流体）的全部状态。
 *
 * <p>编号和 26.3 的 getPossibleStates() 一样：属性按名字排，第一个属性变得最慢，最后一个变得最快。
 * 状态对象用到才建、只建一次；一页 64 个，状态上千的方块只用到几个状态时不占地方。
 */
public class StateDefinition<O, S extends StateHolder<O, S>> {
    private static final Pattern NAME = Pattern.compile("^[a-z0-9_]+$");
    private static final int PAGE_BITS = 6;

    private final O owner;
    private final Property<?>[] keys;
    private final int[] sizes;
    private final int[] strides;
    private final int count;
    private final Maker<O, S> maker;
    private final Object[][] pages;

    /** 照给的顺序建，不排序。原版方块的壳用它，编号就是引擎里的偏移。 */
    @Extra
    public StateDefinition(O owner, List<? extends Property<?>> keys, Maker<O, S> maker) {
        this.owner = owner;
        this.keys = keys.toArray(new Property<?>[0]);
        this.sizes = new int[this.keys.length];
        this.strides = new int[this.keys.length];
        int total = 1;
        for (int i = this.keys.length - 1; i >= 0; i--) {
            this.strides[i] = total;
            this.sizes[i] = this.keys[i].getPossibleValues().size();
            total = Math.multiplyExact(total, this.sizes[i]);
        }
        this.count = total;
        this.maker = maker;
        this.pages = new Object[(total - 1 >> PAGE_BITS) + 1][];
    }

    @Extra
    @SuppressWarnings("unchecked")
    public S state(int index) {
        if (index < 0 || index >= this.count) {
            throw new IndexOutOfBoundsException(this.owner + " has no state " + index);
        }
        Object[] page = this.pages[index >> PAGE_BITS];
        // 状态的字段都是 final，读到半新的页最多是空，不会读到没建好的对象
        Object state = page == null ? null : page[index & (1 << PAGE_BITS) - 1];
        return state != null ? (S) state : this.make(index);
    }

    @SuppressWarnings("unchecked")
    private synchronized S make(int index) {
        int at = index >> PAGE_BITS;
        if (this.pages[at] == null) {
            this.pages[at] = new Object[Math.min(1 << PAGE_BITS, this.count - (at << PAGE_BITS))];
        }
        Object[] page = this.pages[at];
        int slot = index & (1 << PAGE_BITS) - 1;
        if (page[slot] == null) {
            page[slot] = this.maker.make(this.owner, this, index);
        }
        return (S) page[slot];
    }

    /** 原版返回 guava 的 ImmutableList，这里是现查的只读列表。 */
    @Extra
    public List<S> getPossibleStates() {
        return new AbstractList<>() {
            @Override
            public S get(int index) {
                return StateDefinition.this.state(index);
            }

            @Override
            public int size() {
                return StateDefinition.this.count;
            }
        };
    }

    public S any() {
        return this.state(0);
    }

    public O getOwner() {
        return this.owner;
    }

    public Collection<Property<?>> getProperties() {
        return List.of(this.keys);
    }

    public Property<?> getProperty(String name) {
        for (Property<?> key : this.keys) {
            if (key.getName().equals(name)) {
                return key;
            }
        }
        return null;
    }

    public boolean isSingletonState() {
        return this.keys.length == 0;
    }

    /**
     * 属性的位置，没有是 -1。原版只认同一个对象；原版方块的壳手里没有那个对象，
     * 所以只要有一边是壳，就认 BlockStateProperties 里名字和取值都一样的。
     */
    int find(Property<?> property) {
        for (int i = 0; i < this.keys.length; i++) {
            Property<?> key = this.keys[i];
            if (key == property) {
                return i;
            }
            if ((key instanceof NameProperty || property instanceof NameProperty)
                    && key.rmcVanilla && property.rmcVanilla
                    && key.getName().equals(property.getName())
                    && sameValues(key, property)) {
                return i;
            }
        }
        return -1;
    }

    private static <A extends Comparable<A>> boolean sameValues(Property<A> a, Property<?> b) {
        List<A> values = a.getPossibleValues();
        return values.size() == b.getPossibleValues().size()
                && values.stream().allMatch(value -> b.getValue(a.getName(value)).isPresent());
    }

    /** 状态 index 里第 at 个属性的值，换算成调用方手里那个属性的类型。 */
    <T extends Comparable<T>> T valueAt(int index, int at, Property<T> property) {
        int position = index / this.strides[at] % this.sizes[at];
        Property<?> key = this.keys[at];
        return key == property
                ? property.getPossibleValues().get(position)
                : property.getValue(nameAt(key, position)).orElseThrow();
    }

    private static <A extends Comparable<A>> String nameAt(Property<A> key, int position) {
        return key.getName(key.getPossibleValues().get(position));
    }

    /** 把第 at 个属性换成 value 之后的状态，value 不在取值里是 null。 */
    <T extends Comparable<T>> S with(int index, int at, Property<T> property, T value) {
        Property<?> key = this.keys[at];
        int next = key == property ? property.getInternalIndex(value) : positionOf(key, property.getName(value));
        if (next < 0) {
            return null;
        }
        int position = index / this.strides[at] % this.sizes[at];
        return this.state(index + (next - position) * this.strides[at]);
    }

    private static <A extends Comparable<A>> int positionOf(Property<A> key, String name) {
        return key.getValue(name).map(key::getInternalIndex).orElse(-1);
    }

    @Override
    public String toString() {
        return "StateDefinition{block=" + this.owner + ", properties=" + this.getProperties().stream().map(Property::getName).toList() + "}";
    }

    @Extra
    @FunctionalInterface
    public interface Maker<O, S extends StateHolder<O, S>> {
        S make(O owner, StateDefinition<O, S> definition, int index);
    }

    public static class Builder<O, S extends StateHolder<O, S>> {
        private final O owner;
        private final Map<String, Property<?>> properties = new TreeMap<>();

        public Builder(O owner) {
            this.owner = owner;
        }

        public Builder<O, S> add(Property<?>... properties) {
            for (Property<?> property : properties) {
                this.validate(property);
                this.properties.put(property.getName(), property);
            }
            return this;
        }

        private <T extends Comparable<T>> void validate(Property<T> property) {
            String name = property.getName();
            if (!NAME.matcher(name).matches()) {
                throw new IllegalArgumentException(this.owner + " has invalidly named property: " + name);
            }
            if (property.getPossibleValues().size() <= 1) {
                throw new IllegalArgumentException(this.owner + " attempted use property " + name + " with <= 1 possible values");
            }
            for (T value : property.getPossibleValues()) {
                String valueName = property.getName(value);
                if (!NAME.matcher(valueName).matches()) {
                    throw new IllegalArgumentException(this.owner + " has property: " + name + " with invalidly named value: " + valueName);
                }
            }
            if (this.properties.containsKey(name)) {
                throw new IllegalArgumentException(this.owner + " has duplicate property: " + name);
            }
        }

        @Extra
        public StateDefinition<O, S> build(Maker<O, S> maker) {
            return new StateDefinition<>(this.owner, List.copyOf(this.properties.values()), maker);
        }
    }
}
