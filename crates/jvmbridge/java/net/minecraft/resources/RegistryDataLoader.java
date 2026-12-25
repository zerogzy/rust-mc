package net.minecraft.resources;

import com.mojang.serialization.Codec;
import java.util.List;
import net.minecraft.core.Registry;
import net.rmc.Extra;

/**
 * 原版的同名类：从数据包读注册表的那一套。桥里只有模组的数据生成代码（游戏里不跑）引用的两样，不读任何东西。
 */
public class RegistryDataLoader {
    /**
     * 原版 26.3 没有这个字段（现在叫 WORLD_REGISTRIES）：模组 jar 里带的注册库是照旧版本编的，
     * 在真的 26.3 上取它是 NoSuchFieldError。桥里放一个空表只为了类文件链接得上。
     */
    @Extra
    public static final List<RegistryDataLoader.RegistryData<?>> WORLDGEN_REGISTRIES = List.of();

    /** 原版还有第三个成分 validator，桥里没有。 */
    public record RegistryData<T>(ResourceKey<? extends Registry<T>> key, Codec<T> elementCodec) {
    }
}
