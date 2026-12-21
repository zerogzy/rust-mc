-- 建虚拟机时先跑：装 API、补 Cobalt 有而官方 5.2 没有的东西。
local E, natives = ...
local error, select, type, pairs, setmetatable = error, select, type, pairs, setmetatable
local function chk(a, ...)
    if a == E then error((...), 2) end
    return a, ...
end
local function wrap(f) return function(...) return chk(f(...)) end end
-- 主线程任务（radar、pocketloc）：等 task_complete（TaskCallback）
local yield, pack, unpack = coroutine.yield, table.pack, table.unpack
local function await(id, ...)
    if id == E then error((...), 2) end
    while true do
        local ev = pack(yield("task_complete"))
        if ev[1] == "task_complete" and ev[2] == id then
            if ev[3] then return unpack(ev, 4, ev.n) end
            error(ev[4], 2)
        end
    end
end
local function task(f) return function(...) return await(f(...)) end end
for name, api in pairs(natives) do
    local t = {}
    for k, f in pairs(api.fns) do t[k] = wrap(f) end
    for k, f in pairs(api.tasks or {}) do t[k] = task(f) end
    for _, n in ipairs(api.names) do _G[n] = t end
end

-- Cobalt 和官方 5.2 的差别
local nativeload = load
function load(...)
    local chunk, name, _, env = ...
    if select("#", ...) >= 4 then return nativeload(chunk, name, "t", env) end
    return nativeload(chunk, name, "t")
end
function loadstring(s, name) return load(s, name) end
dofile, loadfile, collectgarbage, print, string.dump = nil, nil, nil, nil, nil

-- gsub 的替换串里 "%x"（x 不是数字也不是 %）：Cobalt 和 5.1 当成字 x，官方 5.2 报错
local gsub, sfind, ssub, concat = string.gsub, string.find, string.sub, table.concat
local function fixrepl(r)
    if not sfind(r, "%", 1, true) then return r end
    local out, i, n = {}, 1, #r
    while i <= n do
        local c = ssub(r, i, i)
        if c == "%" then
            local d = ssub(r, i + 1, i + 1)
            if d == "%" or d:find("^%d$") then
                out[#out + 1] = c .. d
            elseif d == "" then
                out[#out + 1] = "%%"
            else
                out[#out + 1] = d == "%" and "%%" or d
            end
            i = i + 2
        else
            out[#out + 1] = c
            i = i + 1
        end
    end
    return concat(out)
end
function string.gsub(s, p, r, ...)
    if type(r) == "string" then r = fixrepl(r) end
    return gsub(s, p, r, ...)
end
string.pack, string.unpack, string.packsize = wrap(natives_pack.pack), wrap(natives_pack.unpack), wrap(natives_pack.packsize)
natives_pack = nil

local function findenv(f)
    local i = 1
    while true do
        local n, v = debug.getupvalue(f, i)
        if n == "_ENV" then return i, v end
        if n == nil then return nil end
        i = i + 1
    end
end
function getfenv(f)
    if f == nil then f = 1 end
    if type(f) == "number" then
        if f == 0 then return _G end
        local info = debug.getinfo(f + 1, "f")
        if not info then error("bad argument #1 to 'getfenv' (invalid level)", 2) end
        f = info.func
    end
    if type(f) ~= "function" then error("bad argument #1 to 'getfenv' (number expected, got " .. type(f) .. ")", 2) end
    local _, env = findenv(f)
    if env == nil then return _G end
    return env
end
function setfenv(f, t)
    if type(f) == "number" then
        local info = debug.getinfo(f + 1, "f")
        if not info then error("bad argument #1 to 'setfenv' (invalid level)", 2) end
        f = info.func
    end
    local i = findenv(f)
    if i then
        debug.upvaluejoin(f, i, function() return t end, 1)
    end
    return f
end

-- utf8（Lua 5.3）
local char, byte, floor = string.char, string.byte, math.floor
local utf8 = { charpattern = "[\0-\x7F\xC2-\xF4][\x80-\xBF]*" }
local function enc(c)
    if c < 0 or c > 0x7FFFFFFF then error("bad argument (value out of range)", 3) end
    if c < 0x80 then return char(c) end
    if c < 0x800 then return char(0xC0 + floor(c / 0x40), 0x80 + c % 0x40) end
    if c < 0x10000 then return char(0xE0 + floor(c / 0x1000), 0x80 + floor(c / 0x40) % 0x40, 0x80 + c % 0x40) end
    if c < 0x200000 then return char(0xF0 + floor(c / 0x40000), 0x80 + floor(c / 0x1000) % 0x40, 0x80 + floor(c / 0x40) % 0x40, 0x80 + c % 0x40) end
    if c < 0x4000000 then return char(0xF8 + floor(c / 0x1000000), 0x80 + floor(c / 0x40000) % 0x40, 0x80 + floor(c / 0x1000) % 0x40, 0x80 + floor(c / 0x40) % 0x40, 0x80 + c % 0x40) end
    return char(0xFC + floor(c / 0x40000000), 0x80 + floor(c / 0x1000000) % 0x40, 0x80 + floor(c / 0x40000) % 0x40, 0x80 + floor(c / 0x1000) % 0x40, 0x80 + floor(c / 0x40) % 0x40, 0x80 + c % 0x40)
end
function utf8.char(...)
    local n = select("#", ...)
    local out = {}
    for i = 1, n do
        local c = select(i, ...)
        if type(c) ~= "number" then error("bad argument #" .. i .. " to 'char' (number expected, got " .. type(c) .. ")", 2) end
        out[i] = enc(floor(c))
    end
    return table.concat(out)
end
-- 从 i 解一个字；返回码点和下一个位置，坏了返回 nil
local function dec(s, i)
    local c = byte(s, i)
    if not c then return nil end
    if c < 0x80 then return c, i + 1 end
    local n, res
    if c >= 0xFC then n, res = 5, c % 2
    elseif c >= 0xF8 then n, res = 4, c % 4
    elseif c >= 0xF0 then n, res = 3, c % 8
    elseif c >= 0xE0 then n, res = 2, c % 16
    elseif c >= 0xC0 then n, res = 1, c % 32
    else return nil end
    for k = 1, n do
        local cc = byte(s, i + k)
        if not cc or cc < 0x80 or cc >= 0xC0 then return nil end
        res = res * 64 + cc % 64
    end
    local limits = { 0x80, 0x800, 0x10000, 0x200000, 0x4000000 }
    if res < limits[n] then return nil end
    return res, i + n + 1
end
local function posrelat(p, len)
    if p >= 0 then return p end
    if -p > len then return 0 end
    return len + p + 1
end
function utf8.codepoint(s, i, j)
    if type(s) ~= "string" then error("bad argument #1 to 'codepoint' (string expected, got " .. type(s) .. ")", 2) end
    i = posrelat(i or 1, #s)
    j = posrelat(j or i, #s)
    if i < 1 then error("bad argument #2 to 'codepoint' (out of range)", 2) end
    if j > #s then error("bad argument #3 to 'codepoint' (out of range)", 2) end
    local out, n = {}, 0
    local p = i
    while p <= j do
        local c, nx = dec(s, p)
        if not c then error("invalid UTF-8 code", 2) end
        n = n + 1
        out[n] = c
        p = nx
    end
    return unpack(out, 1, n)
end
function utf8.len(s, i, j)
    if type(s) ~= "string" then error("bad argument #1 to 'len' (string expected, got " .. type(s) .. ")", 2) end
    i = posrelat(i or 1, #s)
    j = posrelat(j or -1, #s)
    if i < 1 or i > #s + 1 then error("bad argument #2 to 'len' (initial position out of string)", 2) end
    if j > #s then error("bad argument #3 to 'len' (final position out of string)", 2) end
    local n, p = 0, i
    while p <= j do
        local c, nx = dec(s, p)
        if not c then return nil, p end
        p = nx
        n = n + 1
    end
    return n
end
local function iscont(s, p)
    local c = byte(s, p)
    return c and c >= 0x80 and c < 0xC0
end
function utf8.offset(s, n, i)
    if type(s) ~= "string" then error("bad argument #1 to 'offset' (string expected, got " .. type(s) .. ")", 2) end
    local len = #s
    i = posrelat(i or (n >= 0 and 1 or len + 1), len)
    if i < 1 or i > len + 1 then error("bad argument #3 to 'offset' (position out of range)", 2) end
    local p = i
    if n == 0 then
        while p > 1 and iscont(s, p) do p = p - 1 end
        return p
    end
    if iscont(s, p) then error("initial position is a continuation byte", 2) end
    if n < 0 then
        while n < 0 and p > 1 do
            repeat p = p - 1 until p <= 1 or not iscont(s, p)
            n = n + 1
        end
    else
        n = n - 1
        while n > 0 and p <= len do
            repeat p = p + 1 until not iscont(s, p)
            n = n - 1
        end
    end
    if n == 0 then return p end
    return nil
end
function utf8.codes(s)
    if type(s) ~= "string" then error("bad argument #1 to 'codes' (string expected, got " .. type(s) .. ")", 2) end
    return function(str, i)
        local len = #str
        if i > 0 then
            repeat i = i + 1 until not iscont(str, i)
        else
            i = 1
        end
        if i > len then return nil end
        local c = dec(str, i)
        if not c then error("invalid UTF-8 code", 2) end
        return i, c
    end, s, 0
end
_G.utf8 = utf8
