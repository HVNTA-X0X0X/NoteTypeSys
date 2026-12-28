-- Draws a coordinate system with ticks in the middle of the page.
function initUi()
  app.registerUi{menu = "Draw axes", callback = "ask"}
end

local MM = 72 / 25.4

function ask()
  app.openDialog("How far should the axes go?", {[5] = "-5 to 5", [10] = "-10 to 10"}, "draw_axes")
end

function draw_axes(n)
  local doc = app.getDocumentStructure()
  local page = doc.pages[doc.currentPage]
  local cx, cy = page.pageWidth / 2, page.pageHeight / 2
  local unit = (page.pageWidth / 2 - 18 * MM) / n
  local strokes, texts = {}, {}
  local function line(x1, y1, x2, y2, width)
    strokes[#strokes + 1] = {x = {x1, x2}, y = {y1, y2}, tool = "pen", width = width, color = 0x3a4250}
  end
  local reach = (n + 0.6) * unit
  line(cx - reach, cy, cx + reach, cy, 1.2)
  line(cx, cy + reach, cx, cy - reach, 1.2)
  line(cx + reach, cy, cx + reach - 6, cy - 4, 1.2)
  line(cx + reach, cy, cx + reach - 6, cy + 4, 1.2)
  line(cx, cy - reach, cx - 4, cy - reach + 6, 1.2)
  line(cx, cy - reach, cx + 4, cy - reach + 6, 1.2)
  for i = -n, n do
    if i ~= 0 then
      line(cx + i * unit, cy - 3, cx + i * unit, cy + 3, 0.8)
      line(cx - 3, cy + i * unit, cx + 3, cy + i * unit, 0.8)
      local font = {size = 8}
      texts[#texts + 1] = {text = tostring(i), x = cx + i * unit - 4, y = cy + 5, color = 0x3a4250, font = font}
      texts[#texts + 1] = {text = tostring(-i), x = cx + 6, y = cy + i * unit - 5, color = 0x3a4250, font = font}
    end
  end
  app.addStrokes{strokes = strokes}
  app.addTexts{texts = texts}
end
