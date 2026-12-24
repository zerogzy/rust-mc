package net.minecraft.world.level.block;

import net.minecraft.world.item.DyeColor;
import net.minecraft.world.level.block.state.BlockBehaviour;
import net.rmc.Extra;
import net.rmc.ShellTypes;
import rmc.bridge.VanillaDef;

public class StainedGlassPaneBlock extends IronBarsBlock implements BeaconBeamBlock {
    private final DyeColor color;

    public StainedGlassPaneBlock(DyeColor color, BlockBehaviour.Properties properties) {
        super(properties);
        this.color = color;
    }

    @Extra
    public StainedGlassPaneBlock(VanillaDef d) {
        super(d);
        this.color = ShellTypes.color(this.properties.id);
    }

    @Override
    public DyeColor getColor() {
        return this.color;
    }
}
