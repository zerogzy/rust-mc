package com.mojang.serialization.codecs;

import com.mojang.serialization.Codec;
import com.mojang.serialization.DataResult;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import net.rmc.Extra;

/** DFU 的同名类：Codec.unboundedMap 的结果，json 对象当映射读，键（字符串）交给 keyCodec 解。顺序照 json 里的。 */
@Extra
public final class UnboundedMapCodec<K, V> implements Codec<Map<K, V>> {
    private final Codec<K> keyCodec;
    private final Codec<V> elementCodec;

    public UnboundedMapCodec(Codec<K> keyCodec, Codec<V> elementCodec) {
        this.keyCodec = keyCodec;
        this.elementCodec = elementCodec;
    }

    public Codec<K> keyCodec() {
        return this.keyCodec;
    }

    public Codec<V> elementCodec() {
        return this.elementCodec;
    }

    @Override
    public DataResult<Map<K, V>> rmcDecode(Object json) {
        return Codec.rmcObject(json).flatMap(map -> {
            Map<K, V> out = new LinkedHashMap<>();
            for (Map.Entry<String, Object> e : map.entrySet()) {
                DataResult<K> key = this.keyCodec.rmcDecode(e.getKey());
                if (key.isError()) {
                    return key.map(k -> Map.of());
                }
                DataResult<V> value = this.elementCodec.rmcDecode(e.getValue());
                if (value.isError()) {
                    return value.map(v -> Map.of());
                }
                out.put(key.getOrThrow(), value.getOrThrow());
            }
            return DataResult.success(Collections.unmodifiableMap(out));
        });
    }

    @Override
    public String toString() {
        return "UnboundedMapCodec[" + this.keyCodec + " -> " + this.elementCodec + "]";
    }
}
