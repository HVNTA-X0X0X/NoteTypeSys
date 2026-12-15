//! Native FolderPainter-inspired folder color palette & theme presets for NoteTypeSys Library.

#[allow(dead_code)]
pub const FOLDER_COLOR_PRESETS: [(&str, [u8; 3]); 15] = [
    ("Azure", [56, 182, 230]),
    ("Cobalt", [22, 125, 197]),
    ("Blue", [52, 120, 246]),
    ("Indigo", [88, 86, 214]),
    ("Violet", [175, 82, 222]),
    ("Pink", [255, 45, 146]),
    ("Coral", [235, 87, 87]),
    ("Orange", [255, 149, 0]),
    ("Gold", [255, 204, 0]),
    ("Lemon", [140, 198, 63]),
    ("Mint", [52, 199, 89]),
    ("Teal", [0, 199, 190]),
    ("Silver", [142, 142, 147]),
    ("Graphite", [99, 99, 102]),
    ("Obsidian", [28, 28, 30]),
];

pub const FOLDER_THEME_PRESETS: [(&str, [u8; 3], &str); 8] = [
    ("Notes", [52, 120, 246], "book"),
    ("School", [175, 82, 222], "star"),
    ("Projects", [0, 199, 190], "code"),
    ("Schedule", [255, 149, 0], "calendar"),
    ("Music", [255, 45, 146], "music"),
    ("Finance", [52, 199, 89], "database"),
    ("Archive", [99, 99, 102], "archive"),
    ("Private", [28, 28, 30], "lock"),
];
