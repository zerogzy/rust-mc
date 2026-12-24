package net.minecraft.world.level.block;

import java.util.Optional;
import net.minecraft.core.BlockPos;
import net.minecraft.sounds.SoundEvent;
import net.minecraft.world.entity.LivingEntity;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.item.Items;
import net.minecraft.world.level.LevelAccessor;
import net.minecraft.world.level.block.state.BlockState;
import net.minecraft.world.level.block.state.properties.BlockStateProperties;
import net.minecraft.world.level.block.state.properties.IntegerProperty;
import net.minecraft.world.level.material.FlowingFluid;
import net.minecraft.world.level.material.FluidState;
import net.minecraft.world.level.material.Fluids;
import net.minecraft.world.level.pathfinder.PathComputationType;
import net.rmc.Extra;
import rmc.bridge.VanillaDef;

/** 只当水和岩浆的壳。 */
public class LiquidBlock extends Block implements BucketPickup {
    public static final IntegerProperty LEVEL = BlockStateProperties.LEVEL;

    protected final FlowingFluid fluid;

    @Extra
    public LiquidBlock(VanillaDef d) {
        super(d);
        this.fluid = this.properties.id.identifier().getPath().equals("lava") ? Fluids.LAVA : Fluids.WATER;
    }

    /** 0 是源，1 到 7 越来越浅，8 以上是往下落的。 */
    @Override
    protected FluidState getFluidState(BlockState state) {
        int level = state.getValue(LEVEL);
        if (level == 0) {
            return this.fluid.getSource(false);
        }
        return level < 8 ? this.fluid.getFlowing(8 - level, false) : this.fluid.getFlowing(8, true);
    }

    @Override
    protected RenderShape getRenderShape(BlockState state) {
        return RenderShape.INVISIBLE;
    }

    @Override
    protected boolean propagatesSkylightDown(BlockState state) {
        return false;
    }

    @Override
    protected boolean isPathfindable(BlockState state, PathComputationType type) {
        return this.fluid != Fluids.LAVA;
    }

    @Override
    public ItemStack pickupBlock(LivingEntity user, LevelAccessor level, BlockPos pos, BlockState state) {
        if (state.getValue(LEVEL) != 0) {
            return ItemStack.EMPTY;
        }
        level.setBlock(pos, Blocks.AIR.defaultBlockState(), UPDATE_ALL_IMMEDIATE);
        return new ItemStack(this.fluid == Fluids.LAVA ? Items.LAVA_BUCKET : Items.WATER_BUCKET);
    }

    @Override
    public Optional<SoundEvent> getPickupSound() {
        return this.fluid.getPickupSound();
    }
}
