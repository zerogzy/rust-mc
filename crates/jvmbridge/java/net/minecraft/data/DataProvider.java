package net.minecraft.data;

import com.google.gson.JsonElement;
import java.nio.file.Path;
import java.util.concurrent.CompletableFuture;

/** 原版的同名接口：一个数据生成器。数据生成在游戏里不跑，桥不会调 run；saveStable 抛 UnsupportedOperationException。 */
public interface DataProvider {
    CompletableFuture<?> run(CachedOutput cache);

    String getName();

    static CompletableFuture<?> saveStable(CachedOutput cache, JsonElement root, Path path) {
        throw new UnsupportedOperationException("兼容桥不跑数据生成：DataProvider.saveStable");
    }

    @FunctionalInterface
    interface Factory<T extends DataProvider> {
        T create(PackOutput output);
    }
}
