-- Runs inside the real game (tools/game_test.sh). cases.lua is generated: {name, tiles = {[byte] = name}, text, rows}.
local cases = require("cases")
local MAX_DIFFS = 5
local CELL0 = {x = -1, y = -2} -- grid cell for part "r1 c1"; negative, so that pictures also cross 0,0

local function key(x, y) return x .. "," .. y end
local function set_add(set, x, y, name)
  local k = key(x, y)
  if set.map[k] then error("two tiles at " .. k .. " (" .. set.map[k] .. " and " .. name .. ")", 0) end
  set.map[k] = name
  set.n = set.n + 1
  set.x = math.min(set.x, x)
  set.y = math.min(set.y, y)
end
local function new_set() return {map = {}, n = 0, x = math.huge, y = math.huge} end

local function expected(case)
  local set = new_set()
  for y, row in ipairs(case.rows) do
    for x = 1, #row do
      local tile = case.tiles[row:byte(x)]
      if tile then set_add(set, x - 1, y - 1, tile) end
    end
  end
  return set
end

local function differences(want, got, dx, dy)
  local list, n = {}, 0
  local function diff(...)
    n = n + 1
    if n <= MAX_DIFFS then list[n] = string.format(...) end
  end
  for k, name in pairs(want.map) do
    local x, y = k:match("(.+),(.+)")
    local g = got.map[key(x + dx, y + dy)]
    if g ~= name then diff("(%s) expected %s, got %s", k, name, g or "nothing") end
  end
  for k, name in pairs(got.map) do
    local x, y = k:match("(.+),(.+)")
    if not want.map[key(x - dx, y - dy)] then diff("(%s) expected nothing, got %s", key(x - dx, y - dy), name) end
  end
  return n, list
end

-- Compares up to one common offset, which it returns. x0,y0 = where the picture should start; it is only used to
-- report the fewest differences on failure. All coordinates in messages are picture coordinates.
local function compare(want, got, what, x0, y0)
  if got.n == 0 then error(what .. ": no tiles at all, expected " .. want.n, 0) end
  local dx, dy = got.x - want.x, got.y - want.y
  local n, list = differences(want, got, dx, dy)
  if n == 0 then return dx, dy end
  local n0, list0 = differences(want, got, x0, y0)
  if n0 < n then n, list, dx, dy = n0, list0, x0, y0 end
  error(string.format("%s: %d differences (offset %d,%d; %d tiles, expected %d): %s", what, n, dx, dy, got.n, want.n,
    table.concat(list, "; ")), 0)
end

-- The ground a tile may be placed on: lab tiles, or e.g. water for landfill.
local function ground_for(tile)
  local proto = prototypes.tile[tile]
  if not proto then error("tile " .. tile .. " does not exist in this game", 0) end
  local item = (proto.items_to_place_this or {})[1]
  if not item then error("tile " .. tile .. " has no item, players cannot build it", 0) end
  local place = prototypes.item[item.name].place_as_tile_result
  if place.tile_condition and place.tile_condition[1] then
    local t = place.tile_condition[1]
    return type(t) == "string" and t or t.name
  end
  if place.invert and place.condition.layers.empty_space then return "empty-space" end
end

-- All tiles of one picture have to agree on the ground.
local function common_ground(want)
  local ground, first = nil, nil
  for _, name in pairs(want.map) do
    if name ~= first then
      local g = ground_for(name)
      if first and g ~= ground then error(first .. " and " .. name .. " need a different ground", 0) end
      ground, first = g, name
    end
  end
  return ground
end

local function make_surface(name, x1, y1, x2, y2, ground)
  local s = game.create_surface(name)
  s.generate_with_lab_tiles = true
  s.request_to_generate_chunks({(x1 + x2) / 2, (y1 + y2) / 2}, math.ceil(math.max(x2 - x1, y2 - y1) / 64) + 1)
  s.force_generate_chunk_requests()
  if ground then
    local tiles = {}
    for y = y1, y2 do for x = x1, x2 do tiles[#tiles + 1] = {name = ground, position = {x, y}} end end
    s.set_tiles(tiles, false)
  end
  return s
end

local function build(blueprint, surface, x, y)
  local ghosts = blueprint.build_blueprint{surface = surface, force = "player", position = {x, y}, build_mode = defines.build_mode.normal}
  local tiles = #blueprint.get_blueprint_tiles()
  if #ghosts ~= tiles then error(string.format("building %s placed %d ghosts of %d", blueprint.label or "blueprint", #ghosts, tiles), 0) end
  for _, g in ipairs(ghosts) do if not g.revive() then error("a tile ghost could not be revived", 0) end end
end

local function read_surface(surface, ground)
  local set = new_set()
  for _, t in ipairs(surface.find_tiles_filtered{name = {"lab-dark-1", "lab-dark-2", "lab-white", ground}, invert = true}) do
    set_add(set, t.position.x, t.position.y, t.name)
  end
  return set
end

-- Returns N and the usable parts {blueprint, row, col}; checks labels, snapping and that tiles stay in the frame.
local function read_book(book)
  local inv, parts, seen, size, empty = book.get_inventory(defines.inventory.item_main), {}, {}, nil, 0
  for i = 1, #inv do
    local bp = inv[i]
    if not bp.valid_for_read or not bp.is_blueprint then error("book slot " .. i .. " is not a blueprint", 0) end
    local label = bp.label or "(no label)"
    local r, c = label:match("^r(%d+) c(%d+)$")
    if not r then error("book slot " .. i .. ": label '" .. label .. "' is not like 'r1 c2'", 0) end
    if seen[label] then error("label " .. label .. " is in the book twice", 0) end
    seen[label] = true
    if not bp.is_blueprint_setup() then
      empty = empty + 1 -- a part without tiles loses its snapping in the game
    else
      local snap, rel = bp.blueprint_snap_to_grid, bp.blueprint_position_relative_to_grid
      if not snap or snap.x ~= snap.y or not bp.blueprint_absolute_snapping then error(label .. ": needs an N x N absolute snap-to-grid", 0) end
      if rel and (rel.x ~= 0 or rel.y ~= 0) then error(label .. ": position-relative-to-grid must be 0,0", 0) end
      size = size or snap.x
      if snap.x ~= size then error(label .. ": grid " .. snap.x .. " differs from the first part's " .. size, 0) end
      for _, t in ipairs(bp.get_blueprint_tiles()) do
        local p = t.position
        if p.x < 0 or p.y < 0 or p.x >= size or p.y >= size then error(label .. ": tile " .. key(p.x, p.y) .. " is outside 0.." .. size - 1, 0) end
      end
      parts[#parts + 1] = {blueprint = bp, row = tonumber(r) - 1, col = tonumber(c) - 1}
    end
  end
  if not size then error("the book has no part with tiles", 0) end
  return size, parts, empty
end

local function test(case, index)
  local stack = game.create_inventory(1)[1]
  local result = stack.import_stack(case.text)
  if result ~= 0 then error("import_stack returned " .. result .. (result < 0 and " (imported with errors)" or " (failed)"), 0) end
  local want, stored = expected(case), new_set()
  local w, h, ground = #case.rows[1], #case.rows, common_ground(want)
  local surface, note, bx, by
  if stack.is_blueprint_book then
    local size, parts, empty = read_book(stack)
    bx, by = CELL0.x * size, CELL0.y * size
    surface = make_surface("test-" .. index, bx, by, bx + w + size, by + h + size, ground)
    for _, p in ipairs(parts) do
      for _, t in ipairs(p.blueprint.get_blueprint_tiles()) do
        set_add(stored, p.col * size + t.position.x, p.row * size + t.position.y, t.name)
      end
      -- a different point of the cell every time: absolute snapping has to find the cell from any of them
      build(p.blueprint, surface, bx + (p.col + (p.row * 0.37 + 0.11) % 1) * size, by + (p.row + (p.col * 0.41 + 0.93) % 1) * size)
    end
    note = string.format("book, %d parts of %d x %d%s", #parts, size, size, empty > 0 and " + " .. empty .. " empty" or "")
  elseif stack.is_blueprint then
    if not stack.is_blueprint_setup() then error("the blueprint is empty", 0) end
    for _, t in ipairs(stack.get_blueprint_tiles()) do set_add(stored, t.position.x, t.position.y, t.name) end
    bx, by = 0, 0
    surface = make_surface("test-" .. index, -w - 2, -h - 2, w + 2, h + 2, ground)
    build(stack, surface, 0.5, 0.5)
    note = "blueprint" .. (stack.blueprint_snap_to_grid and " with a grid" or "")
  else
    error("the string is a " .. stack.name .. ", not a blueprint or book", 0)
  end
  local sx, sy = compare(want, stored, "stored tiles", 0, 0)
  local gx, gy = compare(want, read_surface(surface, ground), "built tiles", bx, by)
  gx, gy = gx - bx, gy - by
  if stack.is_blueprint_book and (gx ~= sx or gy ~= sy) then
    error(string.format("the grid moved the picture: stored offset %d,%d, built offset %d,%d", sx, sy, gx, gy), 0)
  end
  game.delete_surface(surface)
  return string.format("%s, %d tiles, stored offset %d,%d, built offset %d,%d", note, want.n, sx, sy, gx, gy)
end

script.on_init(function()
  for i, case in ipairs(cases) do
    local ok, text = pcall(test, case, i)
    log("TEST " .. (ok and "PASS " or "FAIL ") .. case.name .. ": " .. tostring(text))
  end
  log("TEST END")
end)
