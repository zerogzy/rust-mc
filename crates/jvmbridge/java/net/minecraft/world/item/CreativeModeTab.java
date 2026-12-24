package net.minecraft.world.item;

import java.util.Collection;
import java.util.function.Supplier;
import net.minecraft.network.chat.Component;
import net.minecraft.world.level.ItemLike;
import net.rmc.Extra;

/** 创造模式物品栏的一页：只记标题、图标、列物品的函数，由 rmc.bridge 注册时调。 */
public class CreativeModeTab {
    @Extra
    public final Component displayName;
    @Extra
    public final Supplier<ItemStack> iconGenerator;
    @Extra
    public final DisplayItemsGenerator displayItemsGenerator;

    @Extra
    protected CreativeModeTab(Builder builder) {
        this.displayName = builder.displayName;
        this.iconGenerator = builder.iconGenerator;
        this.displayItemsGenerator = builder.displayItemsGenerator;
    }

    /** NeoForge 加的无参版本，位置由它自己排。 */
    @Extra
    public static Builder builder() {
        return new Builder();
    }

    public Component getDisplayName() {
        return this.displayName;
    }

    public ItemStack getIconItem() {
        return this.iconGenerator.get();
    }

    public static class Builder {
        private Component displayName = Component.empty();
        private Supplier<ItemStack> iconGenerator = () -> ItemStack.EMPTY;
        private DisplayItemsGenerator displayItemsGenerator = (parameters, output) -> {};

        private Builder() {}

        public Builder title(Component displayName) {
            this.displayName = displayName;
            return this;
        }

        public Builder icon(Supplier<ItemStack> iconGenerator) {
            this.iconGenerator = iconGenerator;
            return this;
        }

        public Builder displayItems(DisplayItemsGenerator displayItemsGenerator) {
            this.displayItemsGenerator = displayItemsGenerator;
            return this;
        }

        public CreativeModeTab build() {
            return new CreativeModeTab(this);
        }
    }

    @FunctionalInterface
    public interface DisplayItemsGenerator {
        void accept(ItemDisplayParameters parameters, Output output);
    }

    /** 原版还有实验功能和注册表两项，模组没有用到。 */
    public static final class ItemDisplayParameters {
        private final boolean hasPermissions;

        @Extra
        public ItemDisplayParameters(boolean hasPermissions) {
            this.hasPermissions = hasPermissions;
        }

        public boolean hasPermissions() {
            return this.hasPermissions;
        }
    }

    /** NeoForge 把它放宽成公开。 */
    public interface Output {
        void accept(ItemStack stack, TabVisibility tabVisibility);

        default void accept(ItemStack stack) {
            this.accept(stack, TabVisibility.PARENT_AND_SEARCH_TABS);
        }

        default void accept(ItemLike item, TabVisibility tabVisibility) {
            this.accept(new ItemStack(item), tabVisibility);
        }

        default void accept(ItemLike item) {
            this.accept(new ItemStack(item), TabVisibility.PARENT_AND_SEARCH_TABS);
        }

        default void acceptAll(Collection<ItemStack> stacks, TabVisibility tabVisibility) {
            stacks.forEach(stack -> this.accept(stack, tabVisibility));
        }

        default void acceptAll(Collection<ItemStack> stacks) {
            this.acceptAll(stacks, TabVisibility.PARENT_AND_SEARCH_TABS);
        }
    }

    public enum TabVisibility {
        PARENT_AND_SEARCH_TABS,
        PARENT_TAB_ONLY,
        SEARCH_TAB_ONLY
    }
}
