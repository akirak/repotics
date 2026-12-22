//! Native Renderizr entry point and command-line arguments.

use std::{env, path::PathBuf};

use anyhow::{Context as _, Result, anyhow, bail};
use ely_gpui_component::{
    Assets,
    theme::{Mode, Theme},
};
use gpui::AppContext as _;
use gpui_platform::application;

use renderizr::app::{AppPage, RenderizrApp, StartupOptions, window_options};

const USAGE: &str = "\
Renderizr — native GPUI viewer for Structurizr workspaces

USAGE:
    renderizr [workspace.json] [OPTIONS]

OPTIONS:
    -p, --page <diagrams|docs|adrs>    Open on this page
        --view <key>                  Open this view on the diagrams page
        --edit                        Open the editable view in layout edit mode
        --theme <light|dark>          Start in light or dark mode
    -h, --help                        Print this help
    -V, --version                     Print the version
";

fn main() -> Result<()> {
    let parsed = parse_args()?;
    if parsed.help {
        print!("{USAGE}");
        return Ok(());
    }
    if parsed.version {
        println!("renderizr {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let path = parsed.path.unwrap_or_else(default_workspace);
    let dark = parsed.theme == Some(true);
    let startup = StartupOptions {
        page: parsed.page,
        view: parsed.view,
        edit: parsed.edit,
        dark,
    };

    application().with_assets(Assets).run(move |cx| {
        if let Err(error) = ely_gpui_component::init(cx) {
            eprintln!("renderizr: Ely failed to start: {error:#}");
            cx.quit();
            return;
        }
        Theme::set_mode_now(if dark { Mode::Dark } else { Mode::Light }, cx);
        let options = window_options(cx);
        let opened = cx.open_window(options, |window, cx| {
            cx.new(|cx| RenderizrApp::new(path.clone(), startup.clone(), window, cx))
        });
        if let Err(error) = opened {
            log::error!("renderizr: could not open window: {error:#}");
            eprintln!("renderizr: could not open window: {error:#}");
            cx.quit();
        }
    });
    Ok(())
}

#[derive(Default)]
struct ParsedArgs {
    path: Option<PathBuf>,
    page: Option<AppPage>,
    view: Option<String>,
    edit: bool,
    theme: Option<bool>,
    help: bool,
    version: bool,
}

fn parse_args() -> Result<ParsedArgs> {
    let mut parsed = ParsedArgs::default();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "-h" | "--help" => parsed.help = true,
            "-V" | "--version" => parsed.version = true,
            "--edit" => parsed.edit = true,
            "-p" | "--page" => {
                let value = args
                    .next()
                    .with_context(|| format!("{arg} needs a page: diagrams, docs or adrs"))?;
                parsed.page =
                    Some(AppPage::from_slug(&value).ok_or_else(|| {
                        anyhow!("Unknown page {value}; use diagrams, docs or adrs")
                    })?);
            }
            "--view" | "-v" => {
                parsed.view = Some(
                    args.next()
                        .with_context(|| format!("{arg} needs a view key"))?,
                );
            }
            "--theme" => {
                let value = args
                    .next()
                    .with_context(|| format!("{arg} needs light or dark"))?;
                parsed.theme = Some(match value.as_str() {
                    "light" => false,
                    "dark" => true,
                    other => bail!("Unknown theme {other}; use light or dark"),
                });
            }
            other if other.starts_with('-') => bail!("Unknown flag {other}\n\n{USAGE}"),
            other => {
                if parsed.path.is_some() {
                    bail!("Expected one workspace, got another: {other}");
                }
                parsed.path = Some(PathBuf::from(other));
            }
        }
    }
    Ok(parsed)
}

fn default_workspace() -> PathBuf {
    for candidate in ["architecture/workspace.json", "workspace.json"] {
        let path = PathBuf::from(candidate);
        if path.is_file() {
            return path;
        }
    }
    PathBuf::from("architecture/workspace.json")
}
