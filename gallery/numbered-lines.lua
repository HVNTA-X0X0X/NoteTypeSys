-- Numbers every fifth line down the left side, as in books for school.
function initUi()
  app.registerUi{menu = "Number the lines", callback = "ask_lines"}
end

function ask_lines()
  app.openDialog("Which paper is it?", {[7] = "7 mm", [8] = "8 mm", [10] = "10 mm"}, "number_lines")
end

function number_lines(mm)
  local doc = app.getDocumentStructure()
  local page = doc.pages[doc.currentPage]
  local step = mm * 72 / 25.4
  local texts, i = {}, 5
  while i * step < page.pageHeight - step do
    texts[#texts + 1] = {text = tostring(i), x = 8, y = i * step - 9, color = 0x9aa3af, font = {size = 8}}
    i = i + 5
  end
  app.addTexts{texts = texts}
end
