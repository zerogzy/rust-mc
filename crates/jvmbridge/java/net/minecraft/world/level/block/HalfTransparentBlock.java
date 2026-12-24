package net.minecraft.world.level.block;

import net.minecraft.core.Direction;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.minecraft.world.level.block.state.BlockState;
import net.rmc.Extra;
import rmc.bridge.VanillaDef;

public class HalfTransparentBlock extends Block {
    protected HalfTransparentBlock(BlockBehaviour.Properties properties) {
        super(properties);
    }

    @Extra
    public HalfTransparentBlock(VanillaDef d) {
        super(d);
    }

    /** 挨着同一种时中间的面不画。 */
    @Override
    protected boolean skipRendering(BlockState state, BlockState neighborState, Direction direction) {
        return neighborState.is(this) || super.skipRendering(state, neighborState, direction);
    }
}
