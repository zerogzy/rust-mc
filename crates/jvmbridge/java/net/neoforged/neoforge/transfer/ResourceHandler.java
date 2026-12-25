package net.neoforged.neoforge.transfer;

import net.neoforged.neoforge.transfer.resource.Resource;

/** 没有带事务的 insert、extract：引擎不经过处理器存取（compat-bridge-3 design.md D4）。 */
public interface ResourceHandler<T extends Resource> {
    int size();

    T getResource(int index);

    long getAmountAsLong(int index);

    default int getAmountAsInt(int index) {
        return (int) Math.clamp(this.getAmountAsLong(index), Integer.MIN_VALUE, Integer.MAX_VALUE);
    }

    long getCapacityAsLong(int index, T resource);

    default int getCapacityAsInt(int index, T resource) {
        return (int) Math.clamp(this.getCapacityAsLong(index, resource), Integer.MIN_VALUE, Integer.MAX_VALUE);
    }

    boolean isValid(int index, T resource);

    @SuppressWarnings("unchecked")
    static <T extends Resource> Class<ResourceHandler<T>> asClass() {
        return (Class<ResourceHandler<T>>) (Object) ResourceHandler.class;
    }
}
