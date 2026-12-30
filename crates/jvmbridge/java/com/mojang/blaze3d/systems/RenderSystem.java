package com.mojang.blaze3d.systems;

import rmc.bridge.Threads;

/** 只有问线程的两个：画面归引擎画。 */
public class RenderSystem {
    private RenderSystem() {}

    public static boolean isOnRenderThread() {
        return Thread.currentThread() == Threads.client();
    }

    public static void assertOnRenderThread() {
        if (!isOnRenderThread()) {
            throw new IllegalStateException("Rendersystem called from wrong thread");
        }
    }
}
