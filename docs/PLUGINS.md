# Plugins

A plugin adds commands of your own. They appear in Ctrl+K while a notebook is open. **Settings › Plugins** lists them, opens their folder and can add an example. A new plugin stays off until you turn it on.

## Text plugins

One JSON file that says how to change text. It works on the selected text boxes, or on all of the page if none is selected.

```json
{
  "name": "Tidy quotation",
  "description": "Turns text into a quotation.",
  "actions": [
    { "replace": { "from": " - ", "to": " – " } },
    { "wrap_lines": { "prefix": "> ", "suffix": "" } }
  ]
}
```

The actions are `prepend`, `append`, `replace` and `wrap_lines`, and the two plain words `"to_uppercase"` and `"summary"`.

## Lua plugins

A folder with two files:

- `plugin.ini`, with `author`, `description` and `version` under `[about]`, and `mainfile` under `[plugin]`
- the script it names, usually `main.lua`. `require "name"` loads `name.lua` from the same folder

`initUi` registers the commands:

```lua
function initUi()
  app.registerUi{menu = "Say hello", callback = "hello", accelerator = "<Control><Alt>h"}
end

function hello()
  app.addTexts{texts = {{text = "Hello", x = 72, y = 72}}}
end
```

Places and widths are in points (1/72 inch) from the top left corner of the page. Colours are numbers such as `0xff8000`.

## Functions

Names and arguments follow Xournal++, so many of its plugins run unchanged. If one uses a function that is missing here, the command stops and a message names it.

| For | Functions |
| :--- | :--- |
| Dialogs | `openDialog`, `msgbox`, `fileDialogSave`, `fileDialogOpen` |
| Document | `getDocumentStructure`, `getPageLabel`, `setCurrentPage`, `scrollToPage`, `setPageSize`, `changeCurrentPageBackground`, `export` |
| Content | `getStrokes`, `addStrokes`, `addSplines`, `getTexts`, `addTexts`, `getImages`, `addImages` |
| Layers | `setCurrentLayer`, `setLayerVisibility`, `setCurrentLayerName` |
| Selection | `addToSelection`, `clearSelection` |
| Tools and view | `getToolInfo`, `changeToolColor`, `getColorPalette`, `getZoom`, `setZoom`, `getDisplayDpi`, `refreshPage` |
| Actions | `activateAction`, `uiAction`, `changeActionState("grid-snapping", …)` |

## What a plugin cannot do

- Open other files, start programs or use the network. Pictures come from its own folder, and exports go only where you choose.
- Leave a job half done. Changes are kept only if the command ends without an error, and you can undo them.
- Run on. It is stopped after 5 seconds or 256 MB of memory.
