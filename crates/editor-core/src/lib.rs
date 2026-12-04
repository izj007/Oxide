pub mod ansi;
pub mod commands;
pub mod diff;
pub mod document;
pub mod editing;
pub mod format;
pub mod hex;
pub mod hex_template;
pub mod large_text;
pub mod selection;
pub mod settings_io;
pub mod symbols;
pub mod text_index;
pub mod transforms;

pub use ansi::{clean_line, strip_ansi};
pub use commands::{COMMAND_REGISTRY, CommandItem, filter_commands};
pub use diff::{DiffLine, DiffLineKind, compute_line_diff};
pub use document::{
    ActivityView, BottomPanelTab, DocumentSummary, EditorDocument, EditorError, EditorPaneState,
    EditorResult, EditorSettings, EditorTab, FileEncoding, FileTreeNode, FindBarMode, GitStatus,
    LanguageId, LineEnding, MarkColor, MarkRule, MarkdownViewMode, PaneId, SplitDirection,
};
pub use editing::{
    EditOp, PairAction, apply_multi_edit, auto_indent_for_newline, byte_to_pos, decide_pair,
    delete_to_line_start, delete_word_backward, delete_word_forward, empty_pair_at,
    find_next_occurrence, indent_lines, line_end_offset, line_start_offset, next_word_offset,
    outdent_lines, pos_to_byte, prev_word_offset, word_at,
};
pub use format::{FormatOutcome, format_document, reindent};
pub use hex_template::{FieldValue, Template, decode as decode_hex_template, parse_template};
pub use large_text::LargeText;
pub use selection::{
    TextPos, clamp_pos, delete_range, doc_end, insert_text, normalize, selection_text,
};
pub use symbols::{CodeSymbol, SymbolKind, extract_code_symbols};
pub use text_index::{
    byte_to_utf16, line_range_at, pos_to_utf16, utf16_len, utf16_to_byte, utf16_to_pos,
    word_range_at,
};
pub use transforms::{
    TextTransformKind, apply_text_transform, compute_cursor_from_offset, extract_bookmarked_text,
    find_matching_bracket_offset, format_document_content, remove_bookmarked_lines_from_content,
    toggle_bookmark_line,
};
