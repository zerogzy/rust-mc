package net.neoforged.fml.event.lifecycle;

import net.neoforged.fml.ModContainer;
import net.rmc.Extra;

public class FMLCommonSetupEvent extends ParallelDispatchEvent {
    @Extra
    public FMLCommonSetupEvent(ModContainer container) {
        super(container);
    }
}
