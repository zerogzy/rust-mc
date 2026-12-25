package net.minecraft.util.valueproviders;

import com.mojang.datafixers.util.Either;
import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import com.mojang.serialization.MapCodec;
import java.util.Map;
import net.minecraft.resources.Identifier;

/**
 * 原版的同名类：IntProvider 的 Codec。json 里要么直接是一个整数，要么是带 "type" 的对象。
 * 桥里只有 minecraft:constant、minecraft:uniform 两种；原版另外六种（biased_to_bottom、very_biased_to_bottom、clamped、
 * weighted_list、clamped_normal、trapezoid）没做，遇到了解码报"Unknown registry key"。codec(min, max)、validateCodec 没做。
 */
public class IntProviders {
    /** 原版是 BuiltInRegistries.INT_PROVIDER_TYPE 这个注册表，桥里就这一张表。 */
    private static final Map<String, MapCodec<? extends IntProvider>> TYPES =
            Map.of("minecraft:constant", ConstantInt.MAP_CODEC, "minecraft:uniform", UniformInt.MAP_CODEC);

    private static final Codec<MapCodec<? extends IntProvider>> TYPE_CODEC = Codec.STRING.<MapCodec<? extends IntProvider>>comapFlatMap(
            name -> {
                Identifier id = Identifier.tryParse(name);
                MapCodec<? extends IntProvider> found = id == null ? null : TYPES.get(id.toString());
                if (found == null) {
                    return DataResult.error(() -> "Unknown registry key in ResourceKey[minecraft:root / minecraft:int_provider_type]: " + name);
                }
                return DataResult.success(found);
            },
            codec -> TYPES.entrySet().stream().filter(e -> e.getValue() == codec).map(Map.Entry::getKey).findFirst().orElseThrow());

    private static final Codec<Either<Integer, IntProvider>> CONSTANT_OR_DISPATCH_CODEC =
            Codec.either(Codec.INT, TYPE_CODEC.<IntProvider>dispatch(IntProvider::codec, t -> t));

    public static final Codec<IntProvider> CODEC = CONSTANT_OR_DISPATCH_CODEC.xmap(
            either -> either.map(ConstantInt::of, f -> f),
            f -> f instanceof ConstantInt constantInt ? Either.left(constantInt.value()) : Either.right(f));
}
