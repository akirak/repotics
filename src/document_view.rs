//! GPUI Kit TextView integration for selectable document bodies.

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
    ops::Range,
    path::{Path, PathBuf},
    sync::Arc,
};

use ely_gpui_component::{
    buttons::CopyButton,
    documents::{Diagram, Latex, MathError, markdown_tree, mdast, outline},
    forms::{Kind, Syntax as LanguageSyntax, syntax_fenced},
    theme::{ActiveTheme, Radius, Syntax as PaletteSyntax, TextSize, Theme as ElyTheme},
};
use gpui::{
    AnyElement, App, Bounds, ElementId, FontWeight, HighlightStyle, ImageSource, IntoElement,
    ParentElement as _, Pixels, Rems, Resource, ScrollHandle, SharedString, SharedUri,
    StyleRefinement, Styled as _, Window, div, point, px, relative, rems,
};
use gpui_kit::base::{
    MarkdownExtensions, MarkdownNode, MarkdownParseContext, MarkdownPlugin,
    markdown_ast::Node as AstNode, text::CodeBlock,
};

/// Computes syntax highlights for one fenced code block from the Ely palette.
pub type CodeHighlighter =
    Arc<dyn Fn(&CodeBlock) -> Vec<(Range<usize>, HighlightStyle)> + Send + Sync>;

/// A heading collected for the table of contents and fragment navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocHeading {
    pub label: SharedString,
    pub depth: usize,
    /// Byte range of the heading in the rendered Markdown source.
    pub source: Range<usize>,
}

/// Markdown extensions that restore the document features Ely's renderer
/// provided: Mermaid diagrams, LaTeX math and link/image hooks.
pub fn markdown_extensions() -> MarkdownExtensions {
    MarkdownExtensions::default()
        .plugin(MermaidPlugin)
        .plugin(MathBlockPlugin)
        .plugin(MathInlinePlugin)
}

/// Derive the document TextView style from the Ely theme.
pub fn text_view_style(theme: &ElyTheme) -> gpui_kit::base::TextViewStyle {
    let colors = &theme.colors;
    let base = theme.text_size(TextSize::Base);
    let heading_muted = colors.fg_muted;
    let heading = move |level: u8| {
        let step = match level {
            1 => 2.25,
            2 => 1.75,
            3 => 1.5,
            4 => 1.25,
            _ => 1.0,
        };
        let style = StyleRefinement::default()
            .text_size(Rems(base.0 * step))
            .line_height(relative(1.3))
            .font_weight(FontWeight::BOLD);
        if level >= 6 {
            style.text_color(heading_muted)
        } else {
            style
        }
    };
    let code_block = StyleRefinement::default()
        .rounded(theme.radius(Radius::Md))
        .font_family(theme.mono_family.clone())
        .text_size(theme.text_size(TextSize::Sm))
        .pt(px(40.0));
    let table = StyleRefinement::default()
        .rounded(theme.radius(Radius::Md))
        .bg(colors.bg);
    let table_head = StyleRefinement::default()
        .bg(colors.hover)
        .text_color(colors.fg_muted)
        .font_weight(FontWeight::MEDIUM);
    gpui_kit::base::TextViewStyle::default()
        .with_foreground(colors.fg)
        .with_muted_foreground(colors.fg_muted)
        .with_link(colors.link)
        .with_selection(colors.selection)
        .with_code_background(colors.sunken)
        .with_border(colors.border)
        .with_paragraph_gap(rems(0.75))
        .with_heading(heading)
        .with_code_block(code_block)
        .with_table(table)
        .with_table_head(table_head)
        .with_inline_code(HighlightStyle {
            color: Some(colors.fg),
            background_color: Some(colors.sunken),
            ..Default::default()
        })
        .with_dark(theme.is_dark())
}

/// Resolve a Markdown image URI against the document directory when it names
/// a local file, leaving web and data URLs to GPUI's image loader.
pub fn image_source(uri: &SharedUri, base: &Arc<Path>) -> ImageSource {
    let url: &str = uri;
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("data:")
        || url.starts_with("//")
    {
        return uri.clone().into();
    }

    if lower.starts_with("file:") {
        let rest = &url[5..];
        let rest = rest.split(['?', '#']).next().unwrap_or(rest);
        let written = if let Some(after) = rest.strip_prefix("//localhost/") {
            format!("/{after}")
        } else if let Some(after) = rest.strip_prefix("//") {
            if after.starts_with('/') {
                after.to_string()
            } else {
                let Some(index) = after.find('/') else {
                    return uri.clone().into();
                };
                if !after[..index].eq_ignore_ascii_case("localhost") {
                    return uri.clone().into();
                }
                after[index..].to_string()
            }
        } else {
            rest.to_string()
        };
        return decode_path(&written)
            .map(path_source)
            .unwrap_or_else(|| uri.clone().into());
    }

    let has_scheme = url.split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || "+-.".contains(ch))
    });
    if has_scheme {
        return uri.clone().into();
    }
    let written = url.split(['?', '#']).next().unwrap_or(url);
    match decode_path(written) {
        Some(path) if path.is_absolute() => path_source(path),
        Some(path) => path_source(base.join(path)),
        None => uri.clone().into(),
    }
}

fn path_source(path: PathBuf) -> ImageSource {
    ImageSource::Resource(Resource::Path(Arc::from(path)))
}

fn decode_path(written: &str) -> Option<PathBuf> {
    String::from_utf8(percent_decoded(written))
        .ok()
        .map(PathBuf::from)
}

fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let pair = bytes.get(at + 1..at + 3);
        let hex =
            pair.and_then(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    out
}

/// Collect document headings with their source byte ranges.
pub fn headings(markdown: &str) -> Vec<DocHeading> {
    let outline = outline(markdown);
    let tree = markdown_tree(markdown);
    let mut ranges = Vec::new();
    collect_heading_ranges(&tree, &mut ranges);
    outline
        .into_iter()
        .zip(ranges)
        .map(|((_, label, depth), source)| DocHeading {
            label,
            depth,
            source,
        })
        .collect()
}

fn collect_heading_ranges(node: &mdast::Node, out: &mut Vec<Range<usize>>) {
    if let mdast::Node::Heading(heading) = node {
        out.push(heading.position.clone());
    }
    if let Some(children) = node.children() {
        for child in children {
            collect_heading_ranges(child, out);
        }
    }
}

/// Find a heading selected by a `heading-N` or GitHub-style slug fragment.
pub fn heading_index_for_fragment(headings: &[DocHeading], fragment: &str) -> Option<usize> {
    if let Some(ordinal) = fragment
        .strip_prefix("heading-")
        .and_then(|value| value.parse::<usize>().ok())
    {
        return (ordinal < headings.len()).then_some(ordinal);
    }
    let mut seen: Vec<(String, usize)> = Vec::new();
    for (index, heading) in headings.iter().enumerate() {
        let slug = heading_slug(heading.label.as_ref());
        let count = match seen.iter_mut().find(|(value, _)| *value == slug) {
            Some((_, count)) => {
                let seen = *count;
                *count += 1;
                seen
            }
            None => {
                seen.push((slug.clone(), 1));
                0
            }
        };
        let candidate = if count == 0 {
            slug
        } else {
            format!("{slug}-{count}")
        };
        if candidate == fragment {
            return Some(index);
        }
    }
    None
}

/// The source byte range of the heading a fragment names.
pub fn heading_source_for_fragment(
    headings: &[DocHeading],
    fragment: &str,
) -> Option<Range<usize>> {
    heading_index_for_fragment(headings, fragment).map(|index| headings[index].source.clone())
}

fn heading_slug(label: &str) -> String {
    let mut slug = String::new();
    let mut last_dash = false;
    for character in label.trim().chars().flat_map(char::to_lowercase) {
        if character.is_alphanumeric() || character == '_' {
            slug.push(character);
            last_dash = false;
        } else if character == '-' || character.is_whitespace() {
            if !slug.is_empty() && !last_dash {
                slug.push('-');
                last_dash = true;
            }
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    slug
}

/// Case-insensitive literal occurrences of `query` in `text`, as byte ranges in source order.
///
/// Ranges are non-overlapping and match through Unicode lowercase folding of each character.
pub fn find_matches(text: &str, query: &str) -> Vec<Range<usize>> {
    let needle = query.to_lowercase();
    if needle.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let mut folded = String::new();
    let mut origins: Vec<(usize, usize)> = Vec::with_capacity(text.len());
    for (start, character) in text.char_indices() {
        let end = start + character.len_utf8();
        let lower: String = character.to_lowercase().collect();
        for _ in lower.bytes() {
            origins.push((start, end));
        }
        folded.push_str(&lower);
    }
    let mut matches = Vec::new();
    let mut from = 0;
    while let Some(offset) = folded[from..].find(&needle) {
        let start = from + offset;
        let end = start + needle.len();
        if start >= end {
            break;
        }
        let (origin_start, _) = origins[start];
        let (_, origin_end) = origins[end - 1];
        matches.push(origin_start..origin_end);
        from = end;
    }
    matches
}

/// The query to prefill from a document selection: the trimmed text when it is non-empty and single-line.
pub fn find_query_from_selection(selected: &str) -> String {
    let trimmed = selected.trim();
    if trimmed.is_empty() || trimmed.contains(['\n', '\r']) {
        String::new()
    } else {
        trimmed.to_string()
    }
}

/// The current match after the rendered text changed.
///
/// Keeps the previous match's index when that range still exists, otherwise starts at the first match
/// and returns it to reveal. An empty match list has no current match.
pub fn find_current_after_change(
    previous: Option<&Range<usize>>,
    matches: &[Range<usize>],
) -> (usize, Option<Range<usize>>) {
    if matches.is_empty() {
        return (0, None);
    }
    if let Some(previous) = previous
        && let Some(index) = matches.iter().position(|candidate| candidate == previous)
    {
        return (index, None);
    }
    (0, matches.first().cloned())
}

/// Scroll an enclosing scroll container so a revealed line is visible.
pub fn reveal_in_scroll(handle: &ScrollHandle, line: Bounds<Pixels>) {
    let viewport = handle.bounds();
    if viewport.size.height <= px(0.0) {
        return;
    }
    let mut offset = handle.offset();
    if line.bottom() > viewport.bottom() {
        offset.y -= line.bottom() - viewport.bottom();
    } else if line.top() < viewport.top() {
        offset.y += viewport.top() - line.top();
    } else {
        return;
    }
    let max = handle.max_offset();
    offset.y = offset.y.clamp(-max.y, px(0.0));
    handle.set_offset(point(offset.x, offset.y));
}

/// Top-right action row for a rendered code block: its language and copy button.
pub fn code_block_actions(
    code_block: &CodeBlock,
    _window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = cx.theme();
    let mut row = div().flex().items_center().gap_2();
    if let Some(language) = code_block.lang().filter(|language| !language.is_empty()) {
        row = row.child(
            div()
                .font_family(theme.font_family.clone())
                .text_size(theme.text_size(TextSize::Xs))
                .line_height(px(16.0))
                .text_color(theme.colors.fg_muted)
                .child(language),
        );
    }
    row.child(CopyButton::new("copy", code_block.code()))
        .into_any_element()
}

/// Highlighter for fenced code blocks using the current Ely syntax palette.
pub fn code_block_highlighter(palette: &PaletteSyntax) -> CodeHighlighter {
    let palette = palette.clone();
    Arc::new(move |block: &CodeBlock| {
        let source = block.code();
        let text: &str = &source;
        let lang = block.lang();
        let language = lang
            .as_deref()
            .and_then(syntax_fenced)
            .unwrap_or(&GENERIC_SYNTAX);
        let spans = lex_language(text, language);
        let next_is = |index: usize, mark: &str| {
            spans
                .get(index + 1)
                .is_some_and(|(range, _)| &text[range.clone()] == mark)
        };
        spans
            .iter()
            .enumerate()
            .map(|(index, (range, kind))| {
                let token = &text[range.clone()];
                let color = match kind {
                    Kind::Comment => palette.comment,
                    Kind::Text => palette.string,
                    Kind::Number => palette.number,
                    Kind::Word if language.keywords.contains(&token) => palette.keyword,
                    Kind::Word if language.constants.contains(&token) => palette.constant,
                    Kind::Word if next_is(index, "(") => palette.function,
                    Kind::Word if token.starts_with(char::is_uppercase) => palette.type_name,
                    Kind::Word => palette.variable,
                    Kind::Mark if "()[]{},.;".contains(token) => palette.punctuation,
                    Kind::Mark => palette.operator,
                };
                (
                    range.clone(),
                    HighlightStyle {
                        color: Some(color),
                        ..Default::default()
                    },
                )
            })
            .collect()
    })
}

const GENERIC_KEYWORDS: &[&str] = &[
    "as", "async", "await", "break", "case", "catch", "class", "const", "continue", "def", "do",
    "else", "enum", "export", "fn", "for", "from", "func", "function", "if", "impl", "import",
    "in", "let", "match", "mut", "new", "pub", "return", "static", "struct", "switch", "throw",
    "try", "type", "use", "var", "while", "yield", "SELECT", "FROM", "WHERE", "JOIN", "LEFT",
    "RIGHT", "INNER", "OUTER", "ON", "AND", "OR", "NOT", "AS", "GROUP", "BY", "ORDER", "HAVING",
    "LIMIT", "OFFSET", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE", "CREATE", "TABLE",
    "INDEX", "DROP", "ALTER", "DESC", "ASC", "DISTINCT", "UNION", "WITH", "CASE", "WHEN", "THEN",
    "ELSE", "END", "IS", "IN", "LIKE", "BETWEEN", "EXISTS", "INTERVAL",
];
const GENERIC_CONSTANTS: &[&str] = &[
    "false",
    "nil",
    "None",
    "null",
    "self",
    "this",
    "true",
    "undefined",
    "NULL",
    "TRUE",
    "FALSE",
];
const GENERIC_SYNTAX: LanguageSyntax = LanguageSyntax {
    comment: "//",
    word_comment: false,
    keywords: GENERIC_KEYWORDS,
    constants: GENERIC_CONSTANTS,
};

/// A small lexer matching Ely's code highlighting for fenced blocks.
fn lex_language(source: &str, syntax: &LanguageSyntax) -> Vec<(Range<usize>, Kind)> {
    let mut out = Vec::new();
    let mut chars = source.char_indices().peekable();
    while let Some((start, ch)) = chars.next() {
        let kind = match ch {
            '"' | '\'' | '`' => {
                let mut escaped = false;
                while let Some((_, next)) = chars.next_if(|(_, next)| *next != '\n') {
                    if escaped {
                        escaped = false;
                    } else if next == '\\' {
                        escaped = true;
                    } else if next == ch {
                        break;
                    }
                }
                Kind::Text
            }
            _ if source[start..].starts_with(syntax.comment)
                && (!syntax.word_comment
                    || source[..start]
                        .chars()
                        .next_back()
                        .is_none_or(char::is_whitespace)) =>
            {
                while chars.next_if(|(_, next)| *next != '\n').is_some() {}
                Kind::Comment
            }
            '0'..='9' => {
                while chars
                    .next_if(|(_, next)| next.is_ascii_alphanumeric() || matches!(next, '.' | '_'))
                    .is_some()
                {}
                Kind::Number
            }
            ch if ch.is_alphabetic() || ch == '_' || ch == '$' => {
                while chars
                    .next_if(|(_, next)| next.is_alphanumeric() || matches!(next, '_' | '$'))
                    .is_some()
                {}
                Kind::Word
            }
            ch if ch.is_whitespace() => continue,
            _ => Kind::Mark,
        };
        let end = chars.peek().map_or(source.len(), |(next, _)| *next);
        out.push((start..end, kind));
    }
    out
}

static MERMAID_PLUGIN: &str = "reptotics-mermaid";
static MATH_BLOCK_PLUGIN: &str = "reptotics-math-block";
static MATH_INLINE_PLUGIN: &str = "reptotics-math-inline";

struct MermaidPlugin;

impl MarkdownPlugin for MermaidPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        MERMAID_PLUGIN
    }

    fn parse(&self, node: &AstNode, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let AstNode::Code(code) = node else {
            return None;
        };
        if code.lang.as_deref() != Some("mermaid") {
            return None;
        }
        let source: SharedString = code.value.clone().into();
        let markdown = cx.node_source(node).unwrap_or(code.value.as_str());
        Some(
            MarkdownNode::new(MERMAID_PLUGIN, ())
                .text(source)
                .markdown(markdown.to_string()),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let source: SharedString = node.as_text().to_string().into();
        let id = element_id_for("doc-mermaid", node);
        div()
            .w_full()
            .py_2()
            .child(Diagram::new(id, source))
            .into_any_element()
    }
}

struct MathBlockPlugin;

impl MarkdownPlugin for MathBlockPlugin {
    fn is_block(&self) -> bool {
        true
    }

    fn name(&self) -> &str {
        MATH_BLOCK_PLUGIN
    }

    fn parse(&self, node: &AstNode, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let AstNode::Math(math) = node else {
            return None;
        };
        let source = math.value.trim().to_string();
        let markdown = cx.node_source(node).unwrap_or(math.value.as_str());
        Some(
            MarkdownNode::new(MATH_BLOCK_PLUGIN, ())
                .text(source)
                .markdown(markdown.to_string()),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let source = node.as_text();
        let id = element_id_for("doc-math-block", node);
        let rendered = match Latex::parse(id, source) {
            Ok(latex) => latex.display().into_any_element(),
            Err(error) => failed_math(source, &error, cx),
        };
        div()
            .flex()
            .justify_center()
            .py_2()
            .child(rendered)
            .into_any_element()
    }
}

struct MathInlinePlugin;

impl MarkdownPlugin for MathInlinePlugin {
    fn name(&self) -> &str {
        MATH_INLINE_PLUGIN
    }

    fn parse(&self, node: &AstNode, cx: &MarkdownParseContext<'_>) -> Option<MarkdownNode> {
        let AstNode::InlineMath(math) = node else {
            return None;
        };
        let markdown = cx.node_source(node).unwrap_or(math.value.as_str());
        Some(
            MarkdownNode::new(MATH_INLINE_PLUGIN, ())
                .text(math.value.clone())
                .markdown(markdown.to_string()),
        )
    }

    fn render(&self, node: &MarkdownNode, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let source = node.as_text();
        let id = element_id_for("doc-math-inline", node);
        match Latex::parse(id, source) {
            Ok(latex) => latex.size(TextSize::Base).into_any_element(),
            Err(error) => failed_math(source, &error, cx),
        }
    }
}

fn element_id_for(prefix: &str, node: &MarkdownNode) -> ElementId {
    match node.source_range() {
        Some(range) => ElementId::Name(SharedString::from(format!(
            "{prefix}-{}-{}",
            range.start, range.end
        ))),
        None => {
            let mut hasher = DefaultHasher::new();
            node.as_text().hash(&mut hasher);
            ElementId::Name(SharedString::from(format!(
                "{prefix}-{:x}",
                hasher.finish()
            )))
        }
    }
}

fn failed_math(source: &str, error: &MathError, cx: &App) -> AnyElement {
    let theme = cx.theme();
    let colors = &theme.colors;
    div()
        .flex_none()
        .px(px(4.0))
        .py(px(1.0))
        .rounded(theme.radius(Radius::Sm))
        .bg(colors.danger_subtle)
        .text_color(colors.danger)
        .text_size(theme.text_size(TextSize::Xs))
        .font_family(theme.mono_family.clone())
        .child(format!("{error}: {source}"))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ely_gpui_component::theme::Palette;

    #[test]
    fn headings_keep_outline_order_and_source_ranges() {
        let markdown = "# One\n\n> ## Quoted\n\n- ### Listed\n";
        let headings = headings(markdown);
        assert_eq!(headings.len(), 3);
        assert_eq!(headings[0].label.as_ref(), "One");
        assert_eq!(headings[0].depth, 0);
        assert!(markdown[headings[0].source.clone()].starts_with("# One"));
        assert_eq!(headings[1].label.as_ref(), "Quoted");
        assert_eq!(headings[1].depth, 1);
        assert!(markdown[headings[1].source.clone()].starts_with("## Quoted"));
        assert_eq!(headings[2].label.as_ref(), "Listed");
        assert_eq!(headings[2].depth, 2);
        assert!(markdown[headings[2].source.clone()].starts_with("### Listed"));
    }

    #[test]
    fn fragment_lookup_accepts_anchors_and_slug_duplicates() {
        let headings = vec![
            DocHeading {
                label: "Second section".into(),
                depth: 1,
                source: 10..25,
            },
            DocHeading {
                label: "Second section".into(),
                depth: 1,
                source: 30..45,
            },
        ];
        assert_eq!(
            heading_source_for_fragment(&headings, "heading-1"),
            Some(30..45)
        );
        assert_eq!(
            heading_source_for_fragment(&headings, "second-section-1"),
            Some(30..45)
        );
        assert_eq!(heading_source_for_fragment(&headings, "heading-2"), None);
    }

    #[test]
    fn relative_images_resolve_against_the_document_directory() {
        let base: Arc<Path> = Arc::from(Path::new("/tmp/project/docs"));
        let relative = SharedUri::from("images/arch%20plan.png?v=1#top");
        match image_source(&relative, &base) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(
                    path.as_ref(),
                    Path::new("/tmp/project/docs/images/arch plan.png")
                )
            }
            _ => panic!("unexpected relative image source"),
        }
        let file = SharedUri::from("file:///tmp/a%20b.png");
        match image_source(&file, &base) {
            ImageSource::Resource(Resource::Path(path)) => {
                assert_eq!(path.as_ref(), Path::new("/tmp/a b.png"))
            }
            _ => panic!("unexpected file image source"),
        }
        let web = SharedUri::from("https://example.com/a.png");
        match image_source(&web, &base) {
            ImageSource::Resource(Resource::Uri(uri)) => {
                assert_eq!(uri.to_string(), "https://example.com/a.png")
            }
            _ => panic!("unexpected web image source"),
        }
    }

    #[test]
    fn code_highlighter_uses_the_ely_syntax_palette() {
        let palette = Palette::light(false).syntax;
        let highlighter = code_block_highlighter(&palette);
        let block = CodeBlock::from_code("let value = 1;", Some("rust"));
        let styles = highlighter(&block);
        let text = block.code();
        let text: &str = &text;
        assert!(styles.iter().any(|(range, style)| {
            &text[range.clone()] == "let" && style.color == Some(palette.keyword)
        }));
        assert!(styles.iter().any(|(range, style)| {
            &text[range.clone()] == "1" && style.color == Some(palette.number)
        }));
    }

    #[test]
    fn find_matches_are_case_insensitive_and_ordered() {
        let text = "One fish, two Fish, red fish.";
        let matches = find_matches(text, "FISH");
        assert_eq!(matches, vec![4..8, 14..18, 24..28]);
        assert!(
            matches
                .iter()
                .all(|range| &text[range.clone()] == "fish" || &text[range.clone()] == "Fish")
        );
        assert!(find_matches(text, "cat").is_empty());
        assert!(find_matches(text, "").is_empty());
    }

    #[test]
    fn find_matches_keep_original_offsets_for_unfolded_characters() {
        let text = "Über alles, über alles";
        let matches = find_matches(text, "ÜBER");
        assert_eq!(matches.len(), 2);
        assert_eq!(&text[matches[0].clone()], "Über");
        assert_eq!(&text[matches[1].clone()], "über");
    }

    #[test]
    fn find_matches_are_non_overlapping() {
        assert_eq!(find_matches("aaaa", "aa"), vec![0..2, 2..4]);
    }

    #[test]
    fn find_query_prefills_only_single_line_selections() {
        assert_eq!(find_query_from_selection("  needle \n"), "needle");
        assert_eq!(find_query_from_selection("line one\nline two"), "");
        assert_eq!(find_query_from_selection("   "), "");
        assert_eq!(find_query_from_selection(""), "");
    }

    #[test]
    fn find_current_after_change_keeps_a_surviving_match_and_resets_a_lost_one() {
        let matches = vec![2..6, 10..14, 20..24];
        assert_eq!(
            find_current_after_change(Some(&(10..14)), &matches),
            (1, None)
        );
        assert_eq!(
            find_current_after_change(Some(&(99..103)), &matches),
            (0, Some(2..6))
        );
        assert_eq!(find_current_after_change(None, &matches), (0, Some(2..6)));
        assert_eq!(find_current_after_change(Some(&(2..6)), &[]), (0, None));
    }
}
