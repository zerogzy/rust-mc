package net.neoforged.fml.util.thread;

import java.util.concurrent.ThreadFactory;

public final class SidedThreadGroup extends ThreadGroup implements ThreadFactory {
    SidedThreadGroup(String name) {
        super(name);
    }

    @Override
    public Thread newThread(Runnable runnable) {
        return new Thread(this, runnable);
    }
}
