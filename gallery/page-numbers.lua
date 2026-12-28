-- Writes "3 / 12" at the bottom of every page.
function initUi()
  app.registerUi{menu = "Number the pages", callback = "number_pages"}
end

function number_pages()
  local doc = app.getDocumentStructure()
  local open = doc.currentPage
  for i, page in ipairs(doc.pages) do
    app.setCurrentPage(i)
    app.addTexts{texts = {{
      text = i .. " / " .. #doc.pages,
      x = page.pageWidth / 2 - 12, y = page.pageHeight - 30,
      color = 0x6b7280, font = {size = 10},
    }}}
  end
  app.setCurrentPage(open)
end
