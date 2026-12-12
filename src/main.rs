// ─────────────────────────────────────────────────────────────────────────────
// main.rs — arranca todo el show: terminal, loop principal, renders y modales
// ─────────────────────────────────────────────────────────────────────────────

#![allow(
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::should_implement_trait,
    clippy::needless_range_loop,
    clippy::unnecessary_sort_by,
    clippy::redundant_pattern_matching,
    clippy::if_same_then_else
)]

use anyhow::{Result, anyhow};
use crossterm::{
    event::{
        self, DisableBracketedPaste, DisableMouseCapture, EnableBracketedPaste,
        EnableMouseCapture, Event,
    },
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    Terminal,
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, List, ListItem, Paragraph},
};
use std::io;

use questline::app::App;
use questline::database;
use questline::screens;
use questline::screens::ActiveScreen;
use questline::storage;
// Centra un rect en la pantalla con altura fija — los modales lo usan para no sobrepasar el tamaño
pub fn centered_rect_fixed_height(
    percent_x: u16,
    height_lines: u16,
    r: ratatui::layout::Rect,
) -> ratatui::layout::Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(r.height.saturating_sub(height_lines) / 2),
            Constraint::Length(height_lines),
            Constraint::Length(r.height.saturating_sub(height_lines) / 2),
        ])
        .split(r);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

// Renderiza celebraciones animadas con capas de color para mantenerlas legibles en cualquier terminal.
fn celebration_art_lines(ascii_art: &str, ticks: usize) -> Vec<Line<'static>> {
    let frame = (ticks / 5) % 4;
    let gold = Style::default()
        .fg(Color::Rgb(255, 213, 92))
        .add_modifier(Modifier::BOLD);
    let amber = Style::default()
        .fg(Color::Rgb(242, 156, 48))
        .add_modifier(Modifier::BOLD);
    let orange = Style::default()
        .fg(Color::Rgb(239, 95, 39))
        .add_modifier(Modifier::BOLD);
    let red = Style::default()
        .fg(Color::Rgb(218, 55, 42))
        .add_modifier(Modifier::BOLD);
    let green = Style::default()
        .fg(Color::Rgb(84, 180, 92))
        .add_modifier(Modifier::BOLD);
    let lime = Style::default()
        .fg(Color::Rgb(169, 226, 111))
        .add_modifier(Modifier::BOLD);
    let cyan = Style::default()
        .fg(Color::Rgb(85, 214, 217))
        .add_modifier(Modifier::BOLD);
    let purple = Style::default()
        .fg(Color::Rgb(178, 121, 216))
        .add_modifier(Modifier::BOLD);
    let wood = Style::default()
        .fg(Color::Rgb(138, 82, 42))
        .add_modifier(Modifier::BOLD);
    let muted = Style::default().fg(Color::Rgb(105, 100, 110));

    if ascii_art.contains("LEVEL") {
        let sparks = match frame {
            0 => ("   *        *   ", "      +    +     "),
            1 => ("      *  *      ", "   +        +   "),
            2 => (" *            * ", "     +    +      "),
            _ => ("    *      *    ", "  +          +  "),
        };
        return vec![
            Line::from(Span::styled(sparks.0, gold)),
            Line::from(vec![
                Span::raw("        "),
                Span::styled("/\\", gold),
                Span::raw("        "),
            ]),
            Line::from(vec![
                Span::raw("       "),
                Span::styled("/  \\", amber),
                Span::raw("       "),
            ]),
            Line::from(vec![
                Span::raw("      "),
                Span::styled("/ /\\ \\", orange),
                Span::raw("      "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("/_/  \\_\\", red),
                Span::raw("     "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("|", gold),
                Span::styled(" LEVEL ", cyan),
                Span::styled("|", gold),
                Span::raw("     "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("| ", gold),
                Span::styled(" UP! ", purple),
                Span::styled(" |", gold),
                Span::raw("     "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("|______|", amber),
                Span::raw("     "),
            ]),
            Line::from(Span::styled(sparks.1, cyan)),
        ];
    }

    if ascii_art.contains("QOQO") {
        let glint = match frame {
            0 => ("        *        ", "    .oOQOQOo.    "),
            1 => ("     *      *    ", "   .oQOQOQOQo.   "),
            2 => ("   *          *  ", "  .oOQOQOQOQOo.  "),
            _ => ("      *    *     ", "   .oQOQOQOQo.   "),
        };
        return vec![
            Line::from(Span::styled(glint.0, gold)),
            Line::from(vec![
                Span::raw("       "),
                Span::styled(".ooo.", lime),
                Span::raw("       "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled(".o", green),
                Span::styled("QOOPQ", lime),
                Span::styled("o.", green),
                Span::raw("     "),
            ]),
            Line::from(Span::styled(glint.1, lime)),
            Line::from(vec![
                Span::raw("  "),
                Span::styled(".o", green),
                Span::styled("QOQOQOQOQ", lime),
                Span::styled("o.", green),
                Span::raw("  "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("|||", wood),
                Span::raw(" "),
                Span::styled("|||", wood),
                Span::raw("     "),
            ]),
            Line::from(vec![
                Span::raw("     "),
                Span::styled("|||", wood),
                Span::raw(" "),
                Span::styled("|||", wood),
                Span::raw("     "),
            ]),
            Line::from(vec![
                Span::raw("    "),
                Span::styled("===", muted),
                Span::styled("\\___/", wood),
                Span::styled("===", muted),
                Span::raw("    "),
            ]),
        ];
    }

    if ascii_art.contains("\\  V") {
        let plume = match frame {
            0 => ("    (  )   (  )    ", "     \\  \\ /  /     "),
            1 => ("     ( )  ( )      ", "      \\  V  /      "),
            2 => ("   (   ) (   )     ", "    \\   \\ /   /    "),
            _ => ("      (  ) (  )    ", "     \\  \\ /  /     "),
        };
        return vec![
            Line::from(Span::styled(plume.0, orange)),
            Line::from(Span::styled(plume.1, amber)),
            Line::from(vec![
                Span::raw("       "),
                Span::styled("\\  V  /", gold),
                Span::raw("       "),
            ]),
            Line::from(vec![
                Span::raw("        "),
                Span::styled(")   (", red),
                Span::raw("        "),
            ]),
            Line::from(vec![
                Span::raw("       "),
                Span::styled("/ / \\ \\", orange),
                Span::raw("       "),
            ]),
            Line::from(vec![
                Span::raw("      "),
                Span::styled("(_______)", amber),
                Span::raw("      "),
            ]),
            Line::from(vec![
                Span::raw("       "),
                Span::styled("STREAK", gold),
                Span::raw("       "),
            ]),
            Line::from(Span::styled("     *  *  *      ", red)),
        ];
    }

    let sparks = match frame {
        0 => ("    *   *   *    ", "  *             * "),
        1 => ("  *   *   *   *  ", "     *       *    "),
        2 => (" *     *     *   ", "   *     *     * "),
        _ => ("   *   *   *    ", " *             * "),
    };
    vec![
        Line::from(Span::styled(sparks.0, gold)),
        Line::from(vec![
            Span::raw("    "),
            Span::styled("* ", amber),
            Span::styled("QUEST", cyan),
            Span::styled(" *", amber),
            Span::raw("    "),
        ]),
        Line::from(vec![
            Span::raw("   "),
            Span::styled("* ", orange),
            Span::styled("SUCCESS", lime),
            Span::styled(" *", orange),
            Span::raw("   "),
        ]),
        Line::from(Span::styled(sparks.1, purple)),
        Line::from(vec![
            Span::raw("      "),
            Span::styled("\\____/", gold),
            Span::raw("      "),
        ]),
    ]
}

// Dibuja un fragmento de memoria como cristal animado con brillo ajustado por rareza.
fn memory_fragment_art_lines(rarity: &str, ticks: usize) -> Vec<Line<'static>> {
    let frame = (ticks / 4) % 4;
    let (edge, core, glow) = match rarity {
        "Legendary" => (
            Style::default()
                .fg(Color::Rgb(255, 213, 92))
                .add_modifier(Modifier::BOLD),
            Style::default()
                .fg(Color::Rgb(255, 245, 170))
                .add_modifier(Modifier::BOLD),
            Style::default().fg(Color::Rgb(242, 156, 48)),
        ),
        "Rare" => (
            Style::default()
                .fg(Color::Rgb(85, 214, 217))
                .add_modifier(Modifier::BOLD),
            Style::default()
                .fg(Color::Rgb(190, 246, 255))
                .add_modifier(Modifier::BOLD),
            Style::default().fg(Color::Rgb(82, 151, 219)),
        ),
        _ => (
            Style::default()
                .fg(Color::Rgb(210, 220, 232))
                .add_modifier(Modifier::BOLD),
            Style::default()
                .fg(Color::Rgb(250, 250, 255))
                .add_modifier(Modifier::BOLD),
            Style::default().fg(Color::Rgb(150, 160, 175)),
        ),
    };
    let shadow = Style::default().fg(Color::Rgb(86, 78, 105));
    let spark = match frame {
        0 => ("     *       .     ", "  .             *  "),
        1 => ("  .      *        ", "      *       .   "),
        2 => ("    *         *   ", " .              . "),
        _ => ("       .      *   ", "   *        .     "),
    };
    let inner = match frame {
        0 => (" /", "\\ ", "\\/"),
        1 => ("  /", "\\", "><"),
        2 => (" /", "\\ ", "/\\"),
        _ => ("  /", "\\", "\\/"),
    };

    vec![
        Line::from(Span::styled(spark.0, glow)),
        Line::from(vec![
            Span::raw("        "),
            Span::styled("/\\", edge),
            Span::raw("        "),
        ]),
        Line::from(vec![
            Span::raw("       "),
            Span::styled(inner.0, edge),
            Span::styled("  ", core),
            Span::styled(inner.1, edge),
            Span::raw("       "),
        ]),
        Line::from(vec![
            Span::raw("      "),
            Span::styled("/", edge),
            Span::styled(" /", core),
            Span::styled(inner.2, glow),
            Span::styled("\\ ", core),
            Span::styled("\\", edge),
            Span::raw("      "),
        ]),
        Line::from(vec![
            Span::raw("      "),
            Span::styled("\\ ", edge),
            Span::styled("\\____/", core),
            Span::styled(" /", edge),
            Span::raw("      "),
        ]),
        Line::from(vec![
            Span::raw("       "),
            Span::styled("\\____/", edge),
            Span::raw("       "),
        ]),
        Line::from(Span::styled(spark.1, glow)),
        Line::from(vec![
            Span::raw("       "),
            Span::styled("~~~~~~", shadow),
            Span::raw("       "),
        ]),
    ]
}

#[derive(Debug, PartialEq, Eq)]
struct CliOptions {
    profile: Option<String>,
    command: Option<String>,
    command_args: Vec<String>,
}

fn parse_cli_options(args: impl IntoIterator<Item = String>) -> Result<CliOptions> {
    let mut args = args.into_iter().peekable();
    let mut profile = None;
    let mut command = None;
    let mut command_args = Vec::new();

    while let Some(arg) = args.next() {
        if arg == "--profile" || arg == "-p" {
            let value = args
                .next()
                .ok_or_else(|| anyhow!("{arg} requires a profile name"))?;
            if profile.replace(value).is_some() {
                return Err(anyhow!("Specify --profile only once"));
            }
        } else if let Some(value) = arg.strip_prefix("--profile=") {
            if value.is_empty() {
                return Err(anyhow!("--profile requires a profile name"));
            }
            if profile.replace(value.to_string()).is_some() {
                return Err(anyhow!("Specify --profile only once"));
            }
        } else if command.is_none() {
            command = Some(arg);
        } else {
            command_args.push(arg);
        }
    }

    if let Some(command) = command.as_deref() {
        match command {
            "campaign-export" if !(1..=2).contains(&command_args.len()) => {
                return Err(anyhow!(
                    "campaign-export requires <Campaign name-or-id> and optional [file]"
                ));
            }
            "campaign-import"
                if command_args.is_empty()
                    || command_args.len() > 2
                    || command_args.get(1).is_some_and(|arg| arg != "--confirm") =>
            {
                return Err(anyhow!(
                    "campaign-import requires <file> and optional --confirm"
                ));
            }
            "calendar-import"
                if command_args.len() < 2
                    || command_args.len() > 3
                    || command_args
                        .get(2)
                        .is_some_and(|arg| arg != "--confirm" && arg != "--reconcile") =>
            {
                return Err(anyhow!(
                    "calendar-import requires <Campaign name-or-id> <file> and optional --confirm or --reconcile"
                ));
            }
            "shell-action" if command_args.len() != 1 => {
                return Err(anyhow!("shell-action requires one JSON request"));
            }
            "invite-to-campaign" if command_args.len() == 1
                && uuid::Uuid::parse_str(&command_args[0]).is_ok() => {}
            "invite-to-campaign" => return Err(anyhow!("invite-to-campaign requires a Campaign UUID")),
            "open-fellowship" if command_args.len() <= 1
                && command_args.iter().all(|value| uuid::Uuid::parse_str(value).is_ok()) => {}
            "open-fellowship" => return Err(anyhow!("open-fellowship takes an optional Campaign UUID")),
            "portals" => {}
            "shell-hero" if command_args.len() != 1 => {
                return Err(anyhow!("shell-hero requires one JSON request"));
            }
            "shell-tree" if command_args.len() != 1 => {
                return Err(anyhow!("shell-tree requires one JSON request"));
            }
            "campaign-export" | "campaign-import" | "calendar-import" | "shell-action" | "shell-tree" | "shell-hero" => {}
            _ if !command_args.is_empty() => {
                return Err(anyhow!("{command} does not accept additional arguments"));
            }
            _ => {}
        }
    }

    Ok(CliOptions {
        profile,
        command,
        command_args,
    })
}

fn print_cli_help() {
    println!("Questline {}", questline::build_info::version_label());
    println!();
    println!("Usage: questline [--profile <name>] [command] [arguments]");
    println!();
    println!("Testing options:");
    println!("  -p, --profile <name>  Use an isolated database, identity, and config");
    println!();
    println!("Commands:");
    println!("  portals [list|add|edit|delete|category|rename|remove-category|open] [arguments]");
    println!("                                 Manage synced bookmarks and categories");
    println!("  favorites-json               Exchange Favorites JSON over standard input");
    println!("  sync-json                    Manage sync and profile recovery over standard input");
    println!("  sync-background              Sync the local profile while the TUI is closed");
    println!("  export                         Export the complete profile backup");
    println!("  import                         Import the complete profile backup");
    println!("  backup                         Copy the local database");
    println!("  invite-to-campaign <campaign-id>  Open the Fellowship invitation form");
    println!("  open-fellowship [campaign-id]  Open Fellowship or a shared Campaign");
    println!("  campaign-export <name|id> [file]");
    println!("                                 Export reusable Campaign structure only");
    println!("  campaign-import <file> [--confirm]");
    println!("                                 Preview, then import a Campaign template");
    println!("  calendar-import <name|id> <file> [--confirm|--reconcile]");
    println!("                                 Preview local iCalendar events as Quests");
    println!("  desktop-notifications         Run background Swarm and hydration notifications");
    println!("  shell-action <json>           Run a local SpectrumShell action (including sidequests and chronicles)");
    println!("  shell-tree <json>             Render the current procedural Evergrowth tree");
    println!("  shell-hero <json>             Describe hero class progression for SpectrumShell");
    println!("  --version, --help");
}

// Manda una secuencia OSC/DCS cruda a la terminal real, envolviéndola en el passthrough de
// tmux/screen cuando aplica — sin esto, tmux y screen se comen secuencias que no reconocen,
// así que el interior de la grilla queda pintado del color del tema pero el chrome de la
// terminal (padding, fondo del pane) se queda con lo que sea que tuviera antes (típicamente
// negro), dejando un "marco" que no combina con el resto del fondo.
fn write_terminal_seq(seq: &str) {
    if std::env::var_os("TMUX").is_some() {
        // Passthrough de tmux (requiere `set -g allow-passthrough on` en tmux >= 3.3)
        let escaped = seq.replace('\x1b', "\x1b\x1b");
        print!("\x1bPtmux;{}\x1b\\", escaped);
    } else if std::env::var_os("STY").is_some() {
        // Passthrough DCS de GNU screen
        let escaped = seq.replace('\x1b', "\x1b\x1b");
        print!("\x1bP{}\x1b\\", escaped);
    } else {
        print!("{}", seq);
    }
    let _ = std::io::Write::flush(&mut std::io::stdout());
}

// Aquí empieza todo el desmadre — inicializa la terminal, corre el loop y maneja el shutdown
#[tokio::main]
async fn main() -> Result<()> {
    let startup_start = std::time::Instant::now();
    questline::services::init_panic_hook();
    let options = parse_cli_options(std::env::args().skip(1))?;
    if let Some(profile) = options.profile.as_deref() {
        storage::set_profile(profile)?;
    }

    // Checa si corrieron el binario con un subcomando (export / import / backup / --version)
    if let Some(cmd) = options.command.as_deref() {
        match cmd {
            "open-fellowship" | "invite-to-campaign" => {}
            "sync-json" => {
                let path=storage::get_storage_dir()?.join("questline.db");
                questline::sync_control::run_stream(&path)?;
                return Ok(());
            }
            "favorites-json" => {
                use std::io::Read;
                let mut raw=String::new();
                io::stdin().take(16*1024*1024+1).read_to_string(&mut raw)?;
                if raw.len()>16*1024*1024 {return Err(anyhow!("Favorites request exceeds 16 MiB"));}
                let request:serde_json::Value=serde_json::from_str(&raw)?;
                let path=storage::get_storage_dir()?.join("questline.db");
                println!("{}",questline::portals::run_json(&path,&request)?);
                return Ok(());
            }
            "portals" => {
                let path=storage::get_storage_dir()?.join("questline.db");
                questline::portals::cli(&path,&options.command_args)?;
                return Ok(());
            }
            "sync-background" => {
                let path=storage::get_storage_dir()?.join("questline.db");
                questline::background_sync::run(&path)?;
                return Ok(());
            }
            "shell-hero" => {
                let request: serde_json::Value = serde_json::from_str(&options.command_args[0])?;
                let result = questline::shell_api::hero_metadata(&request)?;
                println!("{}", serde_json::to_string(&result)?);
                return Ok(());
            }
            "shell-tree" => {
                let request: serde_json::Value = serde_json::from_str(&options.command_args[0])?;
                let result = questline::shell_api::render_tree(&request)?;
                println!("{}", serde_json::to_string(&result)?);
                return Ok(());
            }
            "desktop-notifications" => {
                let path = storage::get_storage_dir()?.join("questline.db");
                questline::desktop_notifications::run(&path)?;
                return Ok(());
            }
            "shell-action" => {
                let request: serde_json::Value = serde_json::from_str(&options.command_args[0])?;
                let db_path = storage::get_storage_dir()?.join("questline.db");
                let result = questline::shell_api::run(&db_path, &request)?;
                questline::desktop_notifications::deliver_response(&result);
                println!("{}", serde_json::to_string(&result)?);
                return Ok(());
            }
            "archive" => {
                let db_path = storage::get_storage_dir()?.join("questline.db");
                if !db_path.exists() {
                    return Err(anyhow!(
                        "The Archive does not recognize you yet. Complete Questline onboarding first."
                    ));
                }
                let db = database::Database::new(&db_path)?;
                let user = db.get_user()?.ok_or_else(|| {
                    anyhow!(
                        "The Archive does not recognize you yet. Complete Questline onboarding first."
                    )
                })?;
                let seed = questline::archive_game::random_seed();
                let outcome =
                    questline::archive_game::run(user.class, &user.username, user.level, seed)?;
                // Escaping the Archive is the only thing that teaches the Backlog
                // your name. Flag only — no XP, no productivity state.
                if outcome == questline::archive_game::ArchiveStatus::Won {
                    db.set_setting("archive_escaped", "1")?;
                }
                return Ok(());
            }
            "backlog" => {
                let db_path = storage::get_storage_dir()?.join("questline.db");
                if !db_path.exists() {
                    return Err(anyhow!(
                        "The Backlog does not know your name yet. Something else must learn it first."
                    ));
                }
                let db = database::Database::new(&db_path)?;
                let user = db.get_user()?.ok_or_else(|| {
                    anyhow!(
                        "The Backlog does not know your name yet. Something else must learn it first."
                    )
                })?;
                if db.get_setting("archive_escaped")?.as_deref() != Some("1") {
                    return Err(anyhow!(
                        "The Backlog does not know your name yet. Something else must learn it first."
                    ));
                }
                let escaped_before = db.get_setting("backlog_escaped")?.as_deref() == Some("1");
                let outcome = questline::backlog_game::run(
                    user.class,
                    &user.username,
                    user.level,
                    escaped_before,
                )?;
                if outcome == questline::backlog_game::BacklogStatus::Escaped {
                    db.set_setting("backlog_escaped", "1")?;
                }
                return Ok(());
            }
            "export" => {
                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let db = database::Database::new(&db_path)?;
                let identity = questline::services::Identity::load_for_database(&db, db.get_user()?.map(|user| user.id))?;
                db.set_setting("_profile_identity", &serde_json::to_string(&identity)?)?;
                db.write_json_export(std::path::Path::new(".questline-export"))?;
                println!("Exported database to .questline-export");
                return Ok(());
            }
            "import" => {
                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let mut db = database::Database::new(&db_path)?;
                if std::path::Path::new(".questline-export").exists() {
                    let json = std::fs::read_to_string(".questline-export")?;
                    let prepared = questline::services::profile_transfer::prepare_json(&db, &json)?;
                    questline::services::profile_transfer::activate(&mut db, &prepared)?;
                    if let Err(error) = prepared.identity.save_compatibility_copy(&storage::get_storage_dir()?) {
                        eprintln!("Profile restored; identity file copy needs retry: {error}");
                    }
                    println!("Imported database from .questline-export");
                } else {
                    println!("Error: .questline-export file not found");
                }
                return Ok(());
            }
            "campaign-export" => {
                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let db = database::Database::new(&db_path)?;
                let selector = &options.command_args[0];
                let projects = db.get_projects()?;
                let selected = if let Ok(id) = uuid::Uuid::parse_str(selector) {
                    projects.iter().find(|project| project.id == id)
                } else {
                    let matches = projects
                        .iter()
                        .filter(|project| project.name.eq_ignore_ascii_case(selector))
                        .collect::<Vec<_>>();
                    if matches.len() > 1 {
                        return Err(anyhow!(
                            "More than one Campaign is named '{selector}'; use its UUID"
                        ));
                    }
                    matches.into_iter().next()
                }
                .ok_or_else(|| anyhow!("Campaign '{selector}' was not found"))?;
                let tasks = db.get_tasks_for_project(selected.id)?;
                let portable = questline::campaign_templates::PortableCampaignFile::from_campaign(
                    selected, &tasks,
                )?;
                let output = options
                    .command_args
                    .get(1)
                    .map(String::as_str)
                    .unwrap_or(".questline-campaign.json");
                std::fs::write(output, portable.to_pretty_json()?)?;
                println!(
                    "Exported reusable Campaign template '{}' to {} (no identity, sharing, comments, notes, or completion history)",
                    selected.name, output
                );
                return Ok(());
            }
            "campaign-import" => {
                let input = &options.command_args[0];
                let metadata = std::fs::metadata(input)?;
                if metadata.len() as usize > questline::campaign_templates::MAX_TEMPLATE_BYTES {
                    return Err(anyhow!("Campaign template exceeds the 256 KiB limit"));
                }
                let json = std::fs::read_to_string(input)?;
                let portable = questline::campaign_templates::PortableCampaignFile::parse(&json)?;
                let quest_count = portable.campaign.quests.len();
                let step_count = portable
                    .campaign
                    .quests
                    .iter()
                    .map(|quest| quest.steps.len())
                    .sum::<usize>();
                println!("Campaign template preview");
                println!("  Name: {}", portable.campaign.name);
                println!(
                    "  Description: {}",
                    portable.campaign.description.as_deref().unwrap_or("None")
                );
                println!("  Quests: {}", quest_count);
                println!("  Steps: {}", step_count);
                for quest in &portable.campaign.quests {
                    println!(
                        "    - {} [{}] · {} step{}",
                        quest.title,
                        quest.priority.name(),
                        quest.steps.len(),
                        if quest.steps.len() == 1 { "" } else { "s" }
                    );
                }
                if options.command_args.get(1).map(String::as_str) != Some("--confirm") {
                    println!();
                    println!(
                        "Preview only. Re-run with --confirm to create this private Campaign."
                    );
                    return Ok(());
                }

                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let db = database::Database::new(&db_path)?;
                let existing_user = db.get_user()?;
                let identity = questline::services::identity::Identity::load_for_database(&db,
                    existing_user.as_ref().map(|user| user.id),
                )?;
                let owner_username = existing_user
                    .as_ref()
                    .map(|user| user.username.clone())
                    .unwrap_or_else(|| "Adventurer".to_string());
                let existing_names = db
                    .get_projects()?
                    .into_iter()
                    .map(|project| project.name.to_lowercase())
                    .collect::<std::collections::HashSet<_>>();
                let campaign_name = questline::campaign_templates::unique_campaign_name(
                    &portable.campaign.name,
                    &existing_names,
                );
                let (project, task_trees) = portable.materialize(
                    campaign_name.clone(),
                    identity.public_key,
                    owner_username,
                )?;
                db.insert_campaign_template(&project, &task_trees)?;
                println!(
                    "Imported private Campaign '{}' with {} Quests and {} steps",
                    campaign_name, quest_count, step_count
                );
                return Ok(());
            }
            "calendar-import" => {
                let selector = &options.command_args[0];
                let input = &options.command_args[1];
                let metadata = std::fs::metadata(input)?;
                if metadata.len() as usize > questline::calendar_import::MAX_ICS_BYTES {
                    return Err(anyhow!("Calendar file exceeds the 512 KiB limit"));
                }
                let ics = std::fs::read_to_string(input)?;
                let calendar = questline::calendar_import::parse_ics(&ics)?;
                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let db = database::Database::new(&db_path)?;
                let projects = db.get_projects()?;
                let selected = if let Ok(id) = uuid::Uuid::parse_str(selector) {
                    projects.iter().find(|project| project.id == id)
                } else {
                    let matches = projects
                        .iter()
                        .filter(|project| project.name.eq_ignore_ascii_case(selector))
                        .collect::<Vec<_>>();
                    if matches.len() > 1 {
                        return Err(anyhow!(
                            "More than one Campaign is named '{selector}'; use its UUID"
                        ));
                    }
                    matches.into_iter().next()
                }
                .ok_or_else(|| anyhow!("Campaign '{selector}' was not found"))?;
                let existing_ids = db
                    .get_tasks_for_project(selected.id)?
                    .into_iter()
                    .map(|task| task.id)
                    .collect::<std::collections::HashSet<_>>();
                let preview_tasks = questline::calendar_import::materialize_events(
                    selected.id,
                    &calendar.events,
                    "",
                    "",
                );
                let duplicate_count = preview_tasks
                    .iter()
                    .filter(|task| existing_ids.contains(&task.id))
                    .count();
                let cancelled_task_ids = calendar
                    .cancellations
                    .iter()
                    .map(|uid| questline::calendar_import::task_id_for_event(selected.id, uid))
                    .collect::<Vec<_>>();
                let matched_cancellations = cancelled_task_ids
                    .iter()
                    .filter(|id| existing_ids.contains(id))
                    .count();
                let mode = options.command_args.get(2).map(String::as_str);

                println!("Calendar import preview");
                println!(
                    "  Destination: {}{}",
                    selected.name,
                    if selected.is_shared {
                        " (shared Fellowship Campaign)"
                    } else {
                        " (private Campaign)"
                    }
                );
                println!("  New Quests: {}", calendar.events.len() - duplicate_count);
                println!("  Existing event Quests: {}", duplicate_count);
                println!(
                    "  Matched cancellations: {} of {}",
                    matched_cancellations,
                    calendar.cancellations.len()
                );
                for (event, task) in calendar.events.iter().zip(preview_tasks.iter()) {
                    println!(
                        "    - {} · due {}{}",
                        event.summary,
                        event.due_at.to_rfc3339(),
                        if existing_ids.contains(&task.id) {
                            if mode == Some("--reconcile") {
                                " · reconcile existing Quest"
                            } else {
                                " · already imported"
                            }
                        } else {
                            ""
                        }
                    );
                }
                if selected.is_shared {
                    println!(
                        "  Warning: confirmed Quests will sync to this Campaign's Fellowship."
                    );
                }
                if mode.is_none() {
                    println!();
                    println!(
                        "Preview only. Use --confirm for new Quests, or --reconcile to also apply event updates and visible cancellation markers."
                    );
                    return Ok(());
                }

                let existing_user = db.get_user()?;
                let identity = questline::services::identity::Identity::load_for_database(&db,
                    existing_user.as_ref().map(|user| user.id),
                )?;
                let owner_username = existing_user
                    .as_ref()
                    .map(|user| user.username.clone())
                    .unwrap_or_else(|| "Adventurer".to_string());
                let tasks = questline::calendar_import::materialize_events(
                    selected.id,
                    &calendar.events,
                    &identity.public_key,
                    &owner_username,
                );
                if mode == Some("--reconcile") {
                    let result =
                        db.reconcile_calendar_tasks(selected.id, &tasks, &cancelled_task_ids)?;
                    println!(
                        "Calendar reconciliation for '{}': {} created, {} updated, {} marked cancelled, {} unchanged",
                        selected.name,
                        result.inserted,
                        result.updated,
                        result.cancelled,
                        result.unchanged
                    );
                } else {
                    let inserted = db.insert_calendar_tasks_if_missing(selected.id, &tasks)?;
                    println!(
                        "Imported {} calendar Quest{} into '{}' ({} already present; updates and cancellations not applied)",
                        inserted,
                        if inserted == 1 { "" } else { "s" },
                        selected.name,
                        tasks.len() - inserted
                    );
                }
                return Ok(());
            }
            "backup" => {
                let db_path = storage::ensure_storage_dir_exists()?.join("questline.db");
                let date_str = chrono::Utc::now().format("%Y_%m_%d").to_string();
                let backup_filename = format!("questline_backup_{}.db", date_str);
                database::Database::new(&db_path)?.backup_to(std::path::Path::new(&backup_filename))?;
                println!("Created backup: {}", backup_filename);

                // Lleva conteo de cuántos backups se han hecho — se guarda en settings de la DB
                let db = database::Database::new(&db_path)?;
                let count = db
                    .get_setting("backup_count")?
                    .and_then(|s| s.parse::<i32>().ok())
                    .unwrap_or(0);
                db.set_setting("backup_count", &(count + 1).to_string())?;
                return Ok(());
            }
            "--version" | "-v" | "version" => {
                println!("questline {}", questline::build_info::version_label());
                return Ok(());
            }
            "--help" | "-h" | "help" => {
                print_cli_help();
                return Ok(());
            }
            _ => {
                println!("Unknown command. Run questline --help for usage.");
                return Ok(());
            }
        }
    }

    // Órale, a preparar la terminal — raw mode, pantalla alterna, backend de crossterm
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(
        stdout,
        EnterAlternateScreen,
        EnableBracketedPaste,
        EnableMouseCapture
    )?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    // Jala el directorio de storage y construye la ruta a la DB
    let storage_dir = storage::ensure_storage_dir_exists()?;
    let db_path = storage_dir.join("questline.db");

    // Inicializa el estado global de la app — si falla aquí, limpiamos la terminal antes de morir
    let mut app = match App::new(&db_path) {
        Ok(a) => a,
        Err(e) => {
            write_terminal_seq("\x1b]111\x07");
            disable_raw_mode()?;
            execute!(
                io::stdout(),
                DisableMouseCapture,
                DisableBracketedPaste,
                LeaveAlternateScreen
            )?;
            return Err(e);
        }
    };

    if options.command.as_deref() == Some("open-fellowship") && app.user.is_some() {
        let requested = options.command_args.first().and_then(|id| uuid::Uuid::parse_str(id).ok());
        let campaign = requested.and_then(|id| app.projects.iter().find(|project|
            project.id == id && project.is_shared && !project.archived && !project.completed));
        if let Some(campaign) = campaign {
            app.active_project_id = Some(campaign.id);
            app.active_screen = ActiveScreen::Workspace;
            app.workspace_tab_idx = 0;
            app.workspace_sidebar_focused = false;
        } else {
            app.active_screen = ActiveScreen::Fellowship;
        }
    }

    if options.command.as_deref() == Some("invite-to-campaign") && app.user.is_some() {
        app.open_campaign_invitation(uuid::Uuid::parse_str(&options.command_args[0])?);
    }

    let startup_duration = startup_start.elapsed();
    questline::services::log_structured(
        "INFO",
        "startup",
        &format!(
            "Questline initialized. Startup time: {:?}",
            startup_duration
        ),
        Some(&format!("Duration: {}ms", startup_duration.as_millis())),
    );

    // Verifica y repara la integridad de los datos — no manches si la DB está corrupta
    match app.db.verify_data_integrity() {
        Ok(reports) => {
            for report in reports {
                questline::services::log_structured("INFO", "data_integrity", &report, None);
            }
        }
        Err(e) => {
            questline::services::log_structured(
                "ERROR",
                "data_integrity",
                "Failed to verify/repair data integrity.",
                Some(&e.to_string()),
            );
        }
    }

    // Escanea los backups del directorio actual y avisa si alguno está cagado.
    // Backups are written once and never modified again, so a file that
    // already passed this exact scan doesn't need a fresh full integrity
    // scan + foreign-key scan every single launch forever — cache the
    // "verified OK" result per filename+size+mtime and skip the rescan
    // whenever none of those three have changed since.
    let mut corrupted_backups = Vec::new();
    if let Ok(entries) = std::fs::read_dir(".") {
        for entry in entries.flatten() {
            let path = entry.path();
            if let Some(filename) = path.file_name().and_then(|n| n.to_str()) {
                if filename.starts_with("questline_backup_") && filename.ends_with(".db") {
                    let fingerprint = std::fs::metadata(&path)
                        .ok()
                        .map(|m| {
                            let mtime = m
                                .modified()
                                .ok()
                                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                                .map(|d| d.as_secs())
                                .unwrap_or(0);
                            format!("{}:{}", m.len(), mtime)
                        })
                        .unwrap_or_default();
                    let cache_key = format!("backup_verified:{}", filename);
                    let already_verified = app
                        .db
                        .get_setting(&cache_key)
                        .ok()
                        .flatten()
                        .is_some_and(|cached| cached == fingerprint);

                    let is_ok = if already_verified {
                        true
                    } else {
                        match questline::database::Database::verify_db_backup(&path) {
                            Ok(true) => {
                                let _ = app.db.set_setting(&cache_key, &fingerprint);
                                true
                            }
                            _ => false,
                        }
                    };

                    if is_ok {
                        questline::services::log_structured(
                            "INFO",
                            "backup_verification",
                            &format!("Backup validated successfully: {}", filename),
                            None,
                        );
                    } else {
                        questline::services::log_structured(
                            "WARNING",
                            "backup_verification",
                            &format!("Corrupted backup detected: {}", filename),
                            Some(&format!("Path: {:?}", path)),
                        );
                        corrupted_backups.push(filename.to_string());
                    }
                }
            }
        }
    }
    app.corrupted_backups_found = corrupted_backups;

    // Loop principal — 50ms por tick = ~20fps, primero input luego render para reducir latencia
    let _desktop_presence = questline::desktop_notifications::tui_presence(&storage::get_storage_dir()?)?;
    let tick_rate = std::time::Duration::from_millis(50);
    let mut last_notification_time: Option<std::time::Instant> = None;
    let mut last_database_check = std::time::Instant::now();
    let mut database_version: i64 = app.db.conn.query_row("PRAGMA data_version", [], |row| row.get(0))?;
    loop {
        // Primero checar si hay tecla presionada antes de dibujar — así el input se siente más rápido
        if event::poll(tick_rate)? {
            match event::read()? {
                Event::Key(key) if key.kind == event::KeyEventKind::Press => {
                    app.handle_key_event(key)?;
                }
                Event::Paste(text) => app.handle_paste(&text),
                Event::Mouse(mouse) => app.handle_mouse_event(mouse)?,
                _ => {}
            }
        }

        if app.should_quit {
            break;
        }

        let terminal_size = terminal.size().ok();
        app.terminal_width = terminal_size.map(|s| s.width).unwrap_or(120);
        app.terminal_height = terminal_size.map(|s| s.height).unwrap_or(40);
        // Todos los ticks del frame: sync, chat, focus timer, partículas, updates, animaciones
        app.tick_note_autosave()?;
        if last_database_check.elapsed() >= std::time::Duration::from_secs(1) {
            let current_version: i64 = app.db.conn.query_row("PRAGMA data_version", [], |row| row.get(0))?;
            if current_version != database_version {
                app.reload_data()?;
                database_version = current_version;
            }
            last_database_check = std::time::Instant::now();
        }
        app.tick_auto_sync()?;
        if app.active_screen==ActiveScreen::Portals {app.portal_state.refresh(&app.db,false)?;}
        let sync_busy = app.sync_in_progress;
        if !sync_busy {
            app.tick_export_backup();
            app.tick_cloud_backup();
            app.tick_cloud_restore()?;
            app.tick_chat_poll()?;
            app.tick_presence_update()?;
        }
        app.tick_focus_session()?;
        app.tick_mpris();
        app.tick_particles();
        app.tick_dynamic_theme();
        app.tick_update_check();
        app.tick_companion_lookup();
        if !sync_busy {
            app.tick_chapter_progress();
        }
        app.tick_sprite_notifications();
        if !sync_busy {
            let _ = app.tick_task_notifications();
            let _ = app.tick_hydration();
        }
        app.quit_confirm_ticks = app.quit_confirm_ticks.wrapping_add(1);
        app.intro_ticks = app.intro_ticks.wrapping_add(1);
        app.music_scroll_ticks = app.music_scroll_ticks.wrapping_add(1);
        app.tick_prologue();

        // Aquí empieza el render del frame — todo lo que se ve en pantalla viene de aquí
        terminal.draw(|f| {
            let size = f.size();
            let theme = app.theme_service.theme();

            // Pinta el fondo con el color del tema activo para limpiar artefactos del frame anterior
            let bg_block = Block::default().style(Style::default().bg(theme.background));
            f.render_widget(bg_block, size);

            // Ajusta el color de fondo de la terminal (para pintar el padding/borde)
            match theme.background {
                Color::Rgb(r, g, b) => {
                    write_terminal_seq(&format!("\x1b]11;#{:02x}{:02x}{:02x}\x07", r, g, b));
                }
                Color::Black => {
                    write_terminal_seq("\x1b]11;#000000\x07");
                }
                Color::White => {
                    write_terminal_seq("\x1b]11;#ffffff\x07");
                }
                _ => {}
            }

            match app.active_screen {
                ActiveScreen::Intro => {
                    screens::intro::draw(
                        f,
                        &app.quote,
                        &app.quote_author,
                        app.intro_ticks,
                        &theme,
                    );
                }
                ActiveScreen::Gateway => {
                    let regions = screens::gateway::draw(
                        f,
                        app.gateway_selected_idx,
                        app.intro_ticks,
                        &theme,
                    );
                    app.hit_regions.gateway = Some(regions);
                }
                ActiveScreen::Restore => {
                    screens::restore::draw(
                        f,
                        &app.restore_input,
                        app.restore_error.as_deref(),
                        app.intro_ticks,
                        &theme,
                    );
                }
                ActiveScreen::Prologue => {
                    screens::prologue::draw(f, &app, &theme);
                }
                ActiveScreen::Onboarding => {
                    let regions = screens::onboarding::draw(
                        f,
                        &app.onboarding_username,
                        app.onboarding_class_idx,
                        app.onboarding_focus,
                        &app.onboarding_classes,
                        app.onboarding_error.as_deref(),
                    );
                    app.hit_regions.onboarding = Some(regions);
                }
                ActiveScreen::Editor => {
                    let quick_note = app
                        .editor_state
                        .as_ref()
                        .map(|state| state.quick_note)
                        .unwrap_or(false);
                    if quick_note {
                        let dashboard_area = Layout::default()
                            .direction(Direction::Vertical)
                            .constraints([Constraint::Min(5), Constraint::Length(3)])
                            .split(size)[0];
                        // Discarded: the editor owns mouse dispatch while it's
                        // active, so this backdrop's hit regions are never used.
                        let _ = screens::dashboard::draw(f, &app, &theme, dashboard_area);
                    }
                    if let Some(ref mut s) = app.editor_state {
                        let regions = if quick_note {
                            let area = screens::intro::centered_rect(84, 86, size);
                            screens::editor::draw_in_area(f, s, &theme, area)
                        } else {
                            screens::editor::draw(f, s, &theme)
                        };
                        app.hit_regions.editor = Some(regions);
                    }
                }
                ActiveScreen::Workspace => {
                    // project_workspace::draw() unwraps active_project_id and
                    // its matching Project every frame — re-check here first
                    // (mirrors the same fallback handle_workspace_key already
                    // uses) so a project that vanished mid-session (removed
                    // by its owner, or dropped by a sync) bounces back to
                    // Projects instead of panicking the whole app.
                    let project_still_exists = app
                        .active_project_id
                        .is_some_and(|p_id| app.projects.iter().any(|p| p.id == p_id));
                    if project_still_exists {
                        let regions = screens::project_workspace::draw(f, &app, &theme);
                        app.hit_regions.workspace = Some(regions);
                    } else {
                        app.active_project_id = None;
                        app.active_screen = ActiveScreen::Projects;
                        app.projects_all_selected = true;
                    }
                }

                _ => {
                    // Layout de dos filas: área principal arriba, footer de ayuda abajo
                    let chunks = Layout::default()
                        .direction(Direction::Vertical)
                        .constraints([
                            Constraint::Min(5),    // Body screen
                            Constraint::Length(3), // Footer status bar
                        ])
                        .split(size);

                    // Render Screen Body
                    match app.active_screen {
                        ActiveScreen::Portals => screens::portals::draw(f,&app.portal_state,&theme,chunks[0]),
                        ActiveScreen::Dashboard => {
                            let regions = screens::dashboard::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.dashboard = Some(regions);
                        },

                        ActiveScreen::Focus => {
                            let regions = screens::focus::draw(f, &app, &theme);
                            app.hit_regions.focus = regions;
                        },
                        ActiveScreen::Projects => {
                            let regions = screens::projects::draw(
                                f,
                                &app.projects,
                                &app.all_tasks,
                                &app.all_notes,
                                app.selected_project_idx,
                                app.projects_all_selected,
                                &app.modal_state,
                                &theme,
                                chunks[0],
                            );
                            app.hit_regions.projects = Some(regions);
                        }

                        ActiveScreen::Character => {
                            if app.user.is_some() {
                                let achievements_count = app
                                    .stats_cache
                                    .achievements
                                    .iter()
                                    .filter(|a| a.unlocked_at.is_some())
                                    .count() as i32;
                                let tree = &app.stats_cache.zen_tree;
                                let streak_obj = &app.stats_cache.streak;

                                let regions = screens::character::draw(
                                    f,
                                    app.user.as_ref().unwrap(),
                                    achievements_count,
                                    app.stats_cache.achievements.len(),
                                    tree.stage_name(),
                                    tree.growth,
                                    tree.health,
                                    streak_obj.current_streak,
                                    streak_obj.best_streak,
                                    &app.stats_cache.xp_history,
                                    &app.stats_cache.most_productive_project,
                                    &app.stats_cache.reflections,
                                    app.selected_reflection_idx,
                                    &app.modal_state,
                                    &app.stats_cache.devices,
                                    &app.stats_cache.chronicle_entries,
                                    app.selected_chronicle_idx,
                                    app.character_focus,
                                    app.reflection_detail_scroll,
                                    &theme,
                                    chunks[0],
                                );
                                app.hit_regions.character = Some(regions);
                            } else {
                                // The local user record vanished unexpectedly
                                // (e.g. a sync hiccup) — bounce back to the
                                // Dashboard instead of unwrapping None and
                                // panicking the whole app on this render.
                                app.active_screen = ActiveScreen::Dashboard;
                            }
                        }
                        ActiveScreen::Archive => {
                            let regions =
                                screens::archive::draw(f, &app.projects, app.selected_archive_idx, &theme);
                            app.hit_regions.archive = Some(regions);
                        }

                        ActiveScreen::Soundscapes => {
                            let regions = screens::soundscapes::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.soundscapes = Some(regions);
                        }
                        ActiveScreen::Settings => {
                            let regions = screens::settings::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.settings = Some(regions);
                        }
                        ActiveScreen::SyncSettings => {
                            let regions = screens::sync::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.sync = Some(regions);
                        }
                        ActiveScreen::Fellowship => {
                            let regions = screens::fellowship::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.fellowship = Some(regions);
                        }
                        ActiveScreen::About => {
                            screens::about::draw(f, &app, &theme, chunks[0]);
                        }
                        ActiveScreen::GreatChronicle => {
                            let regions = screens::great_chronicle::draw(f, &app, &theme, chunks[0]);
                            app.hit_regions.great_chronicle = Some(regions);
                        }

                        ActiveScreen::Library => {
                            let class_name = app.user.as_ref().map(|u| u.class.name()).unwrap_or("");
                            let quests = app.db.get_class_quests(class_name).unwrap_or_default();
                            let lore = app.db.get_lore_entries().unwrap_or_default();
                            let used_soundscapes = app.db.get_unique_soundscapes_used().unwrap_or_default();
                            let regions = screens::library::draw(
                                f,
                                app.library_active_col,
                                app.selected_library_cat_idx,
                                app.selected_library_item_idx,
                                app.library_item_scroll_offset,
                                app.library_scroll_offset,
                                &app.library_detail_max_scroll,
                                &quests,
                                &lore,
                                &app.stats_cache.achievements,
                                &app.stats_cache.statistics,
                                app.stats_cache.streak.current_streak,
                                app.stats_cache.zen_tree.stage,
                                app.stats_cache.silent_sessions,
                                app.stats_cache.forest_sessions,
                                app.stats_cache.rain_sessions,
                                app.stats_cache.unique_soundscapes,
                                app.db.count_codices().unwrap_or(0),
                                &used_soundscapes,
                                class_name,
                                &theme,
                                app.quit_confirm_ticks,
                            );
                            app.hit_regions.library = Some(regions);
                        }
                        ActiveScreen::Legends => {
                            let relics = app.db.get_relics().unwrap_or_default();
                            let regions = screens::legends::draw(
                                f,
                                &app.stats_cache.statistics,
                                app.selected_relic_idx,
                                &relics,
                                &theme,
                                app.quit_confirm_ticks,
                            );
                            app.hit_regions.legends = Some(regions);
                        }
                        _ => {}
                    }

                    // Render Footer Help Info
                    let footer_block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default().fg(Color::DarkGray));

                    let footer_area = footer_block.inner(chunks[1]);
                    f.render_widget(footer_block, chunks[1]);

                    let footer_cols = Layout::default()
                        .direction(Direction::Horizontal)
                        .constraints([
                            Constraint::Min(40),
                            Constraint::Length(16),
                        ])
                        .split(footer_area);

                    // Tabs de navegación: activo muestra nombre completo con color de clase
                    let nav_tabs: &[(&str, ActiveScreen)] = &[
                        ("Dashboard",  ActiveScreen::Dashboard),
                        ("Campaigns",   ActiveScreen::Projects),
                        ("Hero",       ActiveScreen::Character),
                        ("Library",    ActiveScreen::Library),
                        (if questline::audio::mpris_player::uses_stash() { "Stash" } else { "Music" }, ActiveScreen::Soundscapes),
                        ("Fellowship", ActiveScreen::Fellowship),
                        ("Chronicle",  ActiveScreen::GreatChronicle),
                        ("Sync",       ActiveScreen::SyncSettings),
                        ("Settings",   ActiveScreen::Settings),
                        ("Portals",    ActiveScreen::Portals),
                    ];

                    let muted = Color::Rgb(90, 90, 90);
                    let mut tab_spans: Vec<Span> = vec![Span::styled(" ", Style::default())];
                    for (i, (name, screen)) in nav_tabs.iter().enumerate() {
                        let num = (i + 1) % 10;
                        if app.active_screen == *screen {
                            tab_spans.push(Span::styled(
                                format!("[{}]{}", num, name),
                                theme.primary_selected_style(),
                            ));
                        } else {
                            tab_spans.push(Span::styled(
                                format!("{}", num),
                                Style::default().fg(muted),
                            ));
                        }
                        tab_spans.push(Span::styled(" ", Style::default()));
                    }
                    if app.active_screen == ActiveScreen::About {
                        tab_spans.push(Span::styled("[?]About", theme.primary_selected_style()));
                    } else {
                        tab_spans.push(Span::styled("?", Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)));
                        tab_spans.push(Span::styled(" About", Style::default().fg(muted)));
                    }
                    tab_spans.push(Span::styled("  F1", Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)));
                    tab_spans.push(Span::styled(" shortcuts", Style::default().fg(muted)));
                    tab_spans.push(Span::styled(" ", Style::default()));
                    tab_spans.push(Span::styled("| ", Style::default().fg(muted)));
                    tab_spans.push(Span::styled("Ctrl+P", Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)));
                    tab_spans.push(Span::styled(" palette  ", Style::default().fg(muted)));
                    if app.active_screen == ActiveScreen::Dashboard {
                        tab_spans.push(Span::styled("m", Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)));
                        tab_spans.push(Span::styled(" layout  ", Style::default().fg(muted)));
                    }
                    tab_spans.push(Span::styled("Q", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)));
                    tab_spans.push(Span::styled(" quit", Style::default().fg(muted)));

                    let footer_text = vec![Line::from(tab_spans)];

                    // Sync status: 10s transient para éxito/fallo — permanente si hay 3+ fallos consecutivos
                    let sync_line = if app.sync_failure_count >= 3 {
                        Line::from(vec![
                            Span::styled("⚠ Sync offline", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
                        ])
                    } else if let Some(t) = app.last_sync_status_time {
                        if t.elapsed().as_secs() < 10 {
                            let color = if app.sync_status_msg.starts_with("Sync failed")
                                || app.sync_status_msg.starts_with("Sync init failed")
                            {
                                Color::Red
                            } else if app.sync_status_msg == "S󰓦" {
                                Color::LightYellow
                            } else {
                                Color::Cyan
                            };
                            let footer_status = if app.sync_status_msg.starts_with("Sync failed")
                                || app.sync_status_msg.starts_with("Sync init failed")
                            {
                                "Sync failed".to_string()
                            } else {
                                app.sync_status_msg.clone()
                            };
                            Line::from(vec![
                                Span::styled(footer_status, Style::default().fg(color).add_modifier(Modifier::BOLD)),
                            ])
                        } else {
                            Line::from(vec![])
                        }
                    } else {
                        Line::from(vec![])
                    };

                    let left_p = Paragraph::new(footer_text);
                    let sync_p = Paragraph::new(sync_line).alignment(ratatui::layout::Alignment::Right);

                    f.render_widget(left_p, footer_cols[0]);
                    f.render_widget(sync_p, footer_cols[1]);
                }
            }

            if let Some(calendar) = app.task_calendar {
                screens::project_workspace::draw_task_calendar(
                    f,
                    app.active_project_id,
                    &app.all_tasks,
                    calendar,
                    &theme,
                );
            }

            // Los ataques del Swarm necesitan más tiempo de lectura; el resto dura 4 segundos.
            let notification_now = std::time::Instant::now();
            app.notifications
                .retain(|notification| notification.is_visible_at(notification_now));

            // Suena el efecto y dispara OS alert para notificaciones nuevas
            if let Some(notif) = app.foreground_notification() {
                use questline::app::NotificationKind;
                use questline::services::notifications::NotificationIcon;
                let is_new = last_notification_time.map_or(true, |t| notif.unlocked_at > t);
                if is_new {
                    if !matches!(notif.kind, NotificationKind::Swarm) {
                        app.audio_player.play_notification();
                    }
                    if app.external_notifications {
                        let urgent = matches!(notif.kind, NotificationKind::Swarm);
                        let icon = match notif.kind {
                            NotificationKind::Info => NotificationIcon::Info,
                            NotificationKind::Warning => NotificationIcon::Warning,
                            NotificationKind::Swarm => NotificationIcon::NotificationSwarm,
                        };
                        if urgent {
                            questline::services::notifications::send_timed_system_notification_with_icon(
                                &notif.title,
                                &notif.message,
                                urgent,
                                icon,
                                std::time::Duration::from_secs(10),
                            );
                        } else {
                            questline::services::notifications::send_system_notification_with_icon(
                                &notif.title,
                                &notif.message,
                                urgent,
                                icon,
                            );
                        }
                    }
                    last_notification_time = Some(notif.unlocked_at);
                }
            }

            // Overlay de notificación flotante — aparece sobre cualquier pantalla de gameplay
            if app.active_screen != ActiveScreen::Intro
                && app.active_screen != ActiveScreen::Gateway
                && app.active_screen != ActiveScreen::Restore
                && app.active_screen != ActiveScreen::Prologue
                && app.active_screen != ActiveScreen::Onboarding
            {
                if let Some(notif) = app.foreground_notification() {
                    use questline::app::NotificationKind;
                    use ratatui::layout::Alignment;
                    use ratatui::widgets::Wrap;

                    // Width: 60% de la terminal
                    let popup_w = (size.width * 60 / 100).max(30);
                    let inner_w = popup_w.saturating_sub(4).max(1); // subtract borders + padding
                    let msg_lines = (notif.message.chars().count() as u16).div_ceil(inner_w) + 1;
                    // clamp(min, max) panics if min > max, which a terminal
                    // shorter than 10 rows would trigger here — widen the
                    // upper bound to never fall below the lower one instead.
                    let popup_h_max = size.height.saturating_sub(4).max(6);
                    let popup_h = (msg_lines + 4).clamp(6, popup_h_max);
                    let overlay_area = ratatui::layout::Rect {
                        x: size.x + (size.width.saturating_sub(popup_w)) / 2,
                        y: size.y + (size.height.saturating_sub(popup_h)) / 2,
                        width: popup_w.min(size.width),
                        height: popup_h.min(size.height),
                    };

                    let is_swarm = matches!(notif.kind, NotificationKind::Swarm);
                    let popup_bg = if is_swarm {
                        Color::Rgb(24, 10, 38)
                    } else {
                        theme.background
                    };
                    f.render_widget(Clear, overlay_area);
                    f.render_widget(
                        Block::default().style(Style::default().bg(popup_bg)),
                        overlay_area,
                    );

                    let msg_color = match notif.kind {
                        NotificationKind::Info => Color::Rgb(200, 230, 255),
                        NotificationKind::Warning => Color::Rgb(255, 240, 180),
                        NotificationKind::Swarm => Color::Rgb(233, 213, 255),
                    };
                    let border_color = if is_swarm {
                        Color::Rgb(168, 85, 247)
                    } else {
                        theme.primary
                    };
                    let title_color = if is_swarm {
                        Color::Rgb(216, 180, 254)
                    } else {
                        border_color
                    };
                    let title_text = format!("  {}  ", notif.title);
                    let block = Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Thick)
                        .border_style(Style::default().fg(border_color).add_modifier(Modifier::BOLD))
                        .title(Span::styled(
                            title_text,
                            Style::default().fg(title_color).add_modifier(Modifier::BOLD),
                        ));

                    let paragraph = Paragraph::new(format!(" {}", notif.message))
                        .block(block)
                        .alignment(Alignment::Center)
                        .wrap(Wrap { trim: false })
                        .style(Style::default().fg(msg_color).bg(popup_bg));

                    f.render_widget(paragraph, overlay_area);
                }
            }

            if matches!(
                app.modal_state,
                questline::app::ModalType::HydrationReminder
            ) {
                questline::ui::draw_hydration_reminder_modal(
                    f,
                    size,
                    app.hydration_glasses,
                    app.hydration_target,
                    &theme,
                );
            }

            // Modal para configurar la carpeta de música local — incluye autocompletado de paths
            if let questline::app::ModalType::LocalMusicFolder { ref input, ref suggestions, selected } = app.modal_state {
                let has_suggestions = !suggestions.is_empty();
                let modal_height = if has_suggestions { 40 } else { 20 };
                let area = questline::screens::intro::centered_rect(60, modal_height, size);
                f.render_widget(Clear, area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), area);
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow))
                    .title(Span::styled(
                        " Set Local Music Folder Path ",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ));
                let sug_count = suggestions.len().min(6) as u16;
                let constraints = if has_suggestions {
                    vec![
                        ratatui::layout::Constraint::Length(1),
                        ratatui::layout::Constraint::Length(3),
                        ratatui::layout::Constraint::Length(sug_count + 2),
                        ratatui::layout::Constraint::Min(1),
                    ]
                } else {
                    vec![
                        ratatui::layout::Constraint::Length(1),
                        ratatui::layout::Constraint::Length(3),
                        ratatui::layout::Constraint::Min(1),
                    ]
                };
                let inner = ratatui::layout::Layout::default()
                    .direction(ratatui::layout::Direction::Vertical)
                    .constraints(constraints)
                    .split(block.inner(area));
                f.render_widget(block, area);
                let input_theme = &theme;
                let input_p = Paragraph::new(format!("  {}_", input)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Thick)
                        .border_style(Style::default().fg(input_theme.primary))
                        .title(" Folder Path "),
                );
                f.render_widget(input_p, inner[1]);
                if has_suggestions {
                    let items: Vec<ListItem> = suggestions.iter().take(6).enumerate().map(|(i, s)| {
                        if i == selected {
                            ListItem::new(format!("  > {}", s))
                                .style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                        } else {
                            ListItem::new(format!("    {}", s))
                                .style(Style::default().fg(Color::Rgb(200, 200, 200)))
                        }
                    }).collect();
                    let list = List::new(items).block(
                        Block::default()
                            .borders(Borders::ALL)
                            .border_style(Style::default().fg(Color::DarkGray))
                            .title(Span::styled(" Suggestions  [Tab/↓↑] navigate ", Style::default().fg(Color::Rgb(140, 140, 140)))),
                    );
                    f.render_widget(list, inner[2]);
                    let help_p = Paragraph::new("  [Ctrl+U] clear  [Tab/↓] next  [↑] prev  [Enter] save  [Esc] cancel")
                        .style(Style::default().fg(Color::Rgb(140, 140, 140)));
                    f.render_widget(help_p, inner[3]);
                } else {
                    let help_p = Paragraph::new("  [Ctrl+U] clear  |  [Enter] save  |  [Esc] cancel")
                        .style(Style::default().fg(Color::Rgb(140, 140, 140)));
                    f.render_widget(help_p, inner[2]);
                }
            }

            // Overlay de Memory Fragment — chido cuando aparece, dura 6 segundos y se va solo
            let frag_expired = app.fragment_notification.as_ref()
                .map(|a| a.shown_at.elapsed().as_secs() >= 6)
                .unwrap_or(false);
            if frag_expired {
                app.fragment_notification = None;
            }
            if let Some(ref alert) = app.fragment_notification {
                let rarity_color = match alert.rarity.as_str() {
                    "Legendary" => Color::Yellow,
                    "Rare" => Color::Cyan,
                    _ => Color::White,
                };
                let overlay_area = questline::screens::intro::centered_rect(56, 32, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(rarity_color).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " MEMORY FRAGMENT DISCOVERED ",
                        Style::default().fg(rarity_color).add_modifier(Modifier::BOLD),
                    ));

                let mut text = vec![
                    Line::from(""),
                ];
                text.extend(memory_fragment_art_lines(&alert.rarity, app.quit_confirm_ticks));
                text.extend(vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("Fragment {}", alert.number),
                        Style::default().fg(rarity_color).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        alert.attribution.clone(),
                        Style::default().fg(Color::White).add_modifier(Modifier::ITALIC),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("[ {} ]", alert.rarity),
                        Style::default().fg(rarity_color),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "Added to Chronicle Archives",
                        Style::default().fg(Color::Rgb(140, 140, 140)),
                    )),
                ]);

                let paragraph = Paragraph::new(text)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Center);

                f.render_widget(paragraph, overlay_area);
            }

            // Dibuja las partículas ambientales directo en el buffer — sin widget, cell por cell
            if app.active_screen != ActiveScreen::Intro
                && app.active_screen != ActiveScreen::Gateway
                && app.active_screen != ActiveScreen::Restore
                && app.active_screen != ActiveScreen::Onboarding
                && app.active_screen != ActiveScreen::Editor
                && app.ambient_effects_enabled
                && (app.active_ambient_effect > 0
                    || app.ambient_particles_ticks_remaining > 0
                    || !app.ambient_particles.is_empty())
            {
                for p in &app.ambient_particles {
                    let px = p.x;
                    let py = p.y as u16;
                    if px < size.width && py < size.height {
                        let cell = f.buffer_mut().get_mut(px, py);
                        cell.set_char(p.symbol);
                        cell.set_fg(p.color);
                    }
                }
            }

            // Modal para elegir el tema visual — lista de temas legendarios con highlight del seleccionado
            if let questline::app::ModalType::ThemeSelect { ref choices, selected_idx } = app.modal_state {
                let overlay_area = questline::screens::intro::centered_rect(40, 30, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" Choose Legendary Theme ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let mut list_items = Vec::new();
                for (idx, choice) in choices.iter().enumerate() {
                    let prefix = if idx == selected_idx { "> " } else { "  " };
                    let style = if idx == selected_idx {
                        Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Rgb(200, 200, 200))
                    };
                    list_items.push(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)),
                        Span::styled(choice, style),
                    ]));
                }

                let p = Paragraph::new(list_items)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Center);
                f.render_widget(p, overlay_area);
            }

            // Modal de MentionSelect — para autocompletar menciones en el chat de Fellowship
            if let questline::app::ModalType::MentionSelect { selected_idx, ref usernames } = app.modal_state {
                let overlay_area = questline::screens::intro::centered_rect(35, 25, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" Mention User ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let mut list_items = Vec::new();
                for (idx, username) in usernames.iter().enumerate() {
                    let prefix = if idx == selected_idx { "> " } else { "  " };
                    let style = if idx == selected_idx {
                        Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Rgb(200, 200, 200))
                    };
                    list_items.push(Line::from(vec![
                        Span::styled(prefix, Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)),
                        Span::styled(format!("@{}", username), style),
                    ]));
                }

                let p = Paragraph::new(list_items)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Left);
                f.render_widget(p, overlay_area);
            }

            // Modal de celebración — se abre cuando el usuario logra algo chingón, puede traer ASCII art
            if let questline::app::ModalType::Celebration { ref title, ref details, ref ascii_art } = app.modal_state {
                let overlay_area = questline::screens::intro::centered_rect(68, 52, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" CELEBRATION MOMENT ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let mut content = vec![
                    Line::from(""),
                    Line::from(Span::styled(title.to_uppercase(), Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))),
                    Line::from(""),
                ];

                if !ascii_art.is_empty() {
                    content.extend(celebration_art_lines(ascii_art, app.quit_confirm_ticks));
                    content.push(Line::from(""));
                }

                for line in details.lines() {
                    content.push(Line::from(Span::styled(line, Style::default().fg(Color::White))));
                }
                content.push(Line::from(""));
                content.push(Line::from(Span::styled("Press [Enter] or [Space] or [Esc] to continue your journey...", Style::default().fg(Color::Rgb(140, 140, 140)))));

                let p = Paragraph::new(content)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Center)
                    .wrap(ratatui::widgets::Wrap { trim: true });
                f.render_widget(p, overlay_area);
            }

            // Modal de Support the Realm — aparece una sola vez tras la primera victoria del héroe
            if app.modal_state == questline::app::ModalType::SupportRealm {
                let overlay_area = centered_rect_fixed_height(58, 14, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let gold = Color::Rgb(218, 165, 32);
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(gold))
                    .title(Span::styled(
                        " Support the Realm ",
                        Style::default().fg(gold).add_modifier(Modifier::BOLD),
                    ));

                let content = vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "The Chronicle has recorded your first victory.",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "If Questline helped you take one real step against the Great Backlog,",
                        Style::default().fg(Color::Rgb(210, 210, 210)),
                    )),
                    Line::from(Span::styled(
                        "consider supporting the Realm on Ko-fi. Every offering helps keep",
                        Style::default().fg(Color::Rgb(210, 210, 210)),
                    )),
                    Line::from(Span::styled(
                        "servers running, chapters written, and Scope Dragons contained.",
                        Style::default().fg(Color::Rgb(210, 210, 210)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "https://ko-fi.com/Y4H021XN7F",
                        Style::default()
                            .fg(gold)
                            .add_modifier(Modifier::BOLD)
                            .add_modifier(Modifier::UNDERLINED),
                    )),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("[p] open link", Style::default().fg(Color::Rgb(160, 140, 80))),
                        Span::styled("   ·   ", Style::default().fg(Color::Rgb(80, 80, 80))),
                        Span::styled("[Enter] / [Space] / [Esc]  continue", Style::default().fg(Color::Rgb(120, 120, 120))),
                    ]),
                ];
                let p = Paragraph::new(content)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Center);
                f.render_widget(p, overlay_area);
            }

            // Modal de Chapter Complete — el más elaborado del juego, usa bordes manuales con spans
            if app.modal_state == questline::app::ModalType::ChapterComplete {
                // Overlay de tamaño fijo — la caja es 60 chars de ancho, 31 líneas de contenido
                let modal_w = 66u16;
                let modal_h = 35u16;
                let ox = size.width.saturating_sub(modal_w) / 2;
                let oy = size.height.saturating_sub(modal_h) / 2;
                let overlay_area = ratatui::layout::Rect {
                    x: ox,
                    y: oy,
                    width: modal_w.min(size.width),
                    height: modal_h.min(size.height),
                };
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(Color::Black)), overlay_area);

                // Cada línea debe medir exactamente 58 chars visuales para que el ║ derecho quede alineado
                // format!("  {:<56}", s) = 2 espacios + texto padded a 56 = 58 en total
                // Las bullets: 3 + 1 (•) + 54 = 58 — si no, la caja se ve chueca
                let gold      = Color::Rgb(212, 175, 55);
                let bdr       = Style::default().fg(gold);
                let hdr       = Style::default().fg(Color::White).add_modifier(Modifier::BOLD);
                let body      = Style::default().fg(Color::White);
                let em        = Style::default().fg(gold).add_modifier(Modifier::ITALIC);
                let rwd       = Style::default().fg(gold).add_modifier(Modifier::BOLD);
                let blt       = Style::default().fg(Color::Rgb(100, 220, 130));
                let dim       = Style::default().fg(Color::Rgb(140, 140, 140));

                // Closures para construir líneas con bordes — Style es Copy así que no hay borrow drama
                let bl = |text: &str, style: Style| -> Line<'static> {
                    Line::from(vec![
                        Span::styled("║", bdr),
                        Span::styled(format!("  {:<56}", text), style),
                        Span::styled("║", bdr),
                    ])
                };
                let pad = || -> Line<'static> {
                    Line::from(vec![
                        Span::styled("║", bdr),
                        Span::styled(format!("{:<58}", ""), body),
                        Span::styled("║", bdr),
                    ])
                };
                // Bullet: "   •" = 4 chars visuales, el resto 54 — todo ASCII puro para que cuadre
                let bul = |text: &str| -> Line<'static> {
                    Line::from(vec![
                        Span::styled("║", bdr),
                        Span::styled("   ", body),
                        Span::styled("•", blt),
                        Span::styled(format!(" {:<53}", text), body),
                        Span::styled("║", bdr),
                    ])
                };

                let lines: Vec<Line> = vec![
                    Line::from(Span::styled("╔══════════════════════════════════════════════════════════╗", bdr)),
                    Line::from(vec![
                        Span::styled("║", bdr),
                        Span::styled(format!("{:^58}", "CHAPTER COMPLETE"), hdr),
                        Span::styled("║", bdr),
                    ]),
                    Line::from(Span::styled("╠══════════════════════════════════════════════════════════╣", bdr)),
                    pad(),
                    Line::from(vec![
                        Span::styled("║", bdr),
                        Span::styled(format!("{:^58}", "The Notification Swarm Has Been Dispersed"), em),
                        Span::styled("║", bdr),
                    ]),
                    pad(),
                    bl("Across the Realm, heroes completed quests, wrote", body),
                    bl("scrolls, tended their Zen Trees, honored their", body),
                    bl("rituals, and returned day after day.", body),
                    pad(),
                    bl("The Swarm fed upon distraction.", body),
                    bl("It was defeated by persistence.", body),
                    pad(),
                    bl("No single hero saved the Realm.", body),
                    bl("Thousands simply continued their work.", body),
                    pad(),
                    bl("The Chronicle records this victory.", body),
                    pad(),
                    bl("Rewards Unlocked:", rwd),
                    pad(),
                    bul("5 000 Experience Points"),
                    bul("World Lore: The Fate of the Notification Sprites"),
                    bul("Memory Fragment #001"),
                    bul("Chapter Record Added to History"),
                    pad(),
                    bl("Yet even as the final Sprite vanished...", em),
                    pad(),
                    bl("Something stirred beyond the horizon.", em),
                    pad(),
                    bl("The Chronicle turns to the next page.", body),
                    pad(),
                    Line::from(Span::styled("╚══════════════════════════════════════════════════════════╝", bdr)),
                    Line::from(""),
                    Line::from(Span::styled("Press  Enter / Space / Esc  to continue your journey", dim)),
                ];

                let p = Paragraph::new(lines)
                    .alignment(ratatui::layout::Alignment::Center);
                f.render_widget(p, overlay_area);
            }

            // Search Everywhere — busca en proyectos, tareas, notas y demás de un jalón
            if let questline::app::ModalType::SearchEverywhere { ref query, selected_idx, ref results } = app.modal_state {
                let overlay_area = questline::screens::intro::centered_rect(70, 45, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" Search Everywhere ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let inner_layout = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3), // Search Input
                        Constraint::Min(1),    // Results list
                    ])
                    .margin(1)
                    .split(overlay_area);

                // Draw input box
                let input_block = Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray))
                    .title(" Type to search... ");
                let input_p = Paragraph::new(format!("> {}", query))
                    .block(input_block)
                    .style(Style::default().fg(Color::White));
                f.render_widget(input_p, inner_layout[0]);

                // Draw results list
                let mut list_items = Vec::new();
                if results.is_empty() {
                    list_items.push(ListItem::new(Line::from(vec![
                        Span::styled("  No results found. Try a different query.", Style::default().fg(Color::Rgb(140, 140, 140)))
                    ])));
                } else {
                    for (idx, r) in results.iter().enumerate() {
                        let is_selected = idx == selected_idx;
                        let prefix = if is_selected { "> " } else { "  " };
                        let style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Rgb(200, 200, 200))
                        };
                        let type_style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme.secondary)
                        };
                        let detail_style = if is_selected {
                            Style::default().fg(theme.selected_fg())
                        } else {
                            Style::default().fg(Color::Rgb(140, 140, 140))
                        };
                        let prefix_style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)
                        };

                        let item_line = Line::from(vec![
                            Span::styled(prefix, prefix_style),
                            Span::styled(format!("[{}] ", r.result_type.label()), type_style),
                            Span::styled(&r.title, style),
                            Span::styled(format!(" - {}", r.details), detail_style),
                        ]);

                        let list_item = if is_selected {
                            ListItem::new(item_line).style(theme.selected_style())
                        } else {
                            ListItem::new(item_line)
                        };
                        list_items.push(list_item);
                    }
                }

                let results_list = List::new(list_items)
                    .block(Block::default().borders(Borders::ALL).title(" Results ").border_style(Style::default().fg(Color::DarkGray)));
                let mut results_state = ratatui::widgets::ListState::default().with_selected(
                    (!results.is_empty()).then_some(selected_idx.min(results.len().saturating_sub(1)))
                );
                f.render_stateful_widget(results_list, inner_layout[1], &mut results_state);
                f.render_widget(block, overlay_area);
            }

            // Command palette — Ctrl+P abre esto, es básicamente el centro de control del app
            if let questline::app::ModalType::CommandPalette { ref query, selected_idx, ref actions } = app.modal_state {
                let overlay_area = questline::screens::intro::centered_rect(70, 45, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" Command Palette ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let inner_layout = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3), // Search Input
                        Constraint::Min(1),    // Actions list
                    ])
                    .margin(1)
                    .split(overlay_area);

                // Draw input box
                let input_block = Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::DarkGray))
                    .title(" Search commands... ");
                let input_p = Paragraph::new(format!("> {}", query))
                    .block(input_block)
                    .style(Style::default().fg(Color::White));
                f.render_widget(input_p, inner_layout[0]);

                // Draw actions list
                let mut list_items = Vec::new();
                if actions.is_empty() {
                    list_items.push(ListItem::new(Line::from(vec![
                        Span::styled("  No commands match the query.", Style::default().fg(Color::Rgb(140, 140, 140)))
                    ])));
                } else {
                    for (idx, act) in actions.iter().enumerate() {
                        let is_selected = idx == selected_idx;
                        let prefix = if is_selected { "> " } else { "  " };
                        let name_style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::White)
                        };
                        let shortcut_style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD)
                        };
                        let description_style = if is_selected {
                            Style::default().fg(theme.selected_fg())
                        } else {
                            Style::default().fg(Color::Rgb(200, 200, 200))
                        };
                        let prefix_style = if is_selected {
                            Style::default().fg(theme.selected_fg()).add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)
                        };

                        let item_line = Line::from(vec![
                            Span::styled(prefix, prefix_style),
                            Span::styled(act.name, name_style),
                            Span::styled(format!(" - {}", act.description), description_style),
                            Span::styled(if act.shortcut.is_empty() { "".to_string() } else { format!("  [{}]", act.shortcut) }, shortcut_style),
                        ]);

                        let list_item = if is_selected {
                            ListItem::new(item_line).style(theme.selected_style())
                        } else {
                            ListItem::new(item_line)
                        };
                        list_items.push(list_item);
                    }
                }

                let actions_list = List::new(list_items)
                    .block(Block::default().borders(Borders::ALL).title(" Commands ").border_style(Style::default().fg(Color::DarkGray)))
                    .highlight_symbol("")
                    .highlight_style(Style::default());
                let mut list_state = ratatui::widgets::ListState::default();
                if !actions.is_empty() {
                    list_state.select(Some(selected_idx));
                }
                f.render_stateful_widget(actions_list, inner_layout[1], &mut list_state);
                f.render_widget(block, overlay_area);
            }

            // Picker de proyecto para una acción — filtra los activos (no archivados, no completados)
            if let questline::app::ModalType::SelectProjectForAction { action_id, selected_idx } = app.modal_state {
                let projects: Vec<&questline::models::Project> = app.projects.iter()
                    .filter(|p| !p.archived && !p.completed)
                    .collect();
                let overlay_area = questline::screens::intro::centered_rect(55, 50, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let title = match action_id {
                    "create_task" => " Select Campaign — New Quest ",
                    "open_atlas" => " Select Campaign — Atlas ",
                    "open_treasury" => " Select Campaign — Treasury ",
                    _ => " Select Campaign — New Note ",
                };
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(title, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                let inner = block.inner(overlay_area);
                f.render_widget(block, overlay_area);

                let chunks = ratatui::layout::Layout::default()
                    .direction(ratatui::layout::Direction::Vertical)
                    .constraints([ratatui::layout::Constraint::Min(1), ratatui::layout::Constraint::Length(1)])
                    .split(inner);

                let items: Vec<ListItem> = if projects.is_empty() {
                    vec![ListItem::new(Span::styled("  No active projects found.", Style::default().fg(Color::Rgb(140, 140, 140))))]
                } else {
                    projects.iter().enumerate().map(|(i, p)| {
                        let is_sel = i == selected_idx;
                        let style = if is_sel {
                            theme.selected_style()
                        } else {
                            Style::default().fg(Color::White)
                        };
                        let prefix = if is_sel { "> " } else { "  " };
                        let prefix_style = if is_sel {
                            theme.selected_style()
                        } else {
                            Style::default().fg(theme.primary)
                        };
                        ListItem::new(Line::from(vec![
                            Span::styled(prefix, prefix_style),
                            Span::styled(p.name.clone(), style),
                        ]))
                    }).collect()
                };
                let mut list_state = ratatui::widgets::ListState::default();
                if !projects.is_empty() { list_state.select(Some(selected_idx)); }
                let list = List::new(items)
                    .highlight_symbol("")
                    .highlight_style(Style::default());
                f.render_stateful_widget(list, chunks[0], &mut list_state);

                let help = Paragraph::new(Span::styled("  ↑/↓ select  |  Enter open  |  Esc cancel", Style::default().fg(Color::Rgb(140, 140, 140))));
                f.render_widget(help, chunks[1]);
            }

            // Modal de confirmación de salida — con fogata animada y una quote, pura vibra RPG
            if matches!(app.modal_state, questline::app::ModalType::EncryptionMigrationPrompt) {
                let overlay_area = centered_rect_fixed_height(68, 15, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(
                    Block::default().style(Style::default().bg(theme.background)),
                    overlay_area,
                );
                let lines = vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "ENCRYPTED SYNC UPGRADE",
                        Style::default().fg(theme.primary).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from("This account still uses the legacy plaintext sync protocol."),
                    Line::from("Choose this device only if it contains your authoritative data."),
                    Line::from("A complete encrypted snapshot will replace its cloud history."),
                    Line::from(""),
                    Line::from(Span::styled(
                        "[ M / Enter ]  Migrate this device to sync-v2",
                        Style::default().fg(theme.success).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        "[ L ]          Stay local-only (disable Cloud Sync)",
                        Style::default().fg(theme.warning),
                    )),
                    Line::from(Span::styled(
                        "[ Esc ]        Decide later",
                        Style::default().fg(theme.muted),
                    )),
                ];
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary))
                    .title(Span::styled(
                        " End-to-End Encryption Migration ",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ));
                f.render_widget(
                    Paragraph::new(lines)
                        .block(block)
                        .alignment(ratatui::layout::Alignment::Center)
                        .wrap(ratatui::widgets::Wrap { trim: true }),
                    overlay_area,
                );
            }

            // Modal de confirmación de salida — con fogata animada y una quote, pura vibra RPG
            if let questline::app::ModalType::QuitConfirm { ref quote } = app.modal_state {
                // Popup de altura fija para que no se pase en terminales pequeñas
                let overlay_area = centered_rect_fixed_height(64, 17, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(" Campfire Rest ", Style::default().fg(Color::White).add_modifier(Modifier::BOLD)));

                // La fogata usa capas de color para simular profundidad sin depender de imagenes externas.
                let red = Style::default().fg(Color::Rgb(218, 55, 42)).add_modifier(Modifier::BOLD);
                let orange = Style::default().fg(Color::Rgb(242, 126, 38)).add_modifier(Modifier::BOLD);
                let yellow = Style::default().fg(Color::Rgb(255, 213, 92)).add_modifier(Modifier::BOLD);
                let ember = Style::default().fg(Color::Rgb(255, 94, 58));
                let smoke = Style::default().fg(Color::Rgb(118, 105, 96));
                let wood = Style::default().fg(Color::Rgb(138, 82, 42)).add_modifier(Modifier::BOLD);
                let ash = Style::default().fg(Color::Rgb(92, 82, 78));

                let frame_idx = (app.quit_confirm_ticks / 4) % 6;
                let flame_lines = match frame_idx {
                    0 => vec![
                        Line::from(vec![Span::styled("        .     .        ", smoke)]),
                        Line::from(vec![Span::raw("          "), Span::styled("^", yellow), Span::raw("            ")]),
                        Line::from(vec![Span::raw("        "), Span::styled("/\\", orange), Span::raw("   "), Span::styled("/\\", red), Span::raw("       ")]),
                        Line::from(vec![Span::raw("      "), Span::styled("/  \\", red), Span::styled(" /\\ ", yellow), Span::styled("/  \\", orange), Span::raw("     ")]),
                        Line::from(vec![Span::raw("     "), Span::styled("/ /\\ \\", orange), Span::styled("/  \\", yellow), Span::styled("/\\ \\", red), Span::raw("    ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("/_/  \\_", red), Span::styled("\\__/ ", yellow), Span::styled("_/\\_\\", orange), Span::raw("   ")]),
                    ],
                    1 => vec![
                        Line::from(vec![Span::styled("      .         .      ", smoke)]),
                        Line::from(vec![Span::raw("        "), Span::styled("^", orange), Span::raw("   "), Span::styled("^", yellow), Span::raw("       ")]),
                        Line::from(vec![Span::raw("       "), Span::styled("/\\", red), Span::raw("  "), Span::styled("/\\", yellow), Span::raw("        ")]),
                        Line::from(vec![Span::raw("     "), Span::styled("/  \\", orange), Span::styled("/  \\", yellow), Span::styled(" /\\", red), Span::raw("     ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("/\\ /  \\", red), Span::styled("/\\ ", yellow), Span::styled("/  \\", orange), Span::raw("   ")]),
                        Line::from(vec![Span::raw("   "), Span::styled("/__\\_/\\_", orange), Span::styled("\\__/ ", yellow), Span::styled("_/\\", red), Span::raw("    ")]),
                    ],
                    2 => vec![
                        Line::from(vec![Span::styled("         .       .     ", smoke)]),
                        Line::from(vec![Span::raw("           "), Span::styled("^", red), Span::raw("          ")]),
                        Line::from(vec![Span::raw("        "), Span::styled("/\\", yellow), Span::raw("  "), Span::styled("/\\", orange), Span::raw("       ")]),
                        Line::from(vec![Span::raw("      "), Span::styled("/  \\", red), Span::styled(" /  \\", yellow), Span::styled("/\\", orange), Span::raw("     ")]),
                        Line::from(vec![Span::raw("     "), Span::styled("/\\  /\\", orange), Span::styled("/  \\", yellow), Span::styled("/  \\", red), Span::raw("   ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("\\_\\/  ", red), Span::styled("\\__/ ", yellow), Span::styled("_/\\_\\", orange), Span::raw("   ")]),
                    ],
                    3 => vec![
                        Line::from(vec![Span::styled("       .       .       ", smoke)]),
                        Line::from(vec![Span::raw("         "), Span::styled("^", yellow), Span::raw("    "), Span::styled("^", orange), Span::raw("      ")]),
                        Line::from(vec![Span::raw("       "), Span::styled("/\\", orange), Span::raw("    "), Span::styled("/\\", red), Span::raw("      ")]),
                        Line::from(vec![Span::raw("     "), Span::styled("/\\  \\", red), Span::styled(" /\\ ", yellow), Span::styled("/  \\", orange), Span::raw("    ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("/  \\/\\", orange), Span::styled("/  \\", yellow), Span::styled("/\\  \\", red), Span::raw("  ")]),
                        Line::from(vec![Span::raw("   "), Span::styled("/_/\\__\\", red), Span::styled("\\__/ ", yellow), Span::styled("_/\\_\\", orange), Span::raw("  ")]),
                    ],
                    4 => vec![
                        Line::from(vec![Span::styled("     .           .     ", smoke)]),
                        Line::from(vec![Span::raw("          "), Span::styled("^", orange), Span::raw("           ")]),
                        Line::from(vec![Span::raw("       "), Span::styled("/\\", red), Span::raw("   "), Span::styled("/\\", yellow), Span::raw("       ")]),
                        Line::from(vec![Span::raw("      "), Span::styled("/  \\", orange), Span::styled("/\\ ", yellow), Span::styled("/  \\", red), Span::raw("    ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("/\\ /\\ ", red), Span::styled("/  \\", yellow), Span::styled("/\\ \\", orange), Span::raw("    ")]),
                        Line::from(vec![Span::raw("   "), Span::styled("/__\\/  ", orange), Span::styled("\\__/ ", yellow), Span::styled("_/\\_\\", red), Span::raw("  ")]),
                    ],
                    _ => vec![
                        Line::from(vec![Span::styled("        .          .   ", smoke)]),
                        Line::from(vec![Span::raw("        "), Span::styled("^", red), Span::raw("     "), Span::styled("^", yellow), Span::raw("     ")]),
                        Line::from(vec![Span::raw("      "), Span::styled("/\\", orange), Span::raw("   "), Span::styled("/\\", red), Span::raw("        ")]),
                        Line::from(vec![Span::raw("     "), Span::styled("/  \\", red), Span::styled(" /  \\", yellow), Span::styled("/\\", orange), Span::raw("     ")]),
                        Line::from(vec![Span::raw("    "), Span::styled("/\\ /  \\", orange), Span::styled("/\\ ", yellow), Span::styled("/  \\", red), Span::raw("   ")]),
                        Line::from(vec![Span::raw("   "), Span::styled("/_/\\__/ ", red), Span::styled("\\__/ ", yellow), Span::styled("_/\\", orange), Span::raw("    ")]),
                    ],
                };

                let mut lines = vec![];
                lines.extend(flame_lines);
                lines.push(Line::from(vec![
                    Span::styled("     * ", ember),
                    Span::styled("===", wood),
                    Span::styled("\\____/", ash),
                    Span::styled("===", wood),
                    Span::styled(" *", ember),
                ]));
                lines.push(Line::from(vec![
                    Span::styled("       ", ash),
                    Span::styled("/====\\  /====\\", wood),
                ]));
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(format!("\"{}\"", quote), Style::default().fg(Color::Cyan).add_modifier(Modifier::ITALIC))));
                lines.push(Line::from(""));
                if app.quitting_after_sync {
                    let spinner = ["▰▱▱▱▱▱▱▱", "▰▰▱▱▱▱▱▱", "▰▰▰▱▱▱▱▱", "▰▰▰▰▱▱▱▱",
                                   "▰▰▰▰▰▱▱▱", "▰▰▰▰▰▰▱▱", "▰▰▰▰▰▰▰▱", "▰▰▰▰▰▰▰▰"];
                    let spin = spinner[(app.quit_confirm_ticks / 6) as usize % 8];
                    lines.push(Line::from(Span::styled(
                        format!("{} Sealing the Chronicle before departure…", spin),
                        Style::default().fg(theme.primary).add_modifier(Modifier::BOLD),
                    )));
                } else {
                    lines.push(Line::from(Span::styled("Are you sure you want to quit? [Y/N]", Style::default().fg(Color::White).add_modifier(Modifier::BOLD))));
                }

                if app.config.sync_enabled {
                    lines.push(Line::from("[L] Exit with local save; queued changes retry on the next sync"));
                }
                let p = Paragraph::new(lines)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Center)
                    .wrap(ratatui::widgets::Wrap { trim: false });

                f.render_widget(p, overlay_area);
            }

            // Confirm de archivar proyecto — pregunta antes de mandarlo al baúl de los recuerdos
            if let questline::app::ModalType::ConfirmArchiveProject { ref project_name, .. } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(55, 9, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " [!] Archive Realm ",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Realm: ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(project_name.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  This realm will be moved to the Archives.",
                        Style::default().fg(Color::Rgb(200, 200, 200)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Archive this realm?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // Project Sharing configuration modal
            if let questline::app::ModalType::ProjectSharing { project_id } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(60, 11, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let project = app.projects.iter().find(|p| p.id == project_id);
                let (proj_name, is_shared) = if let Some(p) = project {
                    (p.name.as_str(), p.is_shared)
                } else {
                    ("Unknown Project", false)
                };

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Project Sharing Configuration ",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ));

                let status_text = if is_shared {
                    Span::styled("SHARED (Active)", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                } else {
                    Span::styled("LOCAL ONLY (Inactive)", Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                };

                let action_prompt = if is_shared {
                    "Press [S] to disable sharing and make this project local."
                } else {
                    "Press [S] to enable sharing and publish this project."
                };

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Project: ", Style::default().fg(theme.muted)),
                        Span::styled(proj_name, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Current Status: ", Style::default().fg(theme.muted)),
                        status_text,
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        format!("  {}", action_prompt),
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  [Esc] Cancel / Close",
                        Style::default().fg(theme.muted),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // Invite Member modal
            if let questline::app::ModalType::InviteMember {
                ref identity,
                ref username,
                role_idx,
                project_idx,
                focus_idx,
            } = app.modal_state
            {
                let modal_height = size.height.saturating_sub(2).min(26);
                let area = centered_rect_fixed_height(68, modal_height, size);
                f.render_widget(Clear, area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), area);

                let roles = ["Steward", "Companion", "Observer"];
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.warning))
                    .title(Span::styled(
                        " Invite Companion to Fellowship Project ",
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ));

                let inner_layout = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3), // Project select
                        Constraint::Length(5), // Companion Key + verification fingerprint
                        Constraint::Length(3), // Username input
                        Constraint::Length(3), // Role select
                        Constraint::Length(7), // Role permissions description
                        Constraint::Min(1),    // Help footer
                    ])
                    .split(block.inner(area));

                f.render_widget(block, area);

                let active_projects: Vec<_> = app.projects.iter().filter(|p| !p.archived).collect();
                let project_text = if active_projects.is_empty() {
                    "No active projects available".to_string()
                } else if project_idx < active_projects.len() {
                    let p = active_projects[project_idx];
                    let shared_status = if p.is_shared { " (Shared)" } else { " (Not Shared Yet)" };
                    format!("◀ {} {}  ▶", p.name, shared_status)
                } else {
                    "Invalid selection".to_string()
                };

                let input_project = Paragraph::new(format!("  {}", project_text)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(if focus_idx == 0 {
                            theme.warning
                        } else {
                            theme.muted
                        }))
                        .title(" Project to Share "),
                );
                f.render_widget(input_project, inner_layout[0]);

                let formatted_key = questline::services::identity::format_companion_key(identity);
                let key_status = if identity.is_empty() {
                    "Paste the companion's public key. This is not a Transfer Code.".to_string()
                } else if app.companion_lookup_in_flight.as_deref() == Some(identity.as_str()) {
                    "Valid public key  •  Looking up companion in the background…".to_string()
                } else if app
                    .companion_lookup_cache
                    .as_ref()
                    .is_some_and(|result| {
                        result.identity == *identity && result.encryption_key.is_some()
                    })
                {
                    let fingerprint = questline::services::identity::companion_key_fingerprint(identity)
                        .unwrap_or_else(|_| "UNKNOWN".to_string());
                    format!("Ready for encrypted Fellowship  •  Fingerprint: {fingerprint}")
                } else if let Ok(fingerprint) =
                    questline::services::identity::companion_key_fingerprint(identity)
                {
                    format!("Valid public key  •  Fingerprint: {fingerprint}")
                } else {
                    format!("{} / 64 hexadecimal characters", identity.len())
                };
                let input_identity = Paragraph::new(vec![
                    Line::from(format!("  {formatted_key}")),
                    Line::from(Span::styled(
                        format!("  {key_status}"),
                        Style::default().fg(if identity.len() == 64 {
                            theme.success
                        } else {
                            theme.muted
                        }),
                    )),
                ]).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(if focus_idx == 1 {
                            theme.warning
                        } else {
                            theme.muted
                        }))
                        .title(" Companion Key — Public and Safe to Share "),
                );
                f.render_widget(input_identity, inner_layout[1]);

                let input_username = Paragraph::new(format!("  {}", username)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(if focus_idx == 2 {
                            theme.warning
                        } else {
                            theme.muted
                        }))
                        .title(" Companion Name / Label "),
                );
                f.render_widget(input_username, inner_layout[2]);

                let mut role_spans = Vec::new();
                for (idx, r) in roles.iter().enumerate() {
                    let is_sel = idx == role_idx;
                    let style = if is_sel {
                        Style::default()
                            .fg(theme.warning)
                            .add_modifier(Modifier::BOLD)
                            .bg(theme.panel)
                    } else {
                        Style::default().fg(theme.text)
                    };
                    role_spans.push(Span::styled(format!(" {} ", r), style));
                    if idx < roles.len() - 1 {
                        role_spans.push(Span::styled(" | ", Style::default().fg(theme.muted)));
                    }
                }
                let role_p = Paragraph::new(Line::from(role_spans)).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(if focus_idx == 3 {
                            theme.warning
                        } else {
                            theme.muted
                        }))
                        .title(" Fellowship Role "),
                );
                f.render_widget(role_p, inner_layout[3]);

                let permissions_text = match role_idx {
                    0 => "  Permissions: Administrative Control\n  • Read/Write all tasks and notes\n  • Send messages to Chronicle\n  • Invite new members (Companion/Observer roles)\n  • Cannot delete project or transfer ownership",
                    1 => "  Permissions: Standard Collaborative Control\n  • Read/Write all tasks and notes\n  • Send messages to Chronicle\n  • Cannot manage members or project settings",
                    2 => "  Permissions: Read-Only Access\n  • View project board, tasks, and notes\n  • Read Chronicle messages and activity feed\n  • Cannot add/edit tasks/notes or post messages",
                    _ => "",
                };

                let perm_p = Paragraph::new(permissions_text).block(
                    Block::default()
                        .borders(Borders::ALL)
                        .border_type(BorderType::Rounded)
                        .border_style(Style::default().fg(theme.border))
                        .title(Span::styled(" Selected Role Permissions ", Style::default().fg(theme.warning))),
                );
                f.render_widget(perm_p, inner_layout[4]);

                let first_hint = match focus_idx {
                    0 => "[←/→] choose project",
                    3 => "[←/→] choose role",
                    _ => "Paste/type Companion Key",
                };
                let help_p = Paragraph::new(format!(
                    "  {first_hint}  |  [Tab] navigate  |  [Enter] invite  |  [Esc] cancel"
                ))
                .style(Style::default().fg(theme.muted));
                f.render_widget(help_p, inner_layout[5]);
            }

            // Confirm de borrar proyecto — advertencia roja porque esto no tiene vuelta atrás
            if let questline::app::ModalType::ConfirmDeleteProject { ref project_name, .. } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(55, 10, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Slay Realm Permanently ",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Realm: ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(project_name.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  WARNING: This action is PERMANENT and cannot be undone!",
                        Style::default().fg(Color::LightRed).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(Span::styled(
                        "  All tasks, notes and milestones will be lost forever.",
                        Style::default().fg(Color::Rgb(200, 200, 200)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Slay this realm forever?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            if let questline::app::ModalType::ConfirmRemoveFellowshipMember {
                ref member_username,
                ..
            } = app.modal_state
            {
                let overlay_area = centered_rect_fixed_height(62, 11, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(
                    Block::default().style(Style::default().bg(theme.background)),
                    overlay_area,
                );
                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Red))
                    .title(" Remove Fellowship Companion ");
                let lines = vec![
                    Line::from(""),
                    Line::from(format!("  Remove {member_username} from this campaign?")),
                    Line::from(""),
                    Line::from("  Questline will generate a new project key and route."),
                    Line::from("  Every remaining companion must have an encryption key."),
                    Line::from("  Previously downloaded content cannot be revoked."),
                    Line::from(""),
                    Line::from("  Continue?  [Y] Yes   [N] No / Esc"),
                ];
                f.render_widget(
                    Paragraph::new(lines)
                        .block(block)
                        .wrap(ratatui::widgets::Wrap { trim: false }),
                    overlay_area,
                );
            }

            // Confirm de conquistar campaña — acción irreversible pero gloriosa
            if let questline::app::ModalType::ConfirmConquerProject { ref project_name, .. } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(58, 11, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Rgb(56, 189, 248)).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Conquer Campaign ",
                        Style::default().fg(Color::Rgb(56, 189, 248)).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Campaign: ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(project_name.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  This campaign will be marked as complete and archived.",
                        Style::default().fg(Color::Rgb(200, 200, 200)),
                    )),
                    Line::from(Span::styled(
                        "  You will earn 200 XP and +20 Tree Growth.",
                        Style::default().fg(Color::Rgb(56, 189, 248)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Conquer this campaign?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Rgb(56, 189, 248)).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // Confirm de borrar codex — las notas adentro no se pierden, solo quedan sin grupo
            if let questline::app::ModalType::ConfirmDeleteCodex { ref codex_name, .. } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(55, 9, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Delete Codex ",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  Codex: ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(codex_name.clone(), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Scrolls inside will become ungrouped, not deleted.",
                        Style::default().fg(Color::Rgb(200, 200, 200)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Delete this codex?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // Confirmación para podar tareas completadas viejas — reduce el tamaño del backup
            if let questline::app::ModalType::ConfirmPruneTasks { days, count } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(55, 10, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Prune Old Completed Tasks ",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));

                let task_noun = if count == 1 { "task" } else { "tasks" };
                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled(format!("  {} completed {}", count, task_noun), Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
                        Span::styled(format!(" older than {} days will be deleted.", days), Style::default().fg(Color::Rgb(200, 200, 200))),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  This frees up backup space. Action cannot be undone.",
                        Style::default().fg(Color::Rgb(180, 180, 180)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Prune completed tasks?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            if let questline::app::ModalType::ConfirmCleanupLocalHistory {
                sync_logs,
                processed_events,
                revisions,
            } = app.modal_state
            {
                let overlay_area = centered_rect_fixed_height(62, 12, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(
                    Block::default().style(Style::default().bg(theme.background)),
                    overlay_area,
                );

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Clean Local History ",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(Span::styled(
                        "  This removes disposable local history only.",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(format!("  Synced sync logs:      {}", sync_logs)),
                    Line::from(format!("  Processed remote IDs:  {}", processed_events)),
                    Line::from(format!("  Revisions:             {}", revisions)),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Keeps current tasks, scrolls, projects, codices, XP, lore, and journals.",
                        Style::default().fg(Color::Rgb(180, 180, 180)),
                    )),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Clean local history?  [Y] Yes   [N] No / Esc",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    )),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // Avisa que hay una versión nueva disponible — Y para instalar directo desde el app
            if let questline::app::ModalType::UpdateAvailable { ref latest_version } = app.modal_state {
                let overlay_area = centered_rect_fixed_height(62, 12, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let install_cmd = match std::env::consts::OS {
                    "windows" => "irm https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.ps1 | iex",
                    _ => "curl -fsSL https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.sh | bash",
                };

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " * Update Available ",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ));

                let lines = vec![
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  New version : ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(latest_version.clone(), Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)),
                    ]),
                    Line::from(vec![
                        Span::styled("  Installed   : ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(env!("CARGO_PKG_VERSION"), Style::default().fg(Color::Rgb(200, 200, 200))),
                    ]),
                    Line::from(""),
                    Line::from(Span::styled(
                        "  Install now? [Y] Yes — exit & update    [N] Skip",
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    )),
                    Line::from(""),
                    Line::from(vec![
                        Span::styled("  $ ", Style::default().fg(Color::Rgb(140, 140, 140))),
                        Span::styled(install_cmd, Style::default().fg(Color::Cyan)),
                    ]),
                ];

                let p = Paragraph::new(lines)
                    .block(block)
                    .wrap(ratatui::widgets::Wrap { trim: false });
                f.render_widget(p, overlay_area);
            }

            // One paged shortcut reference for the whole application. The first page
            // separates global bindings from local ones; the remaining pages inventory
            // every screen so a local key is never mistaken for an app-wide command.
            if let questline::app::ModalType::KeyboardHelp = app.modal_state {
                use questline::app::SHORTCUT_HELP_PAGE_COUNT;
                let overlay_area = questline::screens::intro::centered_rect(88, 82, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let page = app.shortcut_help_page.min(SHORTCUT_HELP_PAGE_COUNT - 1);
                let (page_title, entries): (&str, Vec<(&str, &str)>) = match page {
                    0 => ("Global conventions", vec![
                        ("GLOBAL · AVAILABLE OUTSIDE TEXT FIELDS", ""),
                        ("F1", "Open or close this shortcut reference"),
                        ("?", "Open the About tab"),
                        ("Ctrl+P / Ctrl+K / :", "Open the command palette"),
                        ("/", "Search everywhere"),
                        ("Ctrl+N", "Create a quick Scroll"),
                        ("Ctrl+T", "Create a Quest"),
                        ("Ctrl+Y", "Sync now"),
                        ("1–9", "Open a main section (outside Campaign Workspace)"),
                        ("q / Q", "Quit safely and sync before exit"),
                        ("", ""),
                        ("CONSISTENT LOCAL CONVENTIONS", ""),
                        ("↑ ↓ / j k", "Move through lists"),
                        ("← → / h l", "Move between panes or choices"),
                        ("Enter", "Open, edit, or confirm the selected item"),
                        ("Space", "Toggle the selected item"),
                        ("Tab / Shift+Tab", "Next / previous pane or form field"),
                        ("n / e / Delete", "New / edit / remove in the active screen"),
                        ("Esc", "Close, cancel, or return to the parent view"),
                        ("", "Plain letters are local; media controls only work in Soundscapes."),
                    ]),
                    1 => ("Home & Campaigns", vec![
                        ("DASHBOARD", ""),
                        ("↑ ↓ / j k", "Select a Quest or Sidequest"),
                        ("Enter", "Open the selected Quest"),
                        ("Space", "Complete / reopen the selection"),
                        ("n", "Create a Sidequest"),
                        ("r", "Write the daily reflection"),
                        ("w", "Water The Evergrowth"),
                        ("h", "Open hydration settings"),
                        ("o", "Open the planned Main Quest"),
                        ("e", "Cycle the ambient effect"),
                        ("m", "Cycle Dashboard layout"),
                        ("z / Z", "Defer selected Quest one day / one week"),
                        ("Delete", "Remove selected Sidequest"),
                        ("", ""),
                        ("CAMPAIGNS", ""),
                        ("↑ ↓ / j k", "Select All Campaigns or a Campaign"),
                        ("Enter", "Open the selected Campaign"),
                        ("n / e", "Create / edit a Campaign"),
                        ("d", "Archive the selected Campaign"),
                        ("A", "Open archived Campaigns"),
                        ("f", "Start Focus for the selected Campaign"),
                        ("t", "Create a Campaign from a template"),
                        ("C", "Open the Campaign calendar"),
                        ("s / S", "Share the selected Campaign"),
                        ("Delete", "Delete an archived Campaign"),
                    ]),
                    2 => ("Campaign · Overview & Quests", vec![
                        ("CAMPAIGN NAVIGATION", ""),
                        ("1–6", "Overview, Quests, Scrolls, Treasury, Atlas, Chronicles"),
                        ("Tab / Shift+Tab", "Cycle sidebar and content panes"),
                        ("↑ ↓ / j k", "Select an item"),
                        ("C", "Open Quest calendar"),
                        ("B", "Open Council Briefing (shared Campaign)"),
                        ("/", "Search within the Campaign"),
                        ("Esc", "Step back, then leave the Campaign"),
                        ("", ""),
                        ("OVERVIEW / MILESTONES", ""),
                        ("m", "Create a Milestone"),
                        ("Space", "Complete / reopen a Milestone"),
                        ("Delete", "Remove a Milestone"),
                        ("c", "Conquer the Campaign"),
                        ("", ""),
                        ("QUESTS / STEPS", ""),
                        ("n / e / Delete", "Create / edit / remove"),
                        ("Enter", "Edit in Ledger; open steps in Kanban"),
                        ("Space", "Complete / reopen"),
                        ("→ / ←", "Open steps / return to Quests"),
                        ("+", "Add a step"),
                        ("m", "Move to top level or into another Quest"),
                        ("f / s", "Cycle filter / sort"),
                        ("g / Shift+G", "Advance / reverse Quest stance"),
                        ("K / L", "Toggle Kanban / link blockers"),
                        ("a / c", "Assign / open Quest Council when shared"),
                    ]),
                    3 => ("Campaign · Scrolls, Treasury & Atlas", vec![
                        ("SCROLLS / CODEX", ""),
                        ("n / Enter", "New Scroll / open selected Scroll or Codex"),
                        ("e / Delete", "Edit or rename / remove"),
                        ("d", "Create a Codex"),
                        ("r", "Move a Scroll or Codex"),
                        ("← →", "Parent / child Codex"),
                        ("s", "Share selected Scroll"),
                        ("", ""),
                        ("CHRONICLES", ""),
                        ("n / e / Delete", "Create / edit / remove an entry"),
                        ("v", "Change entry visibility"),
                        ("", ""),
                        ("TREASURY", ""),
                        ("n / e / d", "Record / edit / delete an entry"),
                        ("a / p", "Approve / settle an entry"),
                        ("B / c / A", "Budgets / categories / add account"),
                        ("E", "View all accounts and edit name / type"),
                        ("$", "Switch currency"),
                        ("f / F / g / s", "Filter type / status / account; sort"),
                        ("x", "Export ledger"),
                        ("", ""),
                        ("ATLAS / CARTOGRAPHER", ""),
                        ("n / a", "New sibling (or Chart) / child branch"),
                        ("Enter / Space", "Fold / mark a branch"),
                        ("e / Delete", "Rename / remove"),
                        ("J / K", "Move among siblings"),
                        ("y / x", "Copy / export the active Chart"),
                        ("t / # / Alt+↑ ↓", "Cycle mark / number siblings / adjust stars"),
                        ("H / Ctrl+H / B", "Hide branch / show hidden / color subtree"),
                        ("Ctrl+arrows / c / C", "Pan view / center / lock active at center"),
                        ("m or ~ / g / G", "Root / first / last branch"),
                        ("w W / z Z / |", "Node width / line spacing / aligned levels"),
                    ]),
                    4 => ("Character, Library & Focus", vec![
                        ("CHARACTER", ""),
                        ("Tab / Shift+Tab", "Cycle character panes"),
                        ("↑ ↓ / j k", "Navigate the focused pane"),
                        ("← → / h l", "Change the active choice"),
                        ("s", "Choose specialization when available"),
                        ("t", "Change title when available"),
                        ("", ""),
                        ("LIBRARY", ""),
                        ("Tab / Shift+Tab", "Cycle Library columns"),
                        ("↑ ↓ / j k", "Select an entry"),
                        ("Enter / Space", "Start or inspect the selection"),
                        ("g", "Open Legendary Relics"),
                        ("", ""),
                        ("LEGENDS", ""),
                        ("↑ ↓ / j k", "Browse Legendary Relics"),
                        ("", ""),
                        ("ARCHIVE", ""),
                        ("↑ ↓ / j k", "Select an archived Campaign"),
                        ("r", "Restore selected Campaign"),
                        ("Delete", "Permanently delete selected Campaign"),
                        ("", ""),
                        ("FOCUS", ""),
                        ("← → / h l", "Choose duration, Campaign, Quest, or sound"),
                        ("↑ ↓ / j k", "Change the selected option"),
                        ("Enter", "Start the session"),
                        ("p", "Pause / resume an active session"),
                        ("Esc", "Cancel or leave Focus"),
                    ]),
                    5 => ("Fellowship & Great Chronicle", vec![
                        ("FELLOWSHIP", ""),
                        ("c / i / p / a / s", "Chat / invites / companions / activity / search"),
                        ("t / y / b", "Treasury / My Quests / notices"),
                        ("← → / Tab", "Move between Campaigns and content"),
                        ("↑ ↓ / j k", "Select a Campaign, message, or member"),
                        ("Enter", "Compose, open, or activate the selection"),
                        ("v", "Share a Campaign"),
                        ("K", "Open the selected Campaign in Kanban"),
                        ("r", "React to chat or refresh companions"),
                        ("x", "Remove selected companion (owner)"),
                        ("f / u / A", "Filter notices / toggle unread / mark all read"),
                        ("", ""),
                        ("GREAT CHRONICLE", ""),
                        ("Tab / ← →", "Switch Realm feed and chapter panel"),
                        ("↑ ↓ / j k", "Scroll the focused panel"),
                        ("r / R", "Refresh Realm activity"),
                        ("p / P", "Cycle Chronicle privacy"),
                        ("x / X", "Replay Story So Far and Chapter One"),
                    ]),
                    6 => ("Soundscapes, Settings & About", vec![
                        ("SOUNDSCAPES · MEDIA KEYS ARE LOCAL HERE", ""),
                        ("← → / ↑ ↓", "Select a soundscape"),
                        ("Enter", "Play selected soundscape"),
                        ("p / s", "Pause / stop"),
                        ("b / n", "Previous / next media or local track"),
                        ("j / k", "Select local tracks"),
                        ("r", "Random local-folder playback"),
                        ("f / o", "Local folder / open Stash in SpectrumOS"),
                        ("+ / - / *", "Volume up / down / reset to 50%"),
                        ("", ""),
                        ("SETTINGS", ""),
                        ("Tab / Shift+Tab", "Cycle settings groups"),
                        ("↑ ↓ / j k", "Select a setting"),
                        ("← → / Enter / Space", "Change or toggle a setting"),
                        ("+ / -", "Increase / decrease the selected value"),
                        ("n", "Cycle the selected notification option"),
                        ("", ""),
                        ("SYNC", ""),
                        ("Enter", "Sync now"),
                        ("s / a", "Toggle cloud sync / automatic sync"),
                        ("n / t / T", "OS alerts / task alerts / test alert"),
                        ("c / u", "Copy Companion Key / edit server URL"),
                        ("b / r / R", "Cloud backup / restore / reset"),
                        ("e / i", "Export / import profile"),
                        ("p / C", "Prune old Quests / clean local sync history"),
                        ("", "ABOUT: use r to send a bug or feedback report."),
                    ]),
                    7 => ("Scroll Editor", vec![
                        ("INSERT MODE", ""),
                        ("Type / Enter / Backspace", "Edit text normally"),
                        ("Ctrl+S", "Save"),
                        ("Ctrl+Z / Ctrl+R", "Undo / redo"),
                        ("Ctrl+C / Ctrl+X / Ctrl+V", "Copy / cut / paste"),
                        ("Esc", "Return to Normal mode"),
                        ("", ""),
                        ("NORMAL MODE · VIM-STYLE", ""),
                        ("h j k l / arrows", "Move cursor"),
                        ("i / a / I / A", "Enter Insert mode"),
                        ("o / O", "Open a line below / above"),
                        ("w / b / e", "Move by word"),
                        ("0 / $ / gg / G", "Move to line/file edges"),
                        ("x / X / dd / dw / d$", "Delete"),
                        ("cc / cw / c$ / ciw", "Change"),
                        ("yy / Y", "Yank line"),
                        ("p / P", "Paste after / before"),
                        ("u / Ctrl+R", "Undo / redo"),
                        ("v / V", "Character / line Visual mode"),
                        ("?", "Open the editor-specific help"),
                        ("Esc", "Close a clean editor from Normal mode"),
                    ]),
                    _ => ("Welcome, forms & mini-games", vec![
                        ("WELCOME / RESTORE / ONBOARDING", ""),
                        ("Tab / Shift+Tab", "Move between fields"),
                        ("↑ ↓ / ← →", "Move through choices"),
                        ("Enter / Space", "Select or continue"),
                        ("Esc", "Return to the previous step"),
                        ("q", "Quit from the Gateway"),
                        ("", ""),
                        ("DIALOGS & FORMS", ""),
                        ("Tab / Shift+Tab", "Next / previous field"),
                        ("↑ ↓ / ← →", "Select or adjust a value"),
                        ("Enter", "Confirm, advance, or save"),
                        ("Esc", "Cancel or close"),
                        ("Ctrl+Backspace", "Delete the previous word in text fields"),
                        ("y / n", "Confirm / decline yes-no dialogs"),
                        ("", ""),
                        ("THE GREAT BACKLOG / ARCHIVE GAME", ""),
                        ("?", "Open the game-specific command help"),
                        ("Type commands + Enter", "Act in The Great Backlog"),
                        ("arrows / h j k l", "Move in the Archive game"),
                        ("p", "Use class power in the Archive game"),
                        ("q / Esc", "Leave a mini-game"),
                    ]),
                };

                let (page_title, entries) = if page == 6 && questline::audio::mpris_player::uses_stash() {
                    let mut entries = entries;
                    let settings = entries.iter().position(|entry| entry.0 == "SETTINGS").unwrap_or(0);
                    entries.splice(..settings, [
                        ("STASH", ""),
                        ("Enter", "Play the selected library track"),
                        ("p / Space", "Play / pause Stash"),
                        ("b / n", "Previous / next Stash track"),
                        ("s", "Pause Stash"),
                        ("Up / Down", "Select a library track"),
                        ("/ / f / r", "Search / add music folder / rescan"),
                        ("+ / -", "Adjust Stash volume"),
                        ("", "Focus sounds are available in Focus sessions."),
                        ("", ""),
                    ]);
                    ("Stash, Settings & About", entries)
                } else { (page_title, entries) };

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        format!(" Shortcuts · {} · {}/{} ", page_title, page + 1, SHORTCUT_HELP_PAGE_COUNT),
                        Style::default().fg(Color::White).add_modifier(Modifier::BOLD),
                    ));

                let mut lines = Vec::new();
                for (key, description) in entries {
                    if description.is_empty() && !key.is_empty() {
                        lines.push(Line::from(Span::styled(
                            key,
                            Style::default().fg(theme.secondary).add_modifier(Modifier::BOLD),
                        )));
                    } else if key.is_empty() {
                        lines.push(Line::from(Span::styled(description, Style::default().fg(Color::Rgb(130, 130, 130)))));
                    } else {
                        lines.push(Line::from(vec![
                            Span::styled(format!("  {:<22}", key), Style::default().fg(theme.primary).add_modifier(Modifier::BOLD)),
                            Span::styled(description, Style::default().fg(Color::White)),
                        ]));
                    }
                }
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "←/→ or Tab: change page   Home: global   F1/Esc/Enter: close",
                    Style::default().fg(Color::Rgb(140, 140, 140)),
                )));

                let p = Paragraph::new(lines)
                    .block(block)
                    .alignment(ratatui::layout::Alignment::Left)
                    .wrap(ratatui::widgets::Wrap { trim: false })
                    .style(Style::default().fg(Color::White));

                f.render_widget(p, overlay_area);
            }

            // Modal de bug report — manda feedback al servidor de Questline sin salir del app
            if let Some(ref modal) = app.bug_report_modal {
                let overlay_area = centered_rect_fixed_height(70, 22, size);
                f.render_widget(Clear, overlay_area);
                f.render_widget(Block::default().style(Style::default().bg(theme.background)), overlay_area);

                let block = Block::default()
                    .borders(Borders::ALL)
                    .border_type(BorderType::Thick)
                    .border_style(Style::default().fg(theme.primary).add_modifier(Modifier::BOLD))
                    .title(Span::styled(
                        " Send Report to Questline ",
                        Style::default().fg(Color::Yellow).add_modifier(Modifier::BOLD),
                    ));

                let inner = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(3), // type selector
                        Constraint::Min(1),    // description
                        Constraint::Length(3), // footer
                    ])
                    .margin(1)
                    .split(overlay_area);

                // Selector de tipo: Bug / Feature / Feedback — resaltado con bg del tema
                let types = [
                    questline::app::ReportType::Bug,
                    questline::app::ReportType::Feature,
                    questline::app::ReportType::Feedback,
                ];
                let type_spans: Vec<Span> = types.iter().flat_map(|t| {
                    let selected = *t == modal.report_type;
                    let style = if selected {
                        theme.primary_selected_style()
                    } else {
                        Style::default().fg(Color::Rgb(140, 140, 140))
                    };
                    vec![Span::styled(format!(" {} ", t.label()), style), Span::raw("  ")]
                }).collect();
                let type_p = Paragraph::new(Line::from(type_spans))
                    .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)).title(" Type  [←/→] "));
                f.render_widget(type_p, inner[0]);

                // El área de descripción muestra el estado del envío si ya se mandó el reporte
                let desc_display = format!("{}_", modal.description);
                let desc_content = if let Some(ref status) = modal.status {
                    let style = if status.starts_with("Report sent") {
                        Style::default().fg(Color::Green).add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(Color::Red)
                    };
                    Paragraph::new(Span::styled(status.as_str(), style))
                        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)))
                        .wrap(ratatui::widgets::Wrap { trim: false })
                } else {
                    Paragraph::new(desc_display.as_str())
                        .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(theme.primary)).title(" Description "))
                        .wrap(ratatui::widgets::Wrap { trim: false })
                        .style(Style::default().fg(Color::White))
                };
                f.render_widget(desc_content, inner[1]);

                // Footer
                let footer_text = if modal.status.is_some() {
                    "Press any key to close"
                } else {
                    "[Ctrl+S] Send  |  [Esc] Cancel  |  [Enter] New line"
                };
                let footer_p = Paragraph::new(Span::styled(footer_text, Style::default().fg(Color::Rgb(140, 140, 140))))
                    .block(Block::default().borders(Borders::ALL).border_style(Style::default().fg(Color::DarkGray)))
                    .alignment(ratatui::layout::Alignment::Center);
                f.render_widget(footer_p, inner[2]);

                f.render_widget(block, overlay_area);
            }
        })?;
    }

    // Para el audio limpiamente antes de soltar la terminal
    app.audio_player.stop();

    // Restaura la terminal a su estado normal — sin esto la consola queda cagada
    write_terminal_seq("\x1b]111\x07");
    disable_raw_mode()?;
    execute!(
        terminal.backend_mut(),
        DisableMouseCapture,
        DisableBracketedPaste,
        LeaveAlternateScreen
    )?;
    terminal.show_cursor()?;

    if app.quit_completed_sync {
        println!("\n  ✓ Chronicle saved locally and synchronized.\n");
    } else if app.should_quit {
        println!("\n  ✓ Chronicle saved locally.\n");
    }

    // Si el usuario aceptó el update, corre el installer después de limpiar la terminal
    if app.run_installer_on_exit {
        println!("\n  Running installer...\n");
        match std::env::consts::OS {
            "windows" => {
                let _ = std::process::Command::new("powershell")
                    .args(["-Command", "irm https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.ps1 | iex"])
                    .status();
            }
            _ => {
                let _ = std::process::Command::new("sh")
                    .arg("-c")
                    .arg("curl -fsSL https://raw.githubusercontent.com/gibranlp/Questline-cli/main/server/install.sh | bash")
                    .status();
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod cli_tests {
    use super::{CliOptions, parse_cli_options};

    #[test]
    fn profile_flag_can_precede_or_follow_a_command() {
        assert_eq!(
            parse_cli_options(["--profile", "Alice", "--version"].map(String::from)).unwrap(),
            CliOptions {
                profile: Some("Alice".to_string()),
                command: Some("--version".to_string()),
                command_args: Vec::new(),
            }
        );
        assert_eq!(
            parse_cli_options(["backup", "-p", "bob"].map(String::from)).unwrap(),
            CliOptions {
                profile: Some("bob".to_string()),
                command: Some("backup".to_string()),
                command_args: Vec::new(),
            }
        );
        assert_eq!(
            parse_cli_options(["--profile=steward"].map(String::from)).unwrap(),
            CliOptions {
                profile: Some("steward".to_string()),
                command: None,
                command_args: Vec::new(),
            }
        );
        assert_eq!(
            parse_cli_options(
                [
                    "campaign-import",
                    "planning.json",
                    "--confirm",
                    "--profile",
                    "Alice",
                ]
                .map(String::from)
            )
            .unwrap(),
            CliOptions {
                profile: Some("Alice".to_string()),
                command: Some("campaign-import".to_string()),
                command_args: vec!["planning.json".to_string(), "--confirm".to_string()],
            }
        );
    }

    #[test]
    fn profile_flag_rejects_missing_duplicate_and_extra_values() {
        assert!(parse_cli_options(["--profile"].map(String::from)).is_err());
        assert!(parse_cli_options(["--profile", "one", "-p", "two"].map(String::from)).is_err());
        assert!(parse_cli_options(["export", "backup"].map(String::from)).is_err());
        assert!(parse_cli_options(["campaign-import"].map(String::from)).is_err());
        assert!(parse_cli_options(["archive", "open"].map(String::from)).is_err());
        assert!(parse_cli_options(["backlog", "descend"].map(String::from)).is_err());
        assert!(
            parse_cli_options(["campaign-import", "file.json", "--force"].map(String::from))
                .is_err()
        );
        assert!(parse_cli_options(["calendar-import", "Campaign"].map(String::from)).is_err());
        assert!(
            parse_cli_options(
                ["calendar-import", "Campaign", "events.ics", "--reconcile"].map(String::from)
            )
            .is_ok()
        );
        assert!(
            parse_cli_options(
                ["calendar-import", "Campaign", "events.ics", "--force"].map(String::from)
            )
            .is_err()
        );
    }

    // Los dos easter eggs parsean como cualquier subcomando pero nunca salen en
    // --help. Si alguien los agrega ahí, este test no lo atrapa; el de abajo sí.
    #[test]
    fn fellowship_launcher_accepts_an_optional_campaign_uuid() {
        let id = "12345678-1234-5678-9abc-123456789abc";
        let parsed = parse_cli_options(["--profile", "companion", "open-fellowship", id].map(String::from)).unwrap();
        assert_eq!(parsed.command.as_deref(), Some("open-fellowship"));
        assert_eq!(parsed.command_args, [id]);
        assert!(parse_cli_options(["open-fellowship"].map(String::from)).is_ok());
        assert!(parse_cli_options(["open-fellowship", "not-an-id"].map(String::from)).is_err());
    }

    #[test]
    fn hidden_games_parse_as_bare_subcommands() {
        for command in ["archive", "backlog"] {
            let parsed = parse_cli_options([command].map(String::from)).unwrap();
            assert_eq!(parsed.command.as_deref(), Some(command));
            assert!(parsed.command_args.is_empty());
        }
    }
}
