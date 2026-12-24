//! Native Renderizr entry point and command-line arguments.

use std::{env, path::PathBuf};

use anyhow::{Context as _, Result, anyhow, bail};
use ely_gpui_component::{
    Assets,
    theme::{Mode, Theme},
};
use gpui::AppContext as _;
use gpui_platform::application;

use renderizr::{
    app::{AppPage, RenderizrApp, StartupOptions, bind_keys, window_options},
    config::{self, ThemeMode, UserSettings},
};

const USAGE: &str = "\
Renderizr — native GPUI viewer for Structurizr workspaces

USAGE:
    renderizr [PROJECT_DIR] [OPTIONS]

OPTIONS:
    -w, --structurizr-workspace <file>        Open this workspace JSON or DSL file
    -p, --page <dashboard|diagrams|docs|adrs>  Open on this page
        --view <key>                          Open this view on the diagrams page
        --edit                                Open the editable view in layout edit mode
        --theme <light|dark>                  Start in light or dark mode
    -h, --help                                Print this help
    -V, --version                             Print the version

Without PROJECT_DIR, Renderizr opens the project wizard.
Renderizr reads user settings from the XDG config home; --theme overrides the file.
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

    let settings = match config::load() {
        Ok(settings) => settings,
        Err(error) => {
            log::warn!("Ignoring user settings: {error:#}");
            eprintln!("renderizr: ignoring user settings: {error:#}");
            UserSettings::default()
        }
    };
    let dark = settings.effective_theme(parsed.theme).is_dark();
    let startup = StartupOptions {
        project: parsed.project,
        workspace: parsed.workspace,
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
        bind_keys(cx);
        Theme::set_mode_now(if dark { Mode::Dark } else { Mode::Light }, cx);
        let options = window_options(cx);
        let opened = cx.open_window(options, |window, cx| {
            cx.new(|cx| RenderizrApp::new(startup.clone(), window, cx))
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
    project: Option<PathBuf>,
    workspace: Option<PathBuf>,
    page: Option<AppPage>,
    view: Option<String>,
    edit: bool,
    theme: Option<ThemeMode>,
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
            "-w" | "--structurizr-workspace" => {
                parsed.workspace = Some(PathBuf::from(
                    args.next()
                        .with_context(|| format!("{arg} needs a workspace file"))?,
                ));
            }
            "-p" | "--page" => {
                let value = args.next().with_context(|| {
                    format!("{arg} needs a page: dashboard, diagrams, docs or adrs")
                })?;
                parsed.page = Some(AppPage::from_slug(&value).ok_or_else(|| {
                    anyhow!("Unknown page {value}; use dashboard, diagrams, docs or adrs")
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
                    "light" => ThemeMode::Light,
                    "dark" => ThemeMode::Dark,
                    other => bail!("Unknown theme {other}; use light or dark"),
                });
            }
            other if other.starts_with('-') => bail!("Unknown flag {other}\n\n{USAGE}"),
            other => {
                if parsed.project.is_some() {
                    bail!("Expected one project directory, got another: {other}");
                }
                parsed.project = Some(PathBuf::from(other));
            }
        }
    }
    Ok(parsed)
}
