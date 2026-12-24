package net.rmc;

import net.neoforged.bus.api.Event;

/** 桥里没有的事件类的父类，子类由 rmc.bridge.Loader 现造（compat-bridge-2 design.md D3）。从不触发。 */
public abstract class AbsentEvent extends Event {
    protected AbsentEvent() {}
}
