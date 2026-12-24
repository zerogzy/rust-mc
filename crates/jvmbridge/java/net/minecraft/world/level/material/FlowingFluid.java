package net.minecraft.world.level.material;

import net.minecraft.world.level.block.state.StateDefinition;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.BooleanProperty;
import net.minecraft.world.level.block.state.properties.IntegerProperty;
import net.rmc.Extra;

public abstract class FlowingFluid extends Fluid {
    public static final BooleanProperty FALLING = BlockStateProperties.FALLING;
    public static final IntegerProperty LEVEL = BlockStateProperties.LEVEL_FLOWING;

    @Extra
    protected FlowingFluid(String name) {
        super(name);
    }

    @Override
    protected void createFluidStateDefinition(StateDefinition.Builder<Fluid, FluidState> builder) {
        builder.add(FALLING);
    }

    public abstract Fluid getFlowing();

    public FluidState getFlowing(int amount, boolean falling) {
        return this.getFlowing().defaultFluidState().setValue(LEVEL, amount).setValue(FALLING, falling);
    }

    public abstract Fluid getSource();

    public FluidState getSource(boolean falling) {
        return this.getSource().defaultFluidState().setValue(FALLING, falling);
    }

    @Override
    public float getOwnHeight(FluidState fluidState) {
        return fluidState.getAmount() / 9.0F;
    }
}
