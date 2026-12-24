package net.neoforged.neoforge.event.tick;

import java.util.function.BooleanSupplier;
import net.minecraft.world.level.Level;
import net.neoforged.bus.api.Event;

public abstract class LevelTickEvent extends Event {
    private final BooleanSupplier hasTime;
    private final Level target;

    protected LevelTickEvent(BooleanSupplier hasTime, Level target) {
        this.hasTime = hasTime;
        this.target = target;
    }

    public boolean hasTime() {
        return this.hasTime.getAsBoolean();
    }

    public Level getLevel() {
        return this.target;
    }

    public static class Pre extends LevelTickEvent {
        public Pre(BooleanSupplier haveTime, Level target) {
            super(haveTime, target);
        }
    }

    public static class Post extends LevelTickEvent {
        public Post(BooleanSupplier haveTime, Level target) {
            super(haveTime, target);
        }
    }
}
