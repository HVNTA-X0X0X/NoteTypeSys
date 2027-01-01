use super::*;

fn plugin(code: &str) -> (tempfile::TempDir, Result<Plugin, String>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("plugin.ini"), "[about]\nauthor=Me\n").unwrap();
    std::fs::write(dir.path().join("main.lua"), code).unwrap();
    std::fs::write(dir.path().join("part.lua"), "return {answer = 42}").unwrap();
    let plugin = Plugin::load(About::read(dir.path()).unwrap());
    (dir, plugin)
}

fn document() -> Host {
    let mut notebook = Notebook::default();
    notebook.pages = vec![Page {
        id: Uuid::new_v4(),
        width_mm: 210.0,
        height_mm: 297.0,
        ..Page::default()
    }];
    Host {
        notebook,
        pen: (RgbaColor::rgb(1, 2, 3), 0.5),
        zoom: 1.0,
        ..Host::default()
    }
}

fn run(code: &str) -> Result<Host, String> {
    let (_dir, plugin) = plugin(code);
    plugin?.call("go", Argument::None, document())
}

#[test]
fn the_example_draws_and_asks() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in EXAMPLE {
        std::fs::write(dir.path().join(name), text).unwrap();
    }
    let about = find(dir.path().parent().unwrap())
        .into_iter()
        .find(|a| a.folder == dir.path())
        .unwrap();
    let plugin = Plugin::load(about).unwrap();
    assert_eq!(plugin.commands.len(), 2);
    let after = plugin.call("ruler", Argument::None, document()).unwrap();
    assert_eq!(after.notebook.pages[0].strokes.len(), 152);
    assert_eq!(after.notebook.pages[0].text_boxes.len(), 16);
    assert!(after.touched.contains(&after.notebook.pages[0].id));
    let after = plugin
        .call("table_size", Argument::None, document())
        .unwrap();
    let [
        Event::Dialog {
            buttons, callback, ..
        },
    ] = &after.events[..]
    else {
        panic!("a dialog");
    };
    assert_eq!(buttons[1], (5, "5 x 5".to_owned()));
    let after = plugin
        .call(callback, Argument::Number(5), document())
        .unwrap();
    assert_eq!(after.notebook.pages[0].strokes.len(), 12);
}

#[test]
fn strokes_come_back_as_they_were_written() {
    let after = run(
        "function go()
            app.addStrokes{strokes={{x={10,20,40},y={10,20,10},pressure={1,3,2},color=0xff8000,fill=80,lineStyle='dash'}}}
            app.addSplines{splines={{coordinates={0,0,10,0,20,10,20,20},width=2,tool='highlighter'}}}
            local s = app.getStrokes('page')
            assert(#s == 2 and s[1].color == 0xff8000 and s[1].fill == 80 and s[1].lineStyle == 'dash')
            assert(math.abs(s[1].x[2] - 20) < 0.01 and math.abs(s[1].pressure[2] - 3) < 0.05)
            assert(s[2].tool == 'highlighter' and s[2].pressure == nil and math.abs(s[2].width - 2) < 0.01)
            app.addToSelection{s[2].ref}
            assert(#app.getStrokes('selection') == 1)
            app.activateAction('delete')
            assert(#app.getStrokes('all') == 1)
        end",
    )
    .unwrap();
    assert_eq!(after.notebook.pages[0].strokes.len(), 1);
}

#[test]
fn pages_and_layers_change() {
    let after = run("function go()
            app.addStrokes{strokes={{x={1,2},y={1,2}}}}
            app.setLayerVisibility(false)
            app.activateAction('layer-new-above-current')
            app.setCurrentLayerName('top')
            app.addTexts{texts={{text='Hi',x=10,y=10}}}
            app.activateAction('duplicate-page')
            app.setPageSize(72, 0, true)
            app.changeCurrentPageBackground('graph')
            local doc = app.getDocumentStructure()
            assert(#doc.pages == 2 and doc.currentPage == 2)
            assert(#doc.pages[1].layers == 3 and doc.pages[1].currentLayer == 3)
            assert(doc.pages[1].layers[3].name == 'top' and not doc.pages[1].layers[2].isVisible)
            assert(app.getPageLabel(3) == nil)
        end")
    .unwrap();
    let pages = &after.notebook.pages;
    assert!((pages[1].width_mm - 235.4).abs() < 0.01);
    assert_eq!(pages[0].width_mm, 210.0);
    assert_ne!(pages[0].id, pages[1].id);
    assert!(pages[0].strokes[0].layer_id.is_some());
}

#[test]
fn plugins_cannot_reach_files_or_run_forever() {
    for forbidden in ["io", "os", "debug", "package", "load", "loadfile", "dofile"] {
        assert!(run(&format!("function go() assert({forbidden} == nil) end")).is_ok());
    }
    let find = "function go() assert(require('part').answer == 42); require('../part') end";
    assert!(run(find).err().unwrap().contains("not found"));
    let picture = "function go() app.addImages{images={{path='/etc/passwd'}}} end";
    assert!(run(picture).err().unwrap().contains("own folder"));
    let endless = "function go() while true do pcall(function() while true do end end) end end";
    assert!(run(endless).err().unwrap().contains("5 seconds"));
    let endless = "function go() while true do coroutine.resume(coroutine.create(function() while true do end end)) end end";
    assert!(run(endless).err().unwrap().contains("5 seconds"));
    assert!(run("function go() local s = 'x' while true do s = s .. s end end").is_err());
    let slow = "function go() local s = ('a'):rep(100000) s:find('.-.-.-.-b') end";
    assert!(run(slow).err().unwrap().contains("too long"));
    let fine = "function go()
        assert((' a b '):match('^%s*(.-)%s*$') == 'a b' and ('a-b'):find('-', 1, true) == 2)
        assert(('a,b'):gsub(',', ';') == 'a;b')
        for w in ('x y'):gmatch('%a+') do assert(#w == 1) end
    end";
    run(fine).unwrap();
    let unknown = run("function go() app.openFile('a') end").err().unwrap();
    assert!(
        unknown.contains("app.openFile is not available"),
        "{unknown}"
    );
}

#[test]
fn exports_go_only_where_the_user_said() {
    let (dir, plugin) = plugin(
        "function go() app.export{outputFile='/tmp/never.pdf', range='1'} end
         function save(path) app.export{outputFile=path} end",
    );
    let plugin = plugin.unwrap();
    let after = plugin.call("go", Argument::None, document()).unwrap();
    assert!(matches!(&after.events[..], [Event::Export { .. }]));
    let chosen = dir.path().join("chosen.svg");
    let path = chosen.to_string_lossy().into_owned();
    plugin
        .call("save", Argument::Path(path), document())
        .unwrap();
    assert!(chosen.exists());
    let opened = dir.path().join("opened.svg");
    std::fs::write(&opened, "mine").unwrap();
    let path = opened.to_string_lossy().into_owned();
    plugin
        .call("save", Argument::Opened(path), document())
        .unwrap();
    assert_eq!(std::fs::read(&opened).unwrap(), b"mine");
}
