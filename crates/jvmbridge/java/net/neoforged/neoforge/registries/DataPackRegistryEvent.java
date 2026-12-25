package net.neoforged.neoforge.registries;

import com.mojang.serialization.Codec;
import net.minecraft.core.Registry;
import net.minecraft.resources.ResourceKey;
import net.neoforged.bus.api.Event;
import net.neoforged.fml.event.IModBusEvent;

/**
 * NeoForge 26.3 里没有这个类（现在叫 NewDatapackRegistryEvent）：模组 jar 里带的注册库是照旧版本编的，引用的是旧名字，
 * 在真的 NeoForge 26.3 上走到这里是 NoClassDefFoundError。桥里放上只为了类文件链接得上；桥不触发它，
 * dataPackRegistry 调到了抛 UnsupportedOperationException（桥不支持模组自建数据包注册表）。
 */
public class DataPackRegistryEvent extends Event implements IModBusEvent {
    public static final class NewRegistry extends DataPackRegistryEvent {
        public <T> void dataPackRegistry(ResourceKey<Registry<T>> registryKey, Codec<T> codec, Codec<T> networkCodec) {
            throw new UnsupportedOperationException("兼容桥还不支持模组自建数据包注册表：" + registryKey.identifier());
        }
    }
}
