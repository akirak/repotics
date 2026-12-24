//! Markdown title, body and filename helpers shared by workspace and project documents.

use std::path::Path;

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

pub(crate) fn without_leading_heading(markdown: &str) -> String {
    let trimmed = markdown.trim_start();
    let Some((line, rest)) = trimmed.split_once('\n') else {
        return if trimmed.starts_with("# ") {
            String::new()
        } else {
            trimmed.to_string()
        };
    };
    if line.starts_with("# ") && line.trim().len() > 2 {
        rest.trim_start_matches('\n').to_string()
    } else {
        trimmed.to_string()
    }
}

/// The title and rendered body of a project document: first H1, fallback filename.
pub(crate) fn project_document_parts(markdown: &str, filename: &str) -> (String, String) {
    match split_first_h1(markdown) {
        Some((title, body)) => (title, body),
        None => (filename_title(filename), markdown.to_string()),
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

pub(crate) fn adr_number(filename: &str) -> Option<String> {
    let name = Path::new(filename).file_name()?.to_str()?;
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    (!digits.is_empty()).then_some(digits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_documents_use_first_h1_fallback_filename_and_number_prefix() {
        assert_eq!(
            project_document_parts("Intro\n\n# Title\n\nBody", "0001-title.md"),
            ("Title".to_string(), "Intro\n\nBody".to_string())
        );
        assert_eq!(
            project_document_parts("## Only second\nBody", "0001-title.md"),
            ("title".to_string(), "## Only second\nBody".to_string())
        );
        assert_eq!(adr_number("docs/adr/0001-title.md"), Some("0001".into()));
        assert_eq!(adr_number("README.md"), None);
    }
}
