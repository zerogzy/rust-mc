package net.minecraft.world.entity.ai.goal;

import java.util.ArrayList;
import java.util.List;
import net.rmc.Extra;

/** 只是一张清单：选哪条跑由引擎的行为选择器做（compat-bridge-4 design.md D4）。 */
public class GoalSelector {
    /** 一条登记：优先级和 Goal。 */
    @Extra
    public record Entry(int priority, Goal goal) {}

    private final List<Entry> entries = new ArrayList<>();

    public void addGoal(int priority, Goal goal) {
        this.entries.add(new Entry(priority, goal));
    }

    public void removeGoal(Goal goal) {
        this.entries.removeIf(e -> e.goal() == goal);
    }

    public void removeAllGoals(java.util.function.Predicate<Goal> predicate) {
        this.entries.removeIf(e -> predicate.test(e.goal()));
    }

    @Extra
    public List<Entry> rmcEntries() {
        return this.entries;
    }
}
