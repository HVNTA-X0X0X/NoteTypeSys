//! Plugins written in Lua.
//!
//! A plugin is a folder with a `plugin.ini` and a Lua file. Its `initUi` registers commands with
//! `app.registerUi`; a command reads and changes the open document through the `app` table. The
//! function names and units (points, 1/72 inch) are those of Xournal++, so many of its plugins run
//! unchanged.
//!
//! Plugins get no files, processes or network: only the document, dialogs, and exports to a place the
//! user picks. A command works on a copy of the document, which the app takes over in one undoable
//! step when the command returns without an error.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use mlua::{Error, Function, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};
use uuid::Uuid;

use super::pdf_io::ExportLayers;
use super::smoothing_core::compute_sample_radius_mm;
use super::xopp::{self, MM_TO_PT, PT_TO_MM};
use crate::cli::ExportJob;
use crate::model::archive::NotebookAssets;
use crate::model::document::{DeletedPage, Notebook, Page};
use crate::model::ink::{DashStyle, PageImage, PenTool, RgbaColor, TextBox};

const TIME_LIMIT: Duration = Duration::from_secs(5);
const MEMORY_LIMIT: usize = 256 << 20;

/// What a command asks the app to do once it has returned.
pub enum Event {
    Dialog {
        message: String,
        /// The value handed to the callback, and the button's label.
        buttons: Vec<(i64, String)>,
        callback: String,
        error: bool,
    },
    SaveDialog {
        callback: String,
        name: String,
    },
    OpenDialog {
        callback: String,
        kinds: Vec<String>,
    },
    /// An export to a place the user has not picked yet.
    Export {
        job: Box<ExportJob>,
        notebook: Box<Notebook>,
    },
    ToolColor {
        highlighter: Option<bool>,
        color: RgbaColor,
    },
    SnapToGrid(bool),
    Zoom(f32),
    ScrollTo(usize),
    Undo,
    Redo,
}

/// The document a command works on.
pub struct Host {
    pub notebook: Notebook,
    pub assets: NotebookAssets,
    pub page: usize,
    /// Selected strokes, text boxes and pictures.
    pub selection: Vec<Uuid>,
    pub pen: (RgbaColor, f32),
    pub highlighter: (RgbaColor, f32),
    pub highlighting: bool,
    pub palette: Vec<RgbaColor>,
    pub zoom: f32,
    /// Pages to snapshot for undo before the changes are taken over.
    pub touched: HashSet<Uuid>,
    pub changed: bool,
    pub events: Vec<Event>,
    /// Files the user picked: the only ones an export may write without asking.
    pub picked: HashSet<PathBuf>,
    pub commands: Vec<Command>,
}

impl Default for Host {
    fn default() -> Self {
        let black = RgbaColor::rgb(0, 0, 0);
        Self {
            notebook: Notebook::default(),
            assets: NotebookAssets::default(),
            page: 0,
            selection: Vec::new(),
            pen: (black, 0.5),
            highlighter: (RgbaColor::rgb(255, 220, 0), 5.0),
            highlighting: false,
            palette: Vec::new(),
            zoom: 1.0,
            touched: HashSet::new(),
            changed: false,
            events: Vec::new(),
            picked: HashSet::new(),
            commands: Vec::new(),
        }
    }
}

impl Host {
    /// The page being changed.
    fn page_mut(&mut self) -> &mut Page {
        self.page = self.page.min(self.notebook.pages.len().saturating_sub(1));
        self.changed = true;
        let page = &mut self.notebook.pages[self.page];
        self.touched.insert(page.id);
        page
    }

    /// 1 is the paper's own layer, the notebook's named layers follow.
    fn layer(&self) -> usize {
        let active = self.notebook.active_layer_id;
        (self.notebook.layers.iter())
            .position(|l| Some(l.id) == active)
            .map_or(1, |i| i + 2)
    }

    fn set_layer(&mut self, number: usize) {
        self.notebook.active_layer_id = number
            .checked_sub(2)
            .and_then(|i| self.notebook.layers.get(i))
            .map(|l| l.id);
        self.changed = true;
    }

    fn add_layer(&mut self) {
        let at = self.layer() - 1;
        let id = crate::model::layers::create_layer(&mut self.notebook, "", true);
        let name = format!("Layer {}", self.notebook.layers.len() + 1);
        if let Some(from) = self.notebook.layers.iter().position(|l| l.id == id) {
            let mut layer = self.notebook.layers.remove(from);
            layer.name = name;
            self.notebook.layers.insert(at.min(from), layer);
        }
        self.changed = true;
    }

    /// Things on the paper itself cannot be hidden or named, so this page's move to a real layer.
    fn make_layer_real(&mut self) {
        if self.notebook.active_layer_id.is_none() {
            self.add_layer();
            let id = self.notebook.active_layer_id;
            let page = self.page_mut();
            let strokes = page.strokes.iter_mut().map(|s| &mut s.layer_id);
            let shapes = page.shapes.iter_mut().map(|s| &mut s.layer_id);
            let texts = page.text_boxes.iter_mut().map(|s| &mut s.layer_id);
            let images = page.images.iter_mut().map(|s| &mut s.layer_id);
            for layer in strokes.chain(shapes).chain(texts).chain(images) {
                if layer.is_none() {
                    *layer = id;
                }
            }
        }
    }

    fn insert_page(&mut self, at: usize, page: Page) {
        self.notebook
            .remap_destinations(|n| Some(n + usize::from(n >= at)));
        self.notebook.pages.insert(at, page);
        self.page = at;
        self.selection.clear();
        self.changed = true;
    }

    fn delete_page(&mut self) {
        if self.notebook.pages.len() < 2 {
            return;
        }
        let index = self.page;
        let ids: Vec<Uuid> = self.notebook.pages.iter().map(|p| p.id).collect();
        let page = self.notebook.pages.remove(index);
        let link_targets = (page.pdf_links.iter())
            .map(|link| link.target_page_index.and_then(|i| ids.get(i).copied()))
            .collect();
        self.notebook.deleted_pages.push(DeletedPage {
            index,
            page,
            link_targets,
        });
        self.notebook
            .remap_destinations(|n| (n != index).then(|| n - usize::from(n > index)));
        self.page = index.min(self.notebook.pages.len() - 1);
        self.selection.clear();
        self.changed = true;
    }

    fn delete_selection(&mut self) {
        let chosen: HashSet<Uuid> = self.selection.drain(..).collect();
        if !chosen.is_empty() {
            let page = self.page_mut();
            page.strokes.retain(|s| !chosen.contains(&s.id));
            page.shapes.retain(|s| !chosen.contains(&s.id));
            page.text_boxes.retain(|t| !chosen.contains(&t.id));
            page.images.retain(|i| !chosen.contains(&i.id));
        }
    }

    fn activate(&mut self, action: &str) -> mlua::Result<()> {
        let last = self.notebook.pages.len().saturating_sub(1);
        match action {
            "goto-first" => self.page = 0,
            "goto-previous" => self.page = self.page.saturating_sub(1),
            "goto-next" => self.page = (self.page + 1).min(last),
            "goto-last" => self.page = last,
            "new-page-before" | "new-page-after" | "new-page-at-end" => {
                let model = &self.notebook.pages[self.page];
                let mut page = Page {
                    width_mm: model.width_mm,
                    height_mm: model.height_mm,
                    template: model.template,
                    theme: model.theme,
                    ..Page::default()
                };
                page.id = Uuid::new_v4();
                let at = match action {
                    "new-page-before" => self.page,
                    "new-page-after" => self.page + 1,
                    _ => last + 1,
                };
                self.insert_page(at, page);
            }
            "duplicate-page" => {
                let mut page = self.notebook.pages[self.page].clone();
                page.id = Uuid::new_v4();
                self.insert_page(self.page + 1, page);
            }
            "delete-page" => self.delete_page(),
            "delete" => self.delete_selection(),
            "layer-new-above-current" => self.add_layer(),
            "layer-goto-top" => self.set_layer(self.notebook.layers.len() + 1),
            "layer-goto-next" => {
                self.set_layer((self.layer() + 1).min(self.notebook.layers.len() + 1));
            }
            "layer-goto-previous" => self.set_layer((self.layer() - 1).max(1)),
            "layer-delete" => {
                if let Some(id) = self.notebook.active_layer_id {
                    self.touched
                        .extend(self.notebook.pages.iter().map(|p| p.id));
                    for page in &mut self.notebook.pages {
                        crate::model::layers::retain_layers(page, |layer| layer != Some(id));
                    }
                    self.notebook.layers.retain(|l| l.id != id);
                    self.set_layer(1);
                }
            }
            "undo" => self.events.push(Event::Undo),
            "redo" => self.events.push(Event::Redo),
            other => {
                return Err(Error::runtime(format!(
                    "NoteTypeSys has no action \"{other}\""
                )));
            }
        }
        Ok(())
    }

    /// Runs `see` on the pages and layers that `kind` names.
    fn each<T>(
        &self,
        kind: &str,
        items: impl Fn(&Page) -> &[T],
        about: impl Fn(&T) -> (Uuid, Option<Uuid>),
        mut see: impl FnMut(&T, usize, usize) -> mlua::Result<()>,
    ) -> mlua::Result<()> {
        if !matches!(kind, "selection" | "layer" | "page" | "all") {
            return Err(Error::runtime(
                "Expected \"selection\", \"layer\", \"page\" or \"all\"",
            ));
        }
        for (index, page) in self.notebook.pages.iter().enumerate() {
            if kind != "all" && index != self.page {
                continue;
            }
            for item in items(page) {
                let (id, layer) = about(item);
                let wanted = match kind {
                    "selection" => self.selection.contains(&id),
                    "layer" => layer == self.notebook.active_layer_id,
                    _ => true,
                };
                if wanted {
                    let number = (self.notebook.layers.iter())
                        .position(|l| Some(l.id) == layer)
                        .map_or(1, |i| i + 2);
                    see(item, index + 1, number)?;
                }
            }
        }
        Ok(())
    }
}

/// Something a plugin put in the menus.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Command {
    pub label: String,
    pub callback: String,
    pub mode: Option<i64>,
    /// As written by the plugin, like `<Control><Shift>l`.
    pub accelerator: Option<String>,
}

/// What `plugin.ini` says.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct About {
    pub name: String,
    pub author: String,
    pub description: String,
    pub version: String,
    pub folder: PathBuf,
    main: String,
}

impl About {
    pub fn read(folder: &Path) -> Option<Self> {
        let ini = std::fs::read_to_string(folder.join("plugin.ini")).ok()?;
        let mut about = Self {
            name: folder.file_name()?.to_string_lossy().into_owned(),
            folder: folder.to_path_buf(),
            main: "main.lua".into(),
            ..Self::default()
        };
        for line in ini.lines().map(str::trim) {
            let Some((key, value)) = line.split_once('=').filter(|_| !line.starts_with('#')) else {
                continue;
            };
            let value = value.trim().to_owned();
            match key.trim() {
                "author" => about.author = value,
                "description" => about.description = value,
                "version" if !value.starts_with('<') => about.version = value,
                "mainfile" => about.main = value,
                _ => {}
            }
        }
        Some(about)
    }
}

/// Every plugin folder inside `dir`, by name.
pub fn find(dir: &Path) -> Vec<About> {
    let mut found: Vec<About> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| About::read(&entry.path()))
        .collect();
    found.sort_by_key(|about| about.name.to_lowercase());
    found
}

/// A running plugin.
pub struct Plugin {
    pub commands: Vec<Command>,
    lua: Lua,
    host: Rc<RefCell<Host>>,
    /// When the running command has to be done.
    deadline: Rc<Cell<Instant>>,
}

impl Plugin {
    pub fn load(about: About) -> Result<Self, String> {
        // A name, not a path: nothing outside the plugin's own folder is read.
        let file = Path::new(&about.main).file_name().ok_or("No main file")?;
        let code = std::fs::read_to_string(about.folder.join(file))
            .map_err(|e| format!("{}: {e}", file.to_string_lossy()))?;
        let host = Rc::new(RefCell::new(Host::default()));
        let deadline = Rc::new(Cell::new(Instant::now() + TIME_LIMIT));
        let lua = sandbox(&host, &about.folder, &deadline).map_err(|e| tidy(&e))?;
        let chunk = format!("={}", file.to_string_lossy());
        let plugin = Self {
            commands: Vec::new(),
            lua,
            host,
            deadline,
        };
        plugin
            .limited(|lua| {
                lua.load(&code)
                    .set_name(chunk)
                    .set_mode(mlua::chunk::ChunkMode::Text)
                    .exec()?;
                match lua.globals().get::<Option<Function>>("initUi")? {
                    Some(init) => init.call::<()>(()),
                    None => Ok(()),
                }
            })
            .map_err(|e| tidy(&e))?;
        let commands = std::mem::take(&mut plugin.host.borrow_mut().commands);
        Ok(Self { commands, ..plugin })
    }

    fn limited(&self, run: impl FnOnce(&Lua) -> mlua::Result<()>) -> mlua::Result<()> {
        self.deadline.set(Instant::now() + TIME_LIMIT);
        let deadline = Rc::clone(&self.deadline);
        let every = HookTriggers::new().every_nth_instruction(997);
        self.lua.set_global_hook(every, move |_, _| {
            in_time(&deadline)?;
            Ok(VmState::Continue)
        })?;
        let result = run(&self.lua);
        self.lua.remove_global_hook();
        result
    }

    /// Call the global function `name` on `document` and hand back what it left behind.
    pub fn call(&self, name: &str, argument: Argument, document: Host) -> Result<Host, String> {
        let picked = std::mem::take(&mut self.host.borrow_mut().picked);
        *self.host.borrow_mut() = Host { picked, ..document };
        if let Argument::Path(path) = &argument
            && !path.is_empty()
        {
            self.host.borrow_mut().picked.insert(path.into());
        }
        let result = self.limited(|lua| {
            let function: Function = lua
                .globals()
                .get(name)
                .map_err(|_| Error::runtime(format!("There is no function \"{name}\"")))?;
            match argument {
                Argument::None => function.call::<()>(()),
                Argument::Number(n) => function.call::<()>(n),
                Argument::Path(path) | Argument::Opened(path) => function.call::<()>(path),
            }
        });
        let mut after = std::mem::take(&mut *self.host.borrow_mut());
        self.host.borrow_mut().picked = std::mem::take(&mut after.picked);
        result.map(|()| after).map_err(|e| tidy(&e))
    }
}

pub enum Argument {
    None,
    Number(i64),
    /// Where to save: the plugin may write there.
    Path(String),
    /// A file to open, which it may not replace.
    Opened(String),
}

fn in_time(deadline: &Cell<Instant>) -> mlua::Result<()> {
    if Instant::now() > deadline.get() {
        return Err(Error::runtime("Stopped: it ran for more than 5 seconds"));
    }
    Ok(())
}

const MOST_STEPS: f64 = 1e11;

/// How many steps a pattern may take at worst: every part that repeats tries every length.
fn search_steps(text: usize, pattern: &[u8]) -> f64 {
    let mut repeats = i32::from(pattern.first() != Some(&b'^'));
    let mut before = None;
    let mut escaped = false;
    for &c in pattern {
        repeats += i32::from(!escaped && before.is_some() && b"*+-".contains(&c));
        escaped = !escaped && c == b'%';
        before = Some(c);
    }
    (text as f64).powi(repeats)
}

/// The message without the trace.
fn tidy(error: &Error) -> String {
    let text = match error {
        Error::CallbackError { cause, .. } => return tidy(cause),
        Error::RuntimeError(text) => text.clone(),
        other => other.to_string(),
    };
    text.lines().next().unwrap_or_default().to_owned()
}

fn color_of(rgb: u32) -> RgbaColor {
    let [_, r, g, b] = rgb.to_be_bytes();
    RgbaColor::rgb(r, g, b)
}

fn number_of(c: RgbaColor) -> u32 {
    u32::from_be_bytes([0, c.r, c.g, c.b])
}

fn dash_name(dash: DashStyle) -> &'static str {
    match dash {
        DashStyle::Solid => "plain",
        DashStyle::Dashed => "dash",
        DashStyle::Dotted => "dot",
        DashStyle::DashDot => "dashdot",
    }
}

/// How the strokes of `addStrokes` and `addSplines` look; unset fields follow the current tool.
fn add_stroke(
    host: &mut Host,
    t: &Table,
    points: &[(f32, f32)],
    widths: &[f32],
) -> mlua::Result<()> {
    let tool = t.get::<Option<String>>("tool")?.map(|s| s.to_lowercase());
    let highlighter = match tool.as_deref() {
        None => host.highlighting,
        Some("pen") => false,
        Some("highlighter") => true,
        Some(other) => return Err(Error::runtime(format!("Cannot draw with \"{other}\""))),
    };
    let now = if highlighter {
        host.highlighter
    } else {
        host.pen
    };
    let mut color = t.get::<Option<u32>>("color")?.map_or(now.0, color_of);
    if highlighter {
        color.a = 95;
    }
    let width = t.get::<Option<f32>>("width")?.filter(|w| *w > 0.0);
    let width = width.unwrap_or(now.1 * MM_TO_PT);
    let points: Vec<_> = (points.iter())
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .map(|&(x, y)| (x * PT_TO_MM, y * PT_TO_MM))
        .collect();
    let Some(mut stroke) = xopp::stroke_through(&points, highlighter, color, width, widths) else {
        return Err(Error::runtime("A stroke needs at least one point"));
    };
    stroke.fill = t
        .get::<Option<i64>>("fill")?
        .map_or(0, |fill| fill.clamp(0, 255) as u8);
    let style = t.get::<Option<String>>("lineStyle")?;
    stroke.dash = xopp::dash_from_name(style.as_deref().unwrap_or(""));
    stroke.layer_id = host.notebook.active_layer_id;
    host.page_mut().strokes.push(stroke);
    Ok(())
}

fn text_box(host: &Host, t: &Table) -> mlua::Result<TextBox> {
    let mut tb = TextBox {
        text: t.get("text")?,
        font_size_pt: 12.0,
        color: t.get::<Option<u32>>("color")?.map_or(host.pen.0, color_of),
        layer_id: host.notebook.active_layer_id,
        ..TextBox::default()
    };
    if let Some(font) = t.get::<Option<Table>>("font")? {
        if let Some(name) = font.get::<Option<String>>("name")? {
            (tb.font, tb.bold, tb.italic) = xopp::read_font(&name);
        }
        if let Some(size) = font.get::<Option<f32>>("size")? {
            tb.font_size_pt = size.clamp(2.0, 300.0);
        }
    }
    let place = (t.get::<f32>("x")? * PT_TO_MM, t.get::<f32>("y")? * PT_TO_MM);
    let wrap = t.get::<Option<f32>>("wrap")?.filter(|w| *w > 0.0);
    Ok(xopp::fit_text(tb, place, wrap.map(|w| w * PT_TO_MM)))
}

fn picture(host: &mut Host, t: &Table, folder: &Path) -> mlua::Result<()> {
    let bytes = if let Some(data) = t.get::<Option<mlua::LuaString>>("data")? {
        data.as_bytes().to_vec()
    } else {
        let path: String = t.get("path")?;
        let name = Path::new(&path)
            .file_name()
            .ok_or_else(|| Error::runtime("The picture has no file name"))?;
        std::fs::read(folder.join(name))
            .map_err(|_| Error::runtime("Pictures can only be read from the plugin's own folder"))?
    };
    let reader = image::ImageReader::new(std::io::Cursor::new(&bytes))
        .with_guessed_format()
        .map_err(Error::external)?;
    let ending = reader
        .format()
        .and_then(|f| f.extensions_str().first())
        .ok_or_else(|| Error::runtime("This picture's format is not supported"))?;
    let (w, h) = reader.into_dimensions().map_err(Error::external)?;
    let (w, h) = (w.max(1) as f32 * PT_TO_MM, h.max(1) as f32 * PT_TO_MM);
    let limit = |key| -> mlua::Result<Option<f32>> {
        let points = t.get::<Option<f32>>(key)?.filter(|v| *v > 0.0);
        Ok(points.map(|v| v * PT_TO_MM))
    };
    let scale = t
        .get::<Option<f32>>("scale")?
        .unwrap_or(1.0)
        .clamp(0.001, 1000.0);
    let (max_w, max_h) = (limit("maxWidth")?, limit("maxHeight")?);
    let keep = t.get::<Option<bool>>("aspectRatio")?.unwrap_or(true);
    let (width, height) = match (max_w, max_h) {
        (None, None) => (w * scale, h * scale),
        (mw, mh) if keep => {
            let fit = (mw.map_or(f32::MAX, |m| m / w)).min(mh.map_or(f32::MAX, |m| m / h));
            (w * fit, h * fit)
        }
        (mw, mh) => (mw.unwrap_or(w * scale), mh.unwrap_or(h * scale)),
    };
    let id = Uuid::new_v4();
    let asset_name = format!("img_{id}.{ending}");
    host.assets.files.insert(asset_name.clone(), bytes);
    let image = PageImage {
        id,
        asset_name,
        x: t.get::<Option<f32>>("x")?.unwrap_or(0.0) * PT_TO_MM,
        y: t.get::<Option<f32>>("y")?.unwrap_or(0.0) * PT_TO_MM,
        width,
        height,
        layer_id: host.notebook.active_layer_id,
        ..PageImage::default()
    };
    host.page_mut().images.push(image);
    Ok(())
}

fn structure(lua: &Lua, host: &Host) -> mlua::Result<Table> {
    let pages = lua.create_table()?;
    for page in &host.notebook.pages {
        let layers = lua.create_table()?;
        let on_page = crate::model::layers::layers_on_page(&host.notebook, page);
        let named = |name: &str, visible: bool, annotated: bool| {
            let t = lua.create_table()?;
            t.set("name", name)?;
            t.set("isVisible", visible)?;
            t.set("isAnnotated", annotated)?;
            Ok::<_, Error>(t)
        };
        layers.set(0, named("Background", true, false)?)?;
        layers.set(1, named("Layer 1", true, on_page.contains(&None))?)?;
        for (i, layer) in host.notebook.layers.iter().enumerate() {
            let annotated = on_page.contains(&Some(layer.id));
            layers.set(i + 2, named(&layer.name, layer.visible, annotated)?)?;
        }
        let t = lua.create_table()?;
        t.set("pageWidth", page.width_mm * MM_TO_PT)?;
        t.set("pageHeight", page.height_mm * MM_TO_PT)?;
        t.set("isAnnotated", !on_page.is_empty())?;
        let format = match page.pdf_page_index {
            Some(_) => "pdf",
            None => xopp::xopp_style_from_template(page.template),
        };
        t.set("pageTypeFormat", format)?;
        t.set("pageTypeConfig", "")?;
        t.set("backgroundColor", 0xff_ff_ff)?;
        t.set(
            "pdfBackgroundPageNo",
            page.pdf_page_index.map_or(0, |i| i + 1),
        )?;
        t.set("layers", layers)?;
        t.set("currentLayer", host.layer())?;
        pages.push(t)?;
    }
    let t = lua.create_table()?;
    t.set("pages", pages)?;
    t.set("currentPage", host.page + 1)?;
    t.set("pdfBackgroundFilename", "")?;
    t.set("xoppFilename", format!("{}.xopp", host.notebook.title))?;
    Ok(t)
}

fn export(host: &mut Host, t: &Table) -> mlua::Result<()> {
    let output: String = t.get("outputFile")?;
    let background = t.get::<Option<String>>("background")?;
    let px = t.get::<Option<u32>>("pngWidth")?;
    let mut job = ExportJob {
        output: PathBuf::from(&output),
        pages: t.get("range")?,
        width: px.filter(|w| *w > 0),
        ..ExportJob::default()
    };
    if let Some(dpi) = t.get::<Option<f32>>("pngDpi")?.filter(|d| *d > 0.0) {
        job.dpi = dpi;
    }
    job.layers = ExportLayers {
        background: background.as_deref() != Some("none"),
        reveal_layers: t.get::<Option<bool>>("progressiveMode")?.unwrap_or(false),
        ..job.layers
    };
    if host.picked.contains(&job.output) {
        crate::cli::write(&job, host.notebook.clone(), &host.assets)
            .map(|_| ())
            .map_err(Error::runtime)
    } else {
        let notebook = Box::new(host.notebook.clone());
        host.events.push(Event::Export {
            job: Box::new(job),
            notebook,
        });
        Ok(())
    }
}

/// A Lua state that holds only the harmless libraries and the `app` table.
fn sandbox(
    host: &Rc<RefCell<Host>>,
    folder: &Path,
    deadline: &Rc<Cell<Instant>>,
) -> mlua::Result<Lua> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::COROUTINE;
    let lua = Lua::new_with(libs, LuaOptions::default())?;
    lua.set_memory_limit(MEMORY_LIMIT)?;
    let globals = lua.globals();
    for gone in ["load", "loadfile", "dofile", "collectgarbage"] {
        globals.set(gone, Value::Nil)?;
    }
    // Whatever catches errors would also catch the one that stops an endless loop, so it raises
    // that one again.
    let deadline = Rc::clone(deadline);
    let check = lua.create_function(move |_, results: mlua::MultiValue| {
        in_time(&deadline)?;
        Ok(results)
    })?;
    lua.load(
        "local check = ...
         local pcall_, xpcall_, resume_ = pcall, xpcall, coroutine.resume
         function pcall(...) return check(pcall_(...)) end
         function xpcall(...) return check(xpcall_(...)) end
         function coroutine.resume(...) return check(resume_(...)) end",
    )
    .call::<()>(check)?;
    // A search runs outside the instructions that are counted, and some patterns take years.
    let quick = lua.create_function(|_, (text, pattern): (mlua::LuaString, mlua::LuaString)| {
        if search_steps(text.as_bytes().len(), &pattern.as_bytes()) > MOST_STEPS {
            return Err(Error::runtime("This search would take too long"));
        }
        Ok(())
    })?;
    lua.load(
        "local quick, type, tostring = ..., type, tostring
         local function guard(name)
             local plain_ = string[name]
             string[name] = function(s, p, a, b, ...)
                 local kinds = { string = true, number = true }
                 if kinds[type(s)] and kinds[type(p)] and not (name == 'find' and b) then
                     quick(tostring(s), tostring(p))
                 end
                 return plain_(s, p, a, b, ...)
             end
         end
         guard('find') guard('match') guard('gmatch')
         local gsub_ = string.gsub
         function string.gsub(s, p, ...)
             if type(s) == 'string' and type(p) == 'string' then quick(s, p) end
             return gsub_(s, p, ...)
         end",
    )
    .call::<()>(quick)?;
    globals.set(
        "print",
        lua.create_function(|_, args: mlua::Variadic<Value>| {
            let words = args.iter().map(Value::to_string);
            let line = words.collect::<mlua::Result<Vec<_>>>()?.join("\t");
            log_info!("plugin", "{line}");
            Ok(())
        })?,
    )?;
    let home = folder.to_path_buf();
    let loaded = lua.create_table()?;
    globals.set(
        "require",
        lua.create_function(move |lua, name: String| {
            if let Some(module) = loaded.get::<Option<Value>>(name.as_str())? {
                return Ok(module);
            }
            let plain = !name.is_empty()
                && name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            let code = plain
                .then(|| std::fs::read_to_string(home.join(format!("{name}.lua"))).ok())
                .flatten()
                .ok_or_else(|| Error::runtime(format!("module '{name}' not found")))?;
            let module: Value = lua
                .load(code)
                .set_name(format!("={name}.lua"))
                .set_mode(mlua::chunk::ChunkMode::Text)
                .eval()?;
            let module = if module.is_nil() {
                Value::Boolean(true)
            } else {
                module
            };
            loaded.set(name, module.clone())?;
            Ok(module)
        })?,
    )?;

    let app = lua.create_table()?;
    // app.name(arguments), with the document at hand.
    macro_rules! calls {
        ($($name:literal => |$lua:ident, $h:ident, $args:tt $(: $ty:ty)?| $body:expr;)*) => {$(
            let shared = Rc::clone(host);
            app.set($name, lua.create_function(move |$lua, $args $(: $ty)?| {
                let _ = &$lua;
                // A table with metamethods could call back in here.
                let mut borrowed = shared
                    .try_borrow_mut()
                    .map_err(|_| Error::runtime("app is busy"))?;
                let $h = &mut *borrowed;
                if $name != "registerUi" && $h.notebook.pages.is_empty() {
                    return Err(Error::runtime("No document is open"));
                }
                $body
            })?)?;
        )*};
    }
    let own_folder = folder.to_path_buf();
    calls! {
        "registerUi" => |lua, h, t: Table| {
            h.commands.push(Command {
                label: t.get::<Option<String>>("menu")?.unwrap_or_default(),
                callback: t.get("callback")?,
                mode: t.get("mode")?,
                accelerator: t.get::<Option<String>>("accelerator")?.filter(|a| !a.is_empty()),
            });
            let ids = lua.create_table()?;
            ids.set("menuId", h.commands.len())?;
            Ok(ids)
        };
        "openDialog" => |lua, h, (message, options, callback, error): (String, Table, Option<String>, Option<bool>)| {
            let mut buttons: Vec<(i64, String)> = options.pairs().collect::<mlua::Result<_>>()?;
            buttons.sort_by_key(|b| b.0);
            let (callback, error) = (callback.unwrap_or_default(), error.unwrap_or(false));
            h.events.push(Event::Dialog { message, buttons, callback, error });
            Ok(())
        };
        "msgbox" => |lua, h, (message, _): (String, Option<Table>)| {
            let buttons = vec![(1, "OK".to_owned())];
            h.events.push(Event::Dialog { message, buttons, callback: String::new(), error: false });
            Ok(())
        };
        "fileDialogSave" => |lua, h, (callback, name): (String, Option<String>)| {
            let name = name.unwrap_or_else(|| "Untitled".into());
            h.events.push(Event::SaveDialog { callback, name });
            Ok(())
        };
        "fileDialogOpen" => |lua, h, (callback, kinds): (String, Option<Vec<String>>)| {
            let kinds = kinds.unwrap_or_default();
            h.events.push(Event::OpenDialog { callback, kinds });
            Ok(())
        };
        "getDocumentStructure" => |lua, h, ()| structure(lua, h);
        "getStrokes" => |lua, h, kind: String| {
            let list = lua.create_table()?;
            h.each(&kind, |p| &p.strokes, |s| (s.id, s.layer_id), |s, page, layer| {
                let t = lua.create_table()?;
                t.set("x", s.samples.iter().map(|p| p.x * MM_TO_PT).collect::<Vec<_>>())?;
                t.set("y", s.samples.iter().map(|p| p.y * MM_TO_PT).collect::<Vec<_>>())?;
                let highlighter = s.tool == PenTool::Highlighter;
                if !highlighter && s.tool != PenTool::Fineliner {
                    let width = |i| 2.0 * MM_TO_PT * compute_sample_radius_mm(s.tool, s.base_width_mm, &s.samples, i);
                    t.set("pressure", (0..s.samples.len()).map(width).collect::<Vec<_>>())?;
                }
                t.set("tool", if highlighter { "highlighter" } else { "pen" })?;
                t.set("width", s.base_width_mm * MM_TO_PT)?;
                t.set("color", number_of(s.color))?;
                t.set("fill", if s.fill > 0 { i64::from(s.fill) } else { -1 })?;
                t.set("lineStyle", dash_name(s.dash))?;
                t.set("ref", s.id.to_string())?;
                t.set("page", page)?;
                t.set("layer", layer)?;
                list.push(t)
            })?;
            Ok(list)
        };
        "addStrokes" => |lua, h, t: Table| {
            for stroke in t.get::<Table>("strokes")?.sequence_values::<Table>() {
                let stroke = stroke?;
                let (x, y): (Vec<f32>, Vec<f32>) = (stroke.get("x")?, stroke.get("y")?);
                if x.len() != y.len() {
                    return Err(Error::runtime("x and y must be equally long"));
                }
                let widths = stroke.get::<Option<Vec<f32>>>("pressure")?.unwrap_or_default();
                let points: Vec<_> = x.into_iter().zip(y).collect();
                add_stroke(h, &stroke, &points, &widths)?;
            }
            Ok(())
        };
        "addSplines" => |lua, h, t: Table| {
            for spline in t.get::<Table>("splines")?.sequence_values::<Table>() {
                let spline = spline?;
                let numbers: Vec<f32> = spline.get("coordinates")?;
                let (segments, rest) = numbers.as_chunks::<8>();
                if segments.is_empty() || !rest.is_empty() {
                    return Err(Error::runtime("Each curve segment needs 8 coordinates"));
                }
                let mut points = vec![(segments[0][0], segments[0][1])];
                for &[ax, ay, bx, by, cx, cy, dx, dy] in segments {
                    for step in 1..=24 {
                        let t = step as f32 / 24.0;
                        let u = 1.0 - t;
                        let at = |a: f32, b: f32, c: f32, d: f32| {
                            u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d
                        };
                        points.push((at(ax, bx, cx, dx), at(ay, by, cy, dy)));
                    }
                }
                add_stroke(h, &spline, &points, &[])?;
            }
            Ok(())
        };
        "getTexts" => |lua, h, kind: String| {
            let list = lua.create_table()?;
            h.each(&kind, |p| &p.text_boxes, |s| (s.id, s.layer_id), |s, page, layer| {
                let pad = super::text_outline::PAD_MM;
                let font = lua.create_table()?;
                font.set("name", s.font.as_deref().unwrap_or("Sans"))?;
                font.set("size", s.font_size_pt)?;
                let t = lua.create_table()?;
                t.set("text", s.text.as_str())?;
                t.set("font", font)?;
                t.set("color", number_of(s.color))?;
                t.set("x", (s.x + pad) * MM_TO_PT)?;
                t.set("y", (s.y + pad) * MM_TO_PT)?;
                t.set("width", (s.width - 2.0 * pad) * MM_TO_PT)?;
                t.set("height", (s.height - 2.0 * pad) * MM_TO_PT)?;
                t.set("wrap", (s.width - 2.0 * pad) * MM_TO_PT)?;
                t.set("ref", s.id.to_string())?;
                t.set("page", page)?;
                t.set("layer", layer)?;
                list.push(t)
            })?;
            Ok(list)
        };
        "addTexts" => |lua, h, t: Table| {
            for text in t.get::<Table>("texts")?.sequence_values::<Table>() {
                let tb = text_box(h, &text?)?;
                h.page_mut().text_boxes.push(tb);
            }
            Ok(())
        };
        "getImages" => |lua, h, kind: String| {
            let list = lua.create_table()?;
            h.each(&kind, |p| &p.images, |s| (s.id, s.layer_id), |s, page, layer| {
                let t = lua.create_table()?;
                t.set("x", s.x * MM_TO_PT)?;
                t.set("y", s.y * MM_TO_PT)?;
                t.set("width", s.width * MM_TO_PT)?;
                t.set("height", s.height * MM_TO_PT)?;
                if let Some(bytes) = h.assets.files.get(&s.asset_name) {
                    let bytes: &[u8] = bytes;
                    if let Ok(size) = image::ImageReader::new(std::io::Cursor::new(bytes))
                        .with_guessed_format()
                        .map_err(Error::external)?
                        .into_dimensions()
                    {
                        t.set("imageWidth", size.0)?;
                        t.set("imageHeight", size.1)?;
                    }
                    t.set("data", lua.create_string(bytes)?)?;
                }
                t.set("format", s.asset_name.rsplit('.').next())?;
                t.set("ref", s.id.to_string())?;
                t.set("page", page)?;
                t.set("layer", layer)?;
                list.push(t)
            })?;
            Ok(list)
        };
        "addImages" => |lua, h, t: Table| {
            for image in t.get::<Table>("images")?.sequence_values::<Table>() {
                picture(h, &image?, &own_folder)?;
            }
            Ok(())
        };
        "refreshPage" => |lua, h, ()| Ok(());
        "getColorPalette" => |lua, h, ()| {
            let list = lua.create_table()?;
            for color in &h.palette {
                let t = lua.create_table()?;
                let number = number_of(*color);
                t.set("color", number)?;
                t.set("name", format!("#{number:06x}"))?;
                list.push(t)?;
            }
            Ok(list)
        };
        "changeToolColor" => |lua, h, t: Table| {
            let color = color_of(t.get("color")?);
            let tool = t.get::<Option<String>>("tool")?.map(|s| s.to_lowercase());
            let highlighter = match tool.as_deref() {
                None => Some(h.highlighting),
                Some("pen") => Some(false),
                Some("highlighter") => Some(true),
                Some(_) => None,
            };
            if t.get::<Option<bool>>("selection")?.unwrap_or(false) && !h.selection.is_empty() {
                let chosen = h.selection.clone();
                let page = h.page_mut();
                let strokes = page.strokes.iter_mut().filter(|s| chosen.contains(&s.id));
                for stroke in strokes {
                    stroke.color = RgbaColor { a: stroke.color.a, ..color };
                }
                let texts = page.text_boxes.iter_mut().filter(|s| chosen.contains(&s.id));
                for text in texts {
                    text.color = RgbaColor { a: text.color.a, ..color };
                }
            }
            match highlighter {
                Some(true) => h.highlighter.0 = color,
                Some(false) => h.pen.0 = color,
                None => {}
            }
            h.events.push(Event::ToolColor { highlighter, color });
            Ok(())
        };
        "getToolInfo" => |lua, h, tool: String| {
            let tool = tool.to_lowercase();
            let highlighter = match tool.as_str() {
                "active" => h.highlighting,
                "pen" => false,
                "highlighter" => true,
                other => return Err(Error::runtime(format!("Nothing to tell about \"{other}\""))),
            };
            let (color, width) = if highlighter { h.highlighter } else { h.pen };
            let size = lua.create_table()?;
            size.set("name", "custom")?;
            size.set("value", width * MM_TO_PT)?;
            let t = lua.create_table()?;
            t.set("type", if highlighter { "highlighter" } else { "pen" })?;
            t.set("size", size)?;
            t.set("color", number_of(color))?;
            t.set("filled", false)?;
            t.set("fillOpacity", 0)?;
            t.set("drawingType", "default")?;
            t.set("lineStyle", "plain")?;
            Ok(t)
        };
        "changeCurrentPageBackground" => |lua, h, name: String| {
            h.page_mut()
                .set_template(xopp::template_from_xopp_style(Some(&name)));
            Ok(())
        };
        "setPageSize" => |lua, h, (width, height, relative): (f32, f32, Option<bool>)| {
            let page = h.page_mut();
            let (w, h) = if relative.unwrap_or(false) {
                (page.width_mm + width * PT_TO_MM, page.height_mm + height * PT_TO_MM)
            } else {
                (width * PT_TO_MM, height * PT_TO_MM)
            };
            if !(w > 1.0 && h > 1.0 && w < 20_000.0 && h < 20_000.0) {
                return Err(Error::runtime("This page size is not possible"));
            }
            (page.width_mm, page.height_mm) = (w, h);
            Ok(())
        };
        "getPageLabel" => |lua, h, page: Option<i64>| {
            let page = page.unwrap_or(h.page as i64 + 1);
            Ok((1..=h.notebook.pages.len() as i64).contains(&page).then(|| page.to_string()))
        };
        "setCurrentPage" => |lua, h, page: i64| {
            h.page = (page.max(1) as usize).min(h.notebook.pages.len()) - 1;
            Ok(())
        };
        "scrollToPage" => |lua, h, (page, relative): (i64, Option<bool>)| {
            let from = if relative.unwrap_or(false) { h.page as i64 } else { -1 };
            h.page = (from + page).clamp(0, h.notebook.pages.len() as i64 - 1) as usize;
            h.events.push(Event::ScrollTo(h.page));
            Ok(())
        };
        "setCurrentLayer" => |lua, h, (number, visibility): (usize, Option<bool>)| {
            if number == 0 || number > h.notebook.layers.len() + 1 {
                return Err(Error::runtime(format!("There is no layer {number}")));
            }
            h.set_layer(number);
            if visibility.unwrap_or(false) {
                for (i, layer) in h.notebook.layers.iter_mut().enumerate() {
                    layer.visible = i + 2 <= number;
                }
            }
            Ok(())
        };
        "setLayerVisibility" => |lua, h, visible: bool| {
            if !visible {
                h.make_layer_real();
            }
            let at = h.layer();
            if let Some(layer) = at.checked_sub(2).and_then(|i| h.notebook.layers.get_mut(i)) {
                layer.visible = visible;
                h.changed = true;
            }
            Ok(())
        };
        "setCurrentLayerName" => |lua, h, name: String| {
            h.make_layer_real();
            let at = h.layer() - 2;
            h.notebook.layers[at].name = name;
            h.changed = true;
            Ok(())
        };
        "getDisplayDpi" => |lua, h, ()| Ok(96);
        "getZoom" => |lua, h, ()| Ok(h.zoom);
        "setZoom" => |lua, h, zoom: f32| {
            h.zoom = zoom.clamp(0.25, 6.0);
            h.events.push(Event::Zoom(h.zoom));
            Ok(())
        };
        "clearSelection" => |lua, h, ()| {
            h.selection.clear();
            Ok(())
        };
        "addToSelection" => |lua, h, refs: Vec<String>| {
            let ids = refs.iter().filter_map(|r| Uuid::parse_str(r).ok());
            for id in ids {
                if !h.selection.contains(&id) {
                    h.selection.push(id);
                }
            }
            Ok(())
        };
        "activateAction" => |lua, h, (action, _): (String, Option<Value>)| h.activate(&action);
        "uiAction" => |lua, h, t: Table| {
            let name: String = t.get("action")?;
            let name = name.trim_start_matches("ACTION_");
            h.activate(match name {
                "NEW_LAYER" => "layer-new-above-current",
                "DELETE_LAYER" => "layer-delete",
                "GOTO_TOP_LAYER" => "layer-goto-top",
                "GOTO_NEXT_LAYER" => "layer-goto-next",
                "GOTO_PREVIOUS_LAYER" => "layer-goto-previous",
                "GOTO_FIRST" => "goto-first",
                "GOTO_BACK" => "goto-previous",
                "GOTO_NEXT" => "goto-next",
                "GOTO_LAST" => "goto-last",
                "NEW_PAGE_BEFORE" => "new-page-before",
                "NEW_PAGE_AFTER" => "new-page-after",
                "NEW_PAGE_AT_END" => "new-page-at-end",
                "DELETE_PAGE" => "delete-page",
                "DELETE" => "delete",
                "UNDO" => "undo",
                "REDO" => "redo",
                other => other,
            })
        };
        "changeActionState" => |lua, h, (action, state): (String, Value)| {
            match (action.as_str(), state.as_boolean()) {
                ("grid-snapping", Some(on)) => {
                    h.events.push(Event::SnapToGrid(on));
                    Ok(())
                }
                _ => Err(Error::runtime(format!("NoteTypeSys has no setting \"{action}\""))),
            }
        };
        "export" => |lua, h, t: Table| export(h, &t);
    }
    // Anything else says so by name instead of "attempt to call a nil value".
    let missing = lua.create_table()?;
    missing.set(
        "__index",
        lua.create_function(|lua, (_, name): (Table, String)| {
            lua.create_function(move |_, _: mlua::MultiValue| {
                Err::<(), _>(Error::runtime(format!(
                    "app.{name} is not available in NoteTypeSys"
                )))
            })
        })?,
    )?;
    app.set_metatable(Some(missing))?;
    globals.set("app", app)?;
    Ok(lua)
}

/// Files of a small plugin to start from.
pub const EXAMPLE: [(&str, &str); 2] = [
    (
        "plugin.ini",
        "[about]\nauthor=NoteTypeSys\ndescription=Draws a ruler, and a table with the size you choose.\n\
         version=1.0\n\n[plugin]\nmainfile=main.lua\n",
    ),
    ("main.lua", include_str!("../../assets/plugins/example.lua")),
];

#[cfg(test)]
#[path = "lua_plugins_tests.rs"]
mod tests;
