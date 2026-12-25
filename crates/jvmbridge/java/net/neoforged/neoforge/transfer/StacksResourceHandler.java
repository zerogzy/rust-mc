package net.neoforged.neoforge.transfer;

import java.util.Objects;
import net.minecraft.core.NonNullList;
import net.neoforged.neoforge.transfer.resource.Resource;
import net.rmc.Extra;

/** 不存档、没有事务，见 {@link ResourceHandler}。 */
public abstract class StacksResourceHandler<S, T extends Resource> implements ResourceHandler<T> {
    protected final S emptyStack;
    protected NonNullList<S> stacks;

    /** 原版的构造函数还要一个 Codec，桥里没有。 */
    @Extra
    protected StacksResourceHandler(NonNullList<S> stacks, S emptyStack) {
        this.emptyStack = emptyStack;
        this.stacks = this.mutableCopyOf(stacks);
    }

    private NonNullList<S> mutableCopyOf(NonNullList<S> list) {
        NonNullList<S> out = NonNullList.withSize(list.size(), this.emptyStack);
        for (int i = 0; i < list.size(); i++) {
            out.set(i, list.get(i));
        }
        return out;
    }

    protected void setStacks(NonNullList<S> stacks) {
        this.stacks = this.mutableCopyOf(stacks);
    }

    public void set(int index, T resource, int amount) {
        if (amount < 0) {
            throw new IllegalArgumentException("Amount must be non-negative: " + amount);
        }
        if (resource.isEmpty() && amount > 0) {
            throw new IllegalArgumentException("Resource is empty but the amount is positive: " + amount);
        }
        S oldContents = this.stacks.set(index, this.getStackFrom(resource, amount));
        this.onContentsChanged(index, oldContents);
    }

    protected abstract T getResourceFrom(S stack);

    protected abstract int getAmountFrom(S stack);

    protected abstract S getStackFrom(T resource, int amount);

    protected abstract S copyOf(S stack);

    protected boolean matches(S stack, T resource) {
        return this.getResourceFrom(stack).equals(resource);
    }

    @Override
    public boolean isValid(int index, T resource) {
        return true;
    }

    protected abstract int getCapacity(int index, T resource);

    protected void onContentsChanged(int index, S previousContents) {}

    public NonNullList<S> copyToList() {
        return this.mutableCopyOf(this.stacks);
    }

    @Override
    public int size() {
        return this.stacks.size();
    }

    @Override
    public T getResource(int index) {
        return this.getResourceFrom(this.stacks.get(Objects.checkIndex(index, this.size())));
    }

    @Override
    public long getAmountAsLong(int index) {
        return this.getAmountFrom(this.stacks.get(Objects.checkIndex(index, this.size())));
    }

    @Override
    public long getCapacityAsLong(int index, T resource) {
        Objects.checkIndex(index, this.size());
        return resource.isEmpty() || this.isValid(index, resource) ? this.getCapacity(index, resource) : 0;
    }
}
