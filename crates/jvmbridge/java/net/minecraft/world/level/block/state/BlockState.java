package net.minecraft.world.level.block.state;

import net.minecraft.world.level.block.Block;
import net.rmc.Extra;

public class BlockState extends BlockBehaviour.BlockStateBase {
    @Extra
    public BlockState(Block owner, StateDefinition<Block, BlockState> definition, int index) {
        super(owner, definition, index);
    }

    @Override
    protected BlockState asState() {
        return this;
    }
}
