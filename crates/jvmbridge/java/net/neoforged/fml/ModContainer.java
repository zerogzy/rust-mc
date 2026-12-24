package net.neoforged.fml;

import net.neoforged.bus.api.IEventBus;
import net.rmc.Extra;

/** NeoForge 里是抽象类，桥里每个模组一个，由 rmc.bridge 建。 */
public class ModContainer {
    protected final String modId;
    private final IEventBus bus;

    @Extra
    public ModContainer(String modId, IEventBus bus) {
        this.modId = modId;
        this.bus = bus;
    }

    public final String getModId() {
        return this.modId;
    }

    public final String getNamespace() {
        return this.modId;
    }

    public IEventBus getEventBus() {
        return this.bus;
    }
}
