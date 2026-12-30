package net.minecraft.util.thread;

/** 任务里再交的任务排到队尾，不当场执行。照 26.3 的同名类。 */
public abstract class ReentrantBlockableEventLoop<R extends Runnable> extends BlockableEventLoop<R> {
    private int reentrantCount;

    public ReentrantBlockableEventLoop(String name, boolean propagatesCrashes) {
        super(name, propagatesCrashes);
    }

    @Override
    protected boolean scheduleExecutables() {
        return this.runningTask() || super.scheduleExecutables();
    }

    protected boolean runningTask() {
        return this.reentrantCount != 0;
    }

    @Override
    protected void doRunTask(R task) {
        this.reentrantCount++;
        try {
            super.doRunTask(task);
        } finally {
            this.reentrantCount--;
        }
    }
}
