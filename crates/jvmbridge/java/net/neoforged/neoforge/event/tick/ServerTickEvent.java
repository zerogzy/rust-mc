package net.neoforged.neoforge.event.tick;

import java.util.function.BooleanSupplier;
import net.minecraft.server.MinecraftServer;
import net.neoforged.bus.api.Event;

public abstract class ServerTickEvent extends Event {
    private final BooleanSupplier hasTime;
    private final MinecraftServer target;

    protected ServerTickEvent(BooleanSupplier hasTime, MinecraftServer target) {
        this.hasTime = hasTime;
        this.target = target;
    }

    public boolean hasTime() {
        return this.hasTime.getAsBoolean();
    }

    public MinecraftServer getServer() {
        return this.target;
    }

    public static class Pre extends ServerTickEvent {
        public Pre(BooleanSupplier haveTime, MinecraftServer target) {
            super(haveTime, target);
        }
    }

    public static class Post extends ServerTickEvent {
        public Post(BooleanSupplier haveTime, MinecraftServer target) {
            super(haveTime, target);
        }
    }
}
