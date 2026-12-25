package net.minecraft.world.entity.ai.goal;

import java.util.function.Predicate;
import net.minecraft.world.entity.Mob;
import net.minecraft.world.entity.PathfinderMob;
import net.minecraft.world.item.ItemStack;
import net.rmc.EngineGoal;
import rmc.bridge.Mobs;

/** 只记参数，跑在引擎里（见 {@link EngineGoal}）。引诱的物品在注册时摊成名单；停下的距离引擎固定是 2.5。 */
public class TemptGoal extends EngineGoal {
    protected final Mob mob;
    protected final double speedModifier;
    private final Predicate<ItemStack> items;
    private final boolean canScare;

    public TemptGoal(PathfinderMob mob, double speedModifier, Predicate<ItemStack> items, boolean canScare) {
        this.mob = mob;
        this.speedModifier = speedModifier;
        this.items = items;
        this.canScare = canScare;
    }

    @net.rmc.Extra
    @Override
    public String rmcKind() {
        return "Tempt";
    }

    @net.rmc.Extra
    @Override
    public double[] rmcNums() {
        return new double[] {this.speedModifier, this.canScare ? 1.0 : 0.0};
    }

    @net.rmc.Extra
    @Override
    public String rmcText() {
        return String.join(",", Mobs.itemNames(this.items));
    }
}
