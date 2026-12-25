package net.minecraft.network.syncher;

import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.atomic.AtomicInteger;
import net.rmc.Extra;

/**
 * 实体只有一份（compat-bridge-4 design.md D3），不用同步：就是实体上的一张"访问器 → 值"的表。不自动进存档（原版也不）。
 */
public class SynchedEntityData {
    private static final AtomicInteger NEXT_ID = new AtomicInteger();
    private final Map<Integer, Object> values;

    @Extra
    private SynchedEntityData(Map<Integer, Object> values) {
        this.values = values;
    }

    public static <T> EntityDataAccessor<T> defineId(Class<?> clazz, EntityDataSerializer<T> serializer) {
        return new EntityDataAccessor<>(NEXT_ID.getAndIncrement(), serializer);
    }

    @SuppressWarnings("unchecked")
    public <T> T get(EntityDataAccessor<T> accessor) {
        if (!this.values.containsKey(accessor.id())) {
            throw new IllegalStateException("Entity data accessor " + accessor.id() + " was not defined");
        }
        return (T) this.values.get(accessor.id());
    }

    public <T> void set(EntityDataAccessor<T> accessor, T value) {
        this.set(accessor, value, false);
    }

    public <T> void set(EntityDataAccessor<T> accessor, T value, boolean forceDirty) {
        if (!this.values.containsKey(accessor.id())) {
            throw new IllegalStateException("Entity data accessor " + accessor.id() + " was not defined");
        }
        this.values.put(accessor.id(), value);
    }

    public static class Builder {
        private final Map<Integer, Object> values = new HashMap<>();

        @Extra
        public Builder() {}

        public <T> Builder define(EntityDataAccessor<T> accessor, T value) {
            this.values.put(accessor.id(), value);
            return this;
        }

        public SynchedEntityData build() {
            return new SynchedEntityData(this.values);
        }
    }
}
