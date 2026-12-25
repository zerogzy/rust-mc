package net.minecraft.client.model.geom;

import net.minecraft.resources.Identifier;

/** 模型层的名字，照原版 26.3 的同名类。 */
public record ModelLayerLocation(Identifier model, String layer) {
    @Override
    public String toString() {
        return this.model + "#" + this.layer;
    }
}
