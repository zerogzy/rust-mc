package net.neoforged.neoforge.registries;

import net.minecraft.core.Registry;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;

/**
 * NeoForge 的同名事件：模组在这里登记自己建的注册表。桥不触发它（不支持模组自建注册表），
 * 有这个类只为了模组能往模组总线上登记它的监听；register、create 抛 UnsupportedOperationException。
 */
public class NewRegistryEvent extends Event implements IModBusEvent {
    public <T> Registry<T> create(RegistryBuilder<T> builder) {
        return builder.create();
    }

    public <T> void register(Registry<T> registry) {
        throw new UnsupportedOperationException("兼容桥还不支持模组自建注册表：" + registry.key().identifier());
    }
}
