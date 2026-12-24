package net.neoforged.bus.api;

import java.util.function.Consumer;

public interface IEventBus {
    void register(Object target);

    <T extends Event> void addListener(Consumer<T> consumer);

    <T extends Event> void addListener(Class<T> eventType, Consumer<T> consumer);

    <T extends Event> void addListener(EventPriority priority, Consumer<T> consumer);

    <T extends Event> void addListener(EventPriority priority, Class<T> eventType, Consumer<T> consumer);

    void unregister(Object object);

    <T extends Event> T post(T event);
}
