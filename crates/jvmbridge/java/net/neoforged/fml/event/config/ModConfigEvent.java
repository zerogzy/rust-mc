package net.neoforged.fml.event.config;

import net.neoforged.bus.api.Event;
import net.neoforged.fml.config.ModConfig;
import net.neoforged.fml.event.IModBusEvent;
import net.rmc.Extra;

public abstract class ModConfigEvent extends Event implements IModBusEvent {
    private final ModConfig config;

    @Extra
    protected ModConfigEvent(ModConfig config) {
        this.config = config;
    }

    public ModConfig getConfig() {
        return this.config;
    }

    public static class Loading extends ModConfigEvent {
        @Extra
        public Loading(ModConfig config) {
            super(config);
        }
    }

    /** 引擎不监视文件，从不触发；留着让监听装得上。 */
    public static class Reloading extends ModConfigEvent {
        @Extra
        public Reloading(ModConfig config) {
            super(config);
        }
    }

    /** 引擎不卸载配置，从不触发。 */
    public static class Unloading extends ModConfigEvent {
        @Extra
        public Unloading(ModConfig config) {
            super(config);
        }
    }
}
