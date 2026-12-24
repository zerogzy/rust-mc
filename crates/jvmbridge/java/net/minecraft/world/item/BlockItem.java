package net.minecraft.world.item;

import net.minecraft.world.level.block.Block;

public class BlockItem extends Item {
    private final Block block;

    public BlockItem(Block block, Item.Properties properties) {
        super(properties);
        this.block = block;
        synchronized (BY_BLOCK) {
            BY_BLOCK.put(block, this);
        }
    }

    public Block getBlock() {
        return this.block;
    }
}
