package net.minecraft.world.level.block;

import net.minecraft.world.item.DyeColor;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.rmc.Extra;
import net.rmc.ShellTypes;
import rmc.bridge.VanillaDef;

public class StainedGlassBlock extends TransparentBlock implements BeaconBeamBlock {
    private final DyeColor color;

    public StainedGlassBlock(DyeColor color, BlockBehaviour.Properties properties) {
        super(properties);
        this.color = color;
    }

    @Extra
    public StainedGlassBlock(VanillaDef d) {
        super(d);
        this.color = ShellTypes.color(this.properties.id);
    }

    @Override
    public DyeColor getColor() {
        return this.color;
    }
}
