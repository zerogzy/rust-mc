package net.rmc;

import java.util.function.Consumer;
import net.neoforged.bus.api.Event;
import net.neoforged.bus.api.EventPriority;
import net.neoforged.bus.api.IEventBus;

/** 收下监听，从不触发。DeferredRegister 不走这里，见 rmc.bridge.ModLoading。 */
public final class QuietBus implements IEventBus {
    private static void ignored() {
        Todo.once("事件监听（IEventBus）");
    }

    @Override
    public void register(Object target) {
        ignored();
    }

    @Override
    public <T extends Event> void addListener(Consumer<T> consumer) {
        ignored();
    }

    @Override
    public <T extends Event> void addListener(Class<T> eventType, Consumer<T> consumer) {
        ignored();
    }

    @Override
    public <T extends Event> void addListener(EventPriority priority, Consumer<T> consumer) {
        ignored();
    }

    @Override
    public <T extends Event> void addListener(EventPriority priority, Class<T> eventType, Consumer<T> consumer) {
        ignored();
    }

    @Override
    public void unregister(Object object) {}

    @Override
    public <T extends Event> T post(T event) {
        return event;
    }
}
