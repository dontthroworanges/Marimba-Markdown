# Regenerates src/app/view/icons.rs and assets/FluentSystemIcons-Regular.ttf:
#   pwsh tools/fluent-icons.ps1 -Out src/app/view/icons.rs -Font assets/FluentSystemIcons-Regular.ttf
# then, as a fresh font has no two-color icons (needs Python with fonttools):
#   python tools/icon-accents.py
param([string]$Out, [string]$Font)
# Downloads Microsoft's Fluent UI System Icons font (regular) and its map of icon names to code
# points, at a fixed commit, and writes each icon's 20-pixel glyph as a `FontIcon` glyph.
$commit = '9cf8af0f95a555918a60b8147a2f33a6a1248442'
$base = "https://cdn.jsdelivr.net/gh/microsoft/fluentui-system-icons@$commit/fonts"
$icons = [ordered]@{
  UNDO='arrow_undo'; REDO='arrow_redo'; PASTE='clipboard_paste'; CUT='cut'; COPY='copy';
  BOLD='text_bold'; ITALIC='text_italic';
  STRIKETHROUGH='text_strikethrough'; CHANGE_CASE='text_change_case';
  CLEAR_FORMATTING='text_clear_formatting'; HIGHLIGHT='highlight'; INLINE_CODE='braces';
  MATH='math_formula'; BULLETS='text_bullet_list_ltr'; NUMBERED='text_number_list_ltr';
  TASKS='task_list_ltr'; OUTDENT='text_indent_decrease_ltr'; INDENT='text_indent_increase_ltr';
  MARK_DONE='checkmark'; LINK='link'; PAGE_LINK='document_endnote'; TABLE='table_add';
  PICTURE='image'; PICTURE_EDIT='image_edit'; PICTURE_FORMAT='image_arrow_forward'; VIDEO='video'; CODE_BLOCK='code_block'; DIVIDER='line_horizontal_1';
  QUOTE='text_quote'; VISUAL='eye'; SOURCE='code'; NAVIGATION='navigation'; FIND='search';
  REPLACE='text_grammar_arrow_right'; PROPERTIES='tag'; ZOOM_IN='zoom_in'; ZOOM_OUT='zoom_out';
  MORE='more_horizontal'; INFO='info'; HELP='question_circle'; FEEDBACK='person_feedback';
  SETTINGS='settings'; OPTIONS='options'; NEW_PAGE='document_add'; OPEN='folder_open';
  SAVE='save'; SAVE_AS='save_edit'; RENAME='rename'; PAGE_WIDTH='document_width'; RECENT='history';
  DICTIONARY='book_letter'; FLOWCHART='flowchart'; PROOFING='text_proofing_tools';
  DARK_THEME='dark_theme'; EXPORT='document_arrow_right'; IMPORT='document_arrow_down'; THEMES='text_font';
  TEMPLATES='tag_multiple'; APPEARANCE='paint_brush';
  SHARE='share'; ONLINE='cloud_database';
  ACCESSIBILITY='accessibility_checkmark';
  MARKDOWN='markdown';
  TABLE_SELECT='table_cursor'; TABLE_DELETE='table_dismiss'; ROW_ABOVE='table_stack_above';
  ROW_BELOW='table_stack_below'; COLUMN_LEFT='table_stack_left'; COLUMN_RIGHT='table_stack_right';
  TABLE_SPLIT='table_split'; ALIGN_LEFT='text_align_left'; ALIGN_CENTER='text_align_center';
  ALIGN_RIGHT='text_align_right'; SORT='text_sort_ascending';
  TO_TEXT='text_paragraph';
  LINK_EDIT='link_edit'; LINK_OPEN='open'; LINK_COPY='copy'; LINK_REMOVE='link_dismiss';
  CHEVRON_DOWN='chevron_down'; CHEVRON_UP='chevron_up'; DELETE='delete'; DISMISS='dismiss'
}

$map = (Invoke-WebRequest "$base/FluentSystemIcons-Regular.json" -UseBasicParsing).Content |
  ConvertFrom-Json -AsHashtable
if ($Font) { Invoke-WebRequest "$base/FluentSystemIcons-Regular.ttf" -OutFile $Font -UseBasicParsing }

$lines = @('//! Fluent UI System Icons (20px, regular), as glyphs of Microsoft''s icon font,',
  '//! `assets/FluentSystemIcons-Regular.ttf`, for `FontIcon` (see `icon_font` in `view.rs`).',
  "//! Generated from fluentui-system-icons at $($commit.Substring(0, 12)). Regenerate with",
  '//! tools/fluent-icons.ps1.',
  '')
foreach ($name in $icons.Keys) {
  $slug = $icons[$name]
  $point = $map["ic_fluent_${slug}_20_regular"]
  if ($null -eq $point) { throw "no 20-pixel regular glyph for $slug" }
  $lines += "/// Fluent ``$slug``."
  $lines += "pub const ${name}: &str = `"\u{$('{0:X}' -f $point)}`";"
}
$lines -join "`n" | Set-Content -Path $Out -Encoding utf8NoBOM
"wrote $($icons.Count) icons"
