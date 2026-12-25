-- Every plugin has a function initUi, which registers its commands.
-- They appear in the command palette (Ctrl+K) while a notebook is open.
function initUi()
  app.registerUi{menu = "Draw a ruler", callback = "ruler", accelerator = "<Control><Alt>r"}
  app.registerUi{menu = "Draw a table", callback = "table_size"}
end

-- Coordinates are points: 72 to an inch, counted from the page's top left corner.
local MM = 72 / 25.4

local function line(x1, y1, x2, y2)
  return {x = {x1, x2}, y = {y1, y2}, tool = "pen", width = 0.8, color = 0x5b6470}
end

function ruler()
  local left, top, length = 20 * MM, 20 * MM, 150
  local strokes, texts = {line(left, top, left + length * MM, top)}, {}
  for mm = 0, length do
    local tick = mm % 10 == 0 and 5 or mm % 5 == 0 and 3.5 or 2
    local x = left + mm * MM
    strokes[#strokes + 1] = line(x, top, x, top + tick * MM)
    if mm % 10 == 0 then
      texts[#texts + 1] = {text = tostring(mm // 10), x = x - 2, y = top + 5.5 * MM,
                           color = 0x5b6470, font = {size = 8}}
    end
  end
  app.addStrokes{strokes = strokes}
  app.addTexts{texts = texts}
end

function table_size()
  app.openDialog("How large should the table be?", {[3] = "3 x 3", [5] = "5 x 5", [8] = "8 x 8"}, "draw_table")
end

function draw_table(cells)
  local doc = app.getDocumentStructure()
  local page = doc.pages[doc.currentPage]
  local left, top = 20 * MM, 40 * MM
  local width, row = page.pageWidth - 2 * left, 10 * MM
  local strokes = {}
  for i = 0, cells do
    strokes[#strokes + 1] = line(left, top + i * row, left + width, top + i * row)
    strokes[#strokes + 1] = line(left + i * width / cells, top, left + i * width / cells, top + cells * row)
  end
  app.addStrokes{strokes = strokes}
end
