//! Structurizr style resolution for native diagram elements and relationships.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::model::{LoadedWorkspace, ModelElement, ModelRelationship};

include!(concat!(env!("OUT_DIR"), "/builtin_themes.rs"));

/// The `elements` and `relationships` style lists of a theme or workspace.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ThemeStyles {
    #[serde(default)]
    pub elements: Vec<StyleDefinition>,
    #[serde(default)]
    pub relationships: Vec<StyleDefinition>,
}

/// One Structurizr style rule keyed by tag.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StyleDefinition {
    #[serde(default)]
    pub tag: String,
    #[serde(default)]
    pub color_scheme: Option<String>,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub stroke: Option<String>,
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub border: Option<String>,
    #[serde(default)]
    pub dashed: Option<bool>,
    #[serde(default)]
    pub style: Option<String>,
    #[serde(default)]
    pub thickness: Option<f64>,
    #[serde(default)]
    pub opacity: Option<f64>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
}

/// The resolved look of one diagram node.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementVisual {
    pub background: u32,
    pub foreground: u32,
    pub border: u32,
    pub shape: String,
}

/// The resolved look of one diagram relationship.
#[derive(Debug, Clone, PartialEq)]
pub struct RelationshipVisual {
    pub color: u32,
}

/// Resolves tag styles in the active light or dark color scheme.
pub struct StyleResolver {
    element_styles: Vec<StyleDefinition>,
    relationship_styles: Vec<StyleDefinition>,
    dark: bool,
}

impl StyleResolver {
    /// Builds a resolver from loaded themes and the workspace's own styles.
    pub fn new(loaded: &LoadedWorkspace, dark: bool) -> Self {
        let scheme = if dark { "Dark" } else { "Light" };
        let mut element_styles = Vec::new();
        let mut relationship_styles = Vec::new();
        for theme in loaded
            .themes
            .iter()
            .chain(std::iter::once(&loaded.own_styles))
        {
            for style in &theme.elements {
                if scheme_matches(style.color_scheme.as_deref(), scheme) {
                    element_styles.push(style.clone());
                }
            }
            for style in &theme.relationships {
                if scheme_matches(style.color_scheme.as_deref(), scheme) {
                    relationship_styles.push(style.clone());
                }
            }
        }
        Self {
            element_styles,
            relationship_styles,
            dark,
        }
    }

    /// Resolves a model element's fill, text, border and shape.
    pub fn element(&self, element: &ModelElement) -> ElementVisual {
        let (default_bg, default_fg) = if self.dark {
            (0x111111, 0xcccccc)
        } else {
            (0xffffff, 0x444444)
        };
        let mut background = default_bg;
        let mut foreground = default_fg;
        let mut stroke = None;
        let mut shape = String::from("Box");
        let (mut bg_set, mut fg_set) = (false, false);
        for style in &self.element_styles {
            if !element.has_tag(&style.tag) {
                continue;
            }
            if let Some(value) = style.background.as_deref().and_then(parse_color) {
                background = value;
                bg_set = true;
            }
            if let Some(value) = style.color.as_deref().and_then(parse_color) {
                foreground = value;
                fg_set = true;
            }
            if let Some(value) = style.stroke.as_deref().and_then(parse_color) {
                stroke = Some(value);
            }
            if let Some(value) = style.shape.as_deref() {
                shape = value.to_string();
            }
        }
        if bg_set && !fg_set {
            foreground = readable_text(background);
        }
        let border = stroke.unwrap_or_else(|| shade(background, -10));
        ElementVisual {
            background,
            foreground,
            border,
            shape,
        }
    }

    /// Resolves a relationship's line and label color.
    pub fn relationship(&self, relationship: &ModelRelationship) -> RelationshipVisual {
        let mut color = if self.dark { 0xcccccc } else { 0x444444 };
        for style in &self.relationship_styles {
            if !relationship.has_tag(&style.tag) {
                continue;
            }
            if let Some(value) = style
                .color
                .as_deref()
                .or(style.stroke.as_deref())
                .and_then(parse_color)
            {
                color = value;
            }
        }
        RelationshipVisual { color }
    }
}

fn scheme_matches(style_scheme: Option<&str>, active: &str) -> bool {
    style_scheme.is_none_or(|value| value.eq_ignore_ascii_case(active))
}

/// Loads a hosted theme by URL basename from disk or the bundled themes.
pub fn load_theme(url: &str, workspace_path: &Path) -> Option<ThemeStyles> {
    let filename = url
        .split(['/', '\\'])
        .next_back()
        .filter(|name| !name.is_empty())?;

    if let Some(text) = read_theme_from_disk(filename, workspace_path)
        && let Ok(styles) = serde_json::from_str(&text)
    {
        return Some(styles);
    }

    let builtin = BUILTIN_THEMES
        .iter()
        .find(|(name, _)| *name == filename)
        .or_else(|| {
            filename
                .to_ascii_lowercase()
                .contains("aws")
                .then(|| {
                    BUILTIN_THEMES
                        .iter()
                        .find(|(name, _)| name.starts_with("aws-"))
                })
                .flatten()
        })?;
    serde_json::from_str(builtin.1).ok()
}

/// Parses a loaded workspace's hosted theme URLs and own styles.
pub fn load_workspace_styles(
    urls: &[String],
    own: ThemeStyles,
    workspace_path: &Path,
) -> (Vec<ThemeStyles>, ThemeStyles) {
    let themes = urls
        .iter()
        .filter_map(|url| load_theme(url, workspace_path))
        .collect();
    (themes, own)
}

fn read_theme_from_disk(filename: &str, workspace_path: &Path) -> Option<String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(dir) = std::env::var("RENDERIZR_THEMES_DIR") {
        roots.push(PathBuf::from(dir));
    }
    if let Some(dir) = workspace_path.parent() {
        roots.push(dir.join("themes"));
        if let Some(parent) = dir.parent() {
            roots.push(parent.join("themes"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        roots.push(cwd.join("themes"));
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        roots.push(dir.join("themes"));
        if let Some(parent) = dir.parent() {
            roots.push(parent.join("themes"));
        }
    }
    roots
        .into_iter()
        .find_map(|root| std::fs::read_to_string(root.join(filename)).ok())
}

/// Parses `#rgb`, `#rrggbb`, `#rrggbbaa` and common names into `0xRRGGBB`.
pub fn parse_color(value: &str) -> Option<u32> {
    let value = value.trim();
    if let Some(hex) = value.strip_prefix('#') {
        let digits = hex.len();
        if digits == 3 {
            let r = u8::from_str_radix(&hex[0..1], 16).ok()?;
            let g = u8::from_str_radix(&hex[1..2], 16).ok()?;
            let b = u8::from_str_radix(&hex[2..3], 16).ok()?;
            return Some(u32::from(r) * 0x110000 + u32::from(g) * 0x1100 + u32::from(b) * 0x11);
        }
        if digits == 6 || digits == 8 {
            let rgb = u32::from_str_radix(&hex[0..6], 16).ok()?;
            return Some(rgb & 0x00ff_ffff);
        }
        return None;
    }
    let named = match value.to_ascii_lowercase().as_str() {
        "black" => 0x000000,
        "white" => 0xffffff,
        "red" => 0xff0000,
        "green" => 0x008000,
        "lime" => 0x00ff00,
        "blue" => 0x0000ff,
        "yellow" => 0xffff00,
        "orange" => 0xffa500,
        "purple" => 0x800080,
        "gray" | "grey" => 0x808080,
        "silver" => 0xc0c0c0,
        "navy" => 0x000080,
        "teal" => 0x008080,
        "maroon" => 0x800000,
        "olive" => 0x808000,
        "aqua" | "cyan" => 0x00ffff,
        "fuchsia" | "magenta" => 0xff00ff,
        _ => return None,
    };
    Some(named)
}

/// Lightens (`percent > 0`) or darkens (`percent < 0`) a color.
pub fn shade(color: u32, percent: i32) -> u32 {
    let p = (percent.unsigned_abs().min(90) as f32) / 100.0;
    let target = if percent < 0 { 0.0 } else { 255.0 };
    let channel = |shift: u32| {
        let c = ((color >> shift) & 0xff) as f32;
        ((target - c) * p + c).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn readable_text(background: u32) -> u32 {
    let r = ((background >> 16) & 0xff) as f32 / 255.0;
    let g = ((background >> 8) & 0xff) as f32 / 255.0;
    let b = (background & 0xff) as f32 / 255.0;
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    if luminance > 0.55 { 0x181613 } else { 0xffffff }
}
