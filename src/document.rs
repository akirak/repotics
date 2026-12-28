//! Markdown front matter, title, body and filename helpers shared by workspace and project documents.

use std::path::Path;

use ely_gpui_component::documents::{markdown_tree, mdast};

/// Flat scalar metadata read from leading Markdown front matter.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct FrontMatter {
    pub title: Option<String>,
    pub status: Option<String>,
    pub date: Option<String>,
    pub adr: Option<String>,
}

/// Resolved document title, rendered body and front matter.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocumentParts {
    pub title: String,
    pub body: String,
    pub front_matter: FrontMatter,
}

pub(crate) fn filename_title(filename: &str) -> String {
    let stem = filename.rsplit('/').next().unwrap_or(filename);
    let stem = if let Some((base, extension)) = stem.rsplit_once('.') {
        if extension.eq_ignore_ascii_case("md") {
            base
        } else {
            stem
        }
    } else {
        stem
    };
    let stem =
        stem.trim_start_matches(|character: char| character.is_ascii_digit() || character == '-');
    if stem.is_empty() {
        filename.to_string()
    } else {
        stem.replace(['-', '_'], " ")
    }
}

/// Resolves a Markdown document using workspace, front matter, H1 and filename title precedence.
pub(crate) fn parse_document(
    markdown: &str,
    workspace_title: Option<&str>,
    filename_fallback: &str,
) -> DocumentParts {
    let (front_matter, without_front_matter) = parse_front_matter(markdown);
    let (heading, body) = match split_first_h1(&without_front_matter) {
        Some((title, body)) => (Some(title), body),
        None => (None, without_front_matter),
    };
    let title = workspace_title
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .map(str::to_string)
        .or_else(|| {
            front_matter
                .title
                .as_deref()
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_string)
        })
        .or(heading)
        .unwrap_or_else(|| filename_title(filename_fallback));
    DocumentParts {
        title,
        body,
        front_matter,
    }
}

pub(crate) fn parse_front_matter(markdown: &str) -> (FrontMatter, String) {
    let without_bom = markdown.strip_prefix('\u{feff}').unwrap_or(markdown);
    let (first_line, rest) = match without_bom.split_once('\n') {
        Some((line, rest)) => (line.trim_end_matches('\r'), rest),
        None => (without_bom.trim_end_matches('\r'), ""),
    };
    if first_line.trim_end() != "---" {
        return (FrontMatter::default(), markdown.to_string());
    }
    let mut metadata = FrontMatter::default();
    let mut offset = 0;
    let mut closing_end = None;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let text = line.trim_end_matches(['\r', '\n']);
        if text.trim_end() == "---" {
            closing_end = Some(offset);
            break;
        }
        let Some((key, value)) = text.split_once(':') else {
            continue;
        };
        let value = unquote(value.trim());
        if value.is_empty() {
            continue;
        }
        match key.trim().to_ascii_lowercase().as_str() {
            "title" => metadata.title = Some(value.to_string()),
            "status" => metadata.status = Some(value.to_string()),
            "date" => metadata.date = Some(value.to_string()),
            "adr" => metadata.adr = Some(value.to_string()),
            _ => {}
        }
    }
    let Some(closing_end) = closing_end else {
        return (FrontMatter::default(), markdown.to_string());
    };
    (metadata, rest[closing_end..].to_string())
}

fn unquote(value: &str) -> &str {
    let bytes = value.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        &value[1..value.len() - 1]
    } else {
        value
    }
}

fn split_first_h1(markdown: &str) -> Option<(String, String)> {
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let without_newline = line.trim_end_matches(['\r', '\n']);
        let trimmed = without_newline.trim();
        if let Some(title) = trimmed.strip_prefix("# ") {
            let title = title.trim();
            if !title.is_empty() {
                let before = &markdown[..offset];
                let after = &markdown[offset + line.len()..];
                let body = if before.is_empty() {
                    after.trim_start_matches('\n').to_string()
                } else if let Some(rest) = after.strip_prefix('\n') {
                    format!("{before}{rest}")
                } else {
                    format!("{before}{after}")
                };
                return Some((title.to_string(), body));
            }
        }
        offset += line.len();
    }
    None
}

/// Keeps ely-documents from panicking over a link reference definition that
/// pulldown-cmark leaves inside a preceding list's span.
pub(crate) fn renderable_markdown(markdown: String) -> String {
    let tree = markdown_tree(&markdown);
    let mut insert_at = Vec::new();
    collect_list_definitions(&tree, &mut insert_at);
    if insert_at.is_empty() {
        return markdown;
    }
    insert_at.sort_unstable();
    insert_at.dedup();
    let mut out = String::with_capacity(markdown.len() + insert_at.len() * 2);
    let mut from = 0;
    for at in insert_at {
        if at < from || at > markdown.len() {
            continue;
        }
        out.push_str(&markdown[from..at]);
        let rest = &markdown[at..];
        out.push_str(if rest.starts_with("\r\n") {
            "\r\n"
        } else if rest.starts_with('\n') {
            "\n"
        } else if rest.starts_with('\r') {
            "\r"
        } else {
            "\n"
        });
        from = at;
    }
    out.push_str(&markdown[from..]);
    out
}

fn collect_list_definitions(node: &mdast::Node, out: &mut Vec<usize>) {
    if let mdast::Node::List(list) = node {
        for child in &list.children {
            if let mdast::Node::Definition(definition) = child {
                out.push(definition.position.end);
            }
        }
    }
    if let Some(children) = node.children() {
        for child in children {
            collect_list_definitions(child, out);
        }
    }
}

pub(crate) fn adr_number(filename: &str) -> Option<String> {
    let name = Path::new(filename).file_name()?.to_str()?;
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn front_matter_and_first_h1_are_removed_and_metadata_is_read() {
        let parts = parse_document(
            "---\ntitle: \"Front title\"\nstatus: Accepted\ndate: 2026-12-26\nadr: 7\nunknown: x\n---\n# Heading\n\nBody",
            None,
            "0001-file.md",
        );
        assert_eq!(parts.title, "Front title");
        assert_eq!(parts.body, "Body");
        assert_eq!(parts.front_matter.title.as_deref(), Some("Front title"));
        assert_eq!(parts.front_matter.status.as_deref(), Some("Accepted"));
        assert_eq!(parts.front_matter.date.as_deref(), Some("2026-12-26"));
        assert_eq!(parts.front_matter.adr.as_deref(), Some("7"));
    }

    #[test]
    fn workspace_title_beats_front_matter_h1_and_filename() {
        let parts = parse_document(
            "---\ntitle: Front\n---\nIntro\n\n# Heading\n\nBody",
            Some("Workspace title"),
            "0001-title.md",
        );
        assert_eq!(parts.title, "Workspace title");
        assert_eq!(parts.body, "Intro\n\nBody");
    }

    #[test]
    fn first_h1_beats_filename_and_unterminated_front_matter_stays_body() {
        let parts = parse_document("Intro\n\n# Title\n\nBody", None, "0001-title.md");
        assert_eq!(parts.title, "Title");
        assert_eq!(parts.body, "Intro\n\nBody");

        let parts = parse_document("---\ntitle: Broken", None, "0001-title.md");
        assert_eq!(parts.title, "title");
        assert_eq!(parts.body, "---\ntitle: Broken");
        assert_eq!(parts.front_matter, FrontMatter::default());

        let parts = parse_document("## Only second\nBody", Some(""), "0001-title.md");
        assert_eq!(parts.title, "title");
        assert_eq!(parts.body, "## Only second\nBody");
        assert_eq!(adr_number("docs/adr/0001-title.md"), Some("0001".into()));
        assert_eq!(adr_number("README.md"), None);
    }

    #[test]
    fn renderable_markdown_separates_definitions_swallowed_by_a_list() {
        let markdown = "- item\n\n[unreleased]: https://github.com/0xff-ai/ael/compare/v0.3.0...HEAD\n[0.3.0]: https://example.com\n";
        assert_eq!(
            renderable_markdown(markdown.to_string()),
            "- item\n\n[unreleased]: https://github.com/0xff-ai/ael/compare/v0.3.0...HEAD\n\n[0.3.0]: https://example.com\n"
        );
        assert_eq!(
            renderable_markdown(
                "- item\r\n\r\n[unreleased]: https://example.com\r\n[0.3.0]: https://example.com\r\n"
                    .to_string()
            ),
            "- item\r\n\r\n[unreleased]: https://example.com\r\n\r\n[0.3.0]: https://example.com\r\n"
        );
        for unchanged in [
            "# Title\n\n- item\n\n[unreleased]: https://example.com\n",
            "- [site]: https://ely.dev\n- [pic]: a.png\n",
        ] {
            assert_eq!(renderable_markdown(unchanged.to_string()), unchanged);
        }
    }
}
