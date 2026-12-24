package net.minecraft.world.level.material;

import net.minecraft.core.Holder;
import net.minecraft.core.TypedInstance;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.StateHolder;
import net.rmc.Extra;

public final class FluidState extends StateHolder<Fluid, FluidState> implements TypedInstance<Fluid> {
    @Extra
    public FluidState(Fluid owner, StateDefinition<Fluid, FluidState> definition, int index) {
        super(owner, definition, index);
    }

    public Fluid getType() {
        return this.owner;
    }

    public boolean isSource() {
        return this.owner.isSource(this);
    }

    public boolean isSourceOfType(Fluid fluidType) {
        return this.owner == fluidType && this.isSource();
    }

    public boolean isEmpty() {
        return this.owner.isEmpty();
    }

    public int getAmount() {
        return this.owner.getAmount(this);
    }

    public boolean isFull() {
        return this.getAmount() == 8;
    }

    public float getOwnHeight() {
        return this.owner.getOwnHeight(this);
    }

    public BlockState createLegacyBlock() {
        return this.owner.createLegacyBlock(this);
    }

    @Override
    public Holder<Fluid> typeHolder() {
        return this.owner.builtInRegistryHolder();
    }
}
