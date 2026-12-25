package net.minecraft.core;

import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import java.util.stream.Stream;
import net.minecraft.resources.Identifier;
import net.minecraft.resources.ResourceKey;
import net.rmc.Todo;

public interface Registry<T> extends HolderLookup.RegistryLookup<T> {
    @Override
    ResourceKey<? extends Registry<T>> key();

    /** 按名字读一个登记过的东西：json 里是它的全名。 */
    default Codec<T> byNameCodec() {
        return Codec.STRING.comapFlatMap(name -> {
            Identifier id = Identifier.tryParse(name);
            if (id == null) {
                return DataResult.error(() -> "Not a valid resource location: " + name);
            }
            T value = this.getValue(id);
            return value != null ? DataResult.success(value) : DataResult.error(() -> "Unknown registry key in " + this.key() + ": " + id);
        }, value -> String.valueOf(this.getKey(value)));
    }

    /** 没有登记过的返回 null。 */
    Identifier getKey(T thing);

    T getValue(Identifier key);

    T getValue(ResourceKey<T> key);

    default T getValueOrThrow(ResourceKey<T> key) {
        T value = this.getValue(key);
        if (value == null) {
            throw new IllegalStateException("Missing key in " + this.key() + ": " + key);
        } else {
            return value;
        }
    }

    boolean containsKey(Identifier key);

    boolean containsKey(ResourceKey<T> key);

    /** 桥里的注册表都是按名字现查的，列不出全部内容：写一次警告，返回空。 */
    @Override
    default Stream<Holder.Reference<T>> listElements() {
        Todo.once("列举注册表 " + this.key().identifier() + " 的全部内容");
        return Stream.empty();
    }
}
