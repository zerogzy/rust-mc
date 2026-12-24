package net.minecraft.world;

import net.minecraft.world.item.ItemStack;

public sealed interface InteractionResult
        permits InteractionResult.Success, InteractionResult.Fail, InteractionResult.Pass, InteractionResult.TryEmptyHandInteraction {
    Success SUCCESS = new Success(SwingSource.PREDICTED, ItemContext.DEFAULT);
    Success SUCCESS_SERVER = new Success(SwingSource.SERVER_ONLY, ItemContext.DEFAULT);
    Success CONSUME = new Success(SwingSource.NONE, ItemContext.DEFAULT);
    Fail FAIL = new Fail();
    Pass PASS = new Pass();
    TryEmptyHandInteraction TRY_WITH_EMPTY_HAND = new TryEmptyHandInteraction();

    default boolean consumesAction() {
        return false;
    }

    enum SwingSource {
        NONE,
        PREDICTED,
        SERVER_ONLY
    }

    record ItemContext(boolean wasItemInteraction, ItemStack heldItemTransformedTo) {
        public static final ItemContext NONE = new ItemContext(false, null);
        public static final ItemContext DEFAULT = new ItemContext(true, null);
    }

    record Success(SwingSource swingSource, ItemContext itemContext) implements InteractionResult {
        @Override
        public boolean consumesAction() {
            return true;
        }

        public boolean shouldSwing() {
            return this.swingSource != SwingSource.NONE;
        }

        public Success heldItemTransformedTo(ItemStack itemStack) {
            return new Success(this.swingSource, new ItemContext(true, itemStack));
        }

        public Success withoutItem() {
            return new Success(this.swingSource, ItemContext.NONE);
        }

        public boolean wasItemInteraction() {
            return this.itemContext.wasItemInteraction;
        }

        public ItemStack heldItemTransformedTo() {
            return this.itemContext.heldItemTransformedTo;
        }
    }

    record Fail() implements InteractionResult {}

    record Pass() implements InteractionResult {}

    record TryEmptyHandInteraction() implements InteractionResult {}
}
