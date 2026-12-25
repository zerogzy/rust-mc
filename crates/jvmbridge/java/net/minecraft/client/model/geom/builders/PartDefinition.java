package net.minecraft.client.model.geom.builders;

import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Map.Entry;
import java.util.Set;
import java.util.function.UnaryOperator;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.geom.PartPose;
import net.rmc.Extra;

/**
 * 照原版 26.3 的同名类。子零件按登记的顺序放（原版是 HashMap，顺序不定）：引擎那边的零件和这边每帧拷回去的姿势
 * 靠同一个顺序对上。
 */
public class PartDefinition {
    private final List<CubeDefinition> cubes;
    private final PartPose partPose;
    private final Map<String, PartDefinition> children = new LinkedHashMap<>();

    PartDefinition(List<CubeDefinition> cubes, PartPose partPose) {
        this.cubes = cubes;
        this.partPose = partPose;
    }

    public PartDefinition addOrReplaceChild(String name, CubeListBuilder cubes, PartPose partPose) {
        PartDefinition child = new PartDefinition(cubes.getCubes(), partPose);
        return this.addOrReplaceChild(name, child);
    }

    public PartDefinition addOrReplaceChild(String name, PartDefinition child) {
        PartDefinition previous = this.children.put(name, child);
        if (previous != null) {
            child.children.putAll(previous.children);
        }
        return child;
    }

    public PartDefinition clearRecursively() {
        for (String name : List.copyOf(this.children.keySet())) {
            this.clearChild(name).clearRecursively();
        }
        return this;
    }

    public PartDefinition clearChild(String name) {
        PartDefinition child = this.children.get(name);
        if (child == null) {
            throw new IllegalArgumentException("No child with name: " + name);
        } else {
            return this.addOrReplaceChild(name, CubeListBuilder.create(), child.partPose);
        }
    }

    /** 只有姿势和子零件的一棵；方块留在定义里，由引擎烘焙。 */
    public ModelPart bake(int texScaleX, int texScaleY) {
        Map<String, ModelPart> bakedChildren = new LinkedHashMap<>();
        this.children.forEach((name, child) -> bakedChildren.put(name, child.bake(texScaleX, texScaleY)));
        ModelPart result = new ModelPart(bakedChildren);
        result.setInitialPose(this.partPose);
        result.loadPose(this.partPose);
        return result;
    }

    public PartDefinition getChild(String name) {
        return this.children.get(name);
    }

    public Set<Entry<String, PartDefinition>> getChildren() {
        return this.children.entrySet();
    }

    public PartDefinition transformed(UnaryOperator<PartPose> function) {
        PartDefinition newPart = new PartDefinition(this.cubes, function.apply(this.partPose));
        newPart.children.putAll(this.children);
        return newPart;
    }

    @Extra
    public List<CubeDefinition> rmcCubes() {
        return this.cubes;
    }

    @Extra
    public PartPose rmcPose() {
        return this.partPose;
    }
}
