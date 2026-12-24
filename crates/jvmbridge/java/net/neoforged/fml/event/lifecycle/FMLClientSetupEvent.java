package net.neoforged.fml.event.lifecycle;

import net.neoforged.fml.ModContainer;
import net.rmc.Extra;

public class FMLClientSetupEvent extends ParallelDispatchEvent {
    @Extra
    public FMLClientSetupEvent(ModContainer container) {
        super(container);
    }
}
