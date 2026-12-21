-- Unicode terminal helper for CC System Devices.
-- It writes exact placeholder bytes into the normal CC terminal; the client renders their
-- synchronised Minecraft-font glyphs over the same cells.

-- ROM APIs are loaded by bios.lua before CraftOS' normal package search path is
-- guaranteed to be available. Match CC:Tweaked's own APIs and load expect from
-- its stable ROM location instead of the normal package loader.
local expect_arg = dofile("rom/modules/main/cc/expect.lua").expect

local function get_unicode()
    if type(unicode) ~= "table" then
        error("uterm requires a CC System Devices computer", 3)
    end
    return unicode
end

function write(text)
    expect_arg(1, text, "string", "number")
    term.write(get_unicode().encode(tostring(text)))
end

function writeAt(x, y, text)
    expect_arg(1, x, "number")
    expect_arg(2, y, "number")
    expect_arg(3, text, "string", "number")
    term.setCursorPos(x, y)
    write(text)
end

function print(text)
    expect_arg(1, text, "string", "number")
    write(text)
    local _, y = term.getCursorPos()
    term.setCursorPos(1, y + 1)
end

function clear()
    term.clear()
    term.setCursorPos(1, 1)
    get_unicode().reset()
end

function sync()
    get_unicode().sync()
end
