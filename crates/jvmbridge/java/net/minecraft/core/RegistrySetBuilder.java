package net.minecraft.core;

import net.minecraft.data.worldgen.BootstrapContext;
import net.minecraft.resources.ResourceKey;
import net.rmc.Extra;

/**
 * 原版的同名类：数据生成时拼数据包注册表用的，游戏里不跑，桥里全是抛异常的桩。
 *
 * <p>带 @Extra 的三样原版 26.3 里没有：26.3 的 add 收的是 net.minecraft.core.registries.SingleRegistryBootstrap，
 * build 收的是 HolderLookup.Provider。模组 jar 里带的注册库是照旧版本编的，引用的是旧名字，
 * 在真的 26.3 上走到这里是 NoClassDefFoundError、NoSuchMethodError；桥里放上只为了类文件链接得上，调到了抛同样的错。
 */
public class RegistrySetBuilder {
    public RegistrySetBuilder() {}

    @Extra
    public <T> RegistrySetBuilder add(ResourceKey<? extends Registry<T>> key, RegistryBootstrap<T> bootstrap) {
        throw new NoSuchMethodError("RegistrySetBuilder.add(ResourceKey, RegistryBootstrap)：原版 26.3 没有这个方法（现在是 SingleRegistryBootstrap）");
    }

    @Extra
    public HolderLookup.Provider build(RegistryAccess context) {
        throw new NoSuchMethodError("RegistrySetBuilder.build(RegistryAccess)：原版 26.3 没有这个方法（现在收 HolderLookup.Provider）");
    }

    /** 原版 26.3 没有这个接口，见类上的说明。 */
    @Extra
    @FunctionalInterface
    public interface RegistryBootstrap<T> {
        void run(BootstrapContext<T> context);
    }
}
