#[cfg(test)]
mod bidi_tests;
pub mod calibration;
pub mod canvas;
pub mod chrome;
pub mod cloud_page;
#[cfg(test)]
mod design_check;
pub mod gallery;
pub mod gestures;
pub mod grid;
pub mod kit_widgets;
pub mod kokonut;
pub mod kokonut_suite;
pub mod look_page;
pub mod magic_ui;
pub mod matrix_bg;
pub mod notebook_open;
pub mod nsm;
pub mod orb;
pub mod pen_actions;
pub mod plugins;
pub mod studios;
pub mod surfaces;
pub mod transfer;
pub mod zoom;
#[allow(unused_imports)]
pub use nsm as nsminimal;
pub mod block_keys;
pub mod blocks;
pub mod calculator;
pub mod calendar;
pub mod carets;
pub mod copies;
pub mod curves;
pub mod cutout;
pub mod database;
mod database_clipboard;
pub mod dataview_block;
pub mod day_picker;
pub mod drawing;
pub mod empty;
pub mod file_drop;
pub mod filee;
pub mod files;
pub mod flight;
pub mod floating;
pub mod folder_3d_peek;
pub mod folder_tabs;
pub mod font_menu;
pub mod glass_controls;
pub mod habits;
pub mod home;
pub mod icons;
pub mod knowledge_blocks;
pub mod knowledge_canvas;
pub mod knowledge_db;
pub mod knowledge_db_views;
pub mod knowledge_graph;
pub mod knowledge_journal;
pub mod knowledge_panes;
pub mod knowledge_search;
pub mod knowledge_standalone;
pub mod knowledge_style;
pub mod knowledge_tiles;
pub mod level_check;
mod library_finder;
pub mod library_pick;
pub mod library_view;
pub mod links;
pub mod live;
pub mod motion;
pub mod motion_components;
pub mod notesy;
pub mod onboarding;
pub mod organize;
pub mod password;
pub mod periodic;
pub mod picture_cards;
pub mod preview;
pub mod progress_button;
pub mod quicklook_view;
pub mod radial;
pub mod recording_edit;
pub mod roll;
pub mod school;
pub mod settings;
pub mod sheets;
pub mod sidebar_view;
pub mod splash;
pub mod spoken;
pub mod state;
pub mod storage_page;
pub mod study_import;
pub mod study_tools;
pub mod study_view;
pub mod svg_icons;
pub mod sysfonts;
pub mod text_editor;
pub mod theme;
pub mod toolbar_view;
pub mod translate;
pub mod typing;
pub mod vim;
pub mod web_clip;
pub mod welcome;
pub mod wheel;
pub mod widgets;
pub mod word_lock;
pub mod wordcraft_panels;

pub mod advanced_modals;
pub mod clear_space;
pub mod command_palette;
pub mod dictation;
pub mod drafts_capture;
pub mod dust;
pub mod help_faqs;
pub mod live_icons;
pub mod macros;
pub mod molecule;
pub mod notation_sheet;
pub mod pdf_files;
pub mod resume;
pub mod shortcuts;
pub mod time_machine;
pub mod tips;
pub mod toast;

/// "1 page", "12 pages".
pub fn count_of(n: usize, one: &str) -> String {
    let phrase = if n == 1 {
        format!("{{n}} {one}")
    } else {
        format!("{{n}} {one}s")
    };
    crate::i18n::fill(&phrase, &[&n])
}
