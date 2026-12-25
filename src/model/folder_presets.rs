//! Native FolderPainter-inspired folder color palette & theme presets for NoteTypeSys Library.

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
