package net.neoforged.fml.event.lifecycle;

import net.neoforged.fml.ModContainer;
import net.rmc.Extra;

public class FMLLoadCompleteEvent extends ParallelDispatchEvent {
    @Extra
    public FMLLoadCompleteEvent(ModContainer container) {
        super(container);
    }
}
