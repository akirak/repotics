//! Native Repotics entry point and command-line arguments.

use std::{env, path::PathBuf};

use anyhow::{Context as _, Result, anyhow, bail};
use ely_gpui_component::{
    Assets,
    theme::{Mode, Theme},
};
use gpui::AppContext as _;
use gpui_platform::application;

use repotics::{
    app::{RepoticsApp, StartupOptions, StartupPage, bind_keys, window_options},
    config::{self, ThemeMode, UserSettings},
    instance,
};

const USAGE: &str = "\
Repotics — bring engineering principles to indie projects

USAGE:
    repotics [PROJECT_DIR] [OPTIONS]

OPTIONS:
    -w, --structurizr-workspace <file>        Open this workspace JSON or DSL file
    -p, --page <dashboard|diagrams|docs|adrs|linear>  Open on this page
        --view <key>                          Open this view on the C4 page
        --edit                                Open the editable view in layout edit mode
        --theme <light|dark>                  Start in light or dark mode
    -h, --help                                Print this help
    -V, --version                             Print the version

Without PROJECT_DIR, Repotics opens the project wizard.
Repotics reads user settings from the XDG config home; --theme overrides the file.
";

fn main() -> Result<()> {
    let parsed = parse_args()?;
    if parsed.help {
        print!("{USAGE}");
        return Ok(());
    }
    if parsed.version {
        println!("repotics {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

    let startup_instance = match instance::prepare_startup(parsed.project.as_deref()) {
        Ok(instance::StartupOutcome::Open(instance)) => instance,
        Ok(instance::StartupOutcome::HandedOff) => return Ok(()),
        Err(message) => bail!("{message}"),
    };
    let mut startup_instance = Some(startup_instance);

    let settings = match config::load() {
        Ok(settings) => settings,
        Err(error) => {
            log::warn!("Ignoring user settings: {error:#}");
            eprintln!("repotics: ignoring user settings: {error:#}");
            UserSettings::default()
        }
    };
    let dark = settings.effective_theme(parsed.theme).is_dark();
    let editor = settings.effective_editor(env::var("EDITOR").ok().as_deref());
    let startup = StartupOptions {
        project: parsed.project,
        workspace: parsed.workspace,
        page: parsed.page,
        view: parsed.view,
        edit: parsed.edit,
        dark,
        editor,
    };

    application().with_assets(Assets).run(move |cx| {
        if let Err(error) = ely_gpui_component::init(cx) {
            eprintln!("repotics: Ely failed to start: {error:#}");
            cx.quit();
            return;
        }
        gpui_kit::init(cx);
        bind_keys(cx);
        Theme::set_mode_now(if dark { Mode::Dark } else { Mode::Light }, cx);
        let options = window_options(cx);
        let opened = cx.open_window(options, |window, cx| {
            let instance = startup_instance.take().expect("startup instance");
            cx.new(|cx| RepoticsApp::new(startup.clone(), instance, window, cx))
        });
        if let Err(error) = opened {
            log::error!("repotics: could not open window: {error:#}");
            eprintln!("repotics: could not open window: {error:#}");
            cx.quit();
        }
    });

    Ok(())
}

#[derive(Default)]
struct ParsedArgs {
    project: Option<PathBuf>,
    workspace: Option<PathBuf>,
    page: Option<StartupPage>,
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
                    format!("{arg} needs a page: dashboard, diagrams, docs, adrs or linear")
                })?;
                parsed.page = Some(StartupPage::from_slug(&value).ok_or_else(|| {
                    anyhow!("Unknown page {value}; use dashboard, diagrams, docs, adrs or linear")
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
