//! rwb — entry point.
//!
//! This binary is a thin shell: parse CLI args, load config,
//! then hand control to the GUI application loop.

use clap::Parser;
use log::info;

/// A minimal, keyboard-driven web browser built in Rust.
#[derive(Parser, Debug)]
#[command(name = "rwb", version, about, long_about = None)]
struct Cli {
    /// URL to open on launch (overrides homepage in config).
    #[arg(value_name = "URL")]
    url: Option<String>,

    /// Path to an alternate config file.
    #[arg(short, long, value_name = "FILE")]
    config: Option<std::path::PathBuf>,

    /// Dump parsed DOM to stdout and exit (headless).
    #[arg(long)]
    dump_dom: bool,

    /// Increase log verbosity (-v, -vv, -vvv).
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,
}

fn init_logger(verbosity: u8) {
    let filter = match verbosity {
        0 => "rwb=info",
        1 => "rwb=debug",
        2 => "rwb=trace",
        _ => "trace",
    };
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(filter))
        .format_timestamp_millis()
        .init();
}

fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    init_logger(cli.verbose);

    // ── Load configuration ──────────────────────────────────────────
    let cfg = match &cli.config {
        Some(path) => rwb::config::Config::from_file(path)?,
        None => rwb::config::Config::load()?,
    };
    info!("config loaded: homepage={}", cfg.general.homepage);

    // ── Headless: dump DOM ──────────────────────────────────────────
    if cli.dump_dom {
        let url = cli
            .url
            .as_deref()
            .unwrap_or(&cfg.general.homepage);
        let fetch = rwb::network::fetch_url_blocking(url)?;
        let dom = rwb::parser::parse_html(&fetch.body);
        println!("{dom:#?}");
        return Ok(());
    }

    // ── GUI mode ────────────────────────────────────────────────────
    #[cfg(feature = "gui")]
    {
        let start_url = cli
            .url
            .unwrap_or_else(|| cfg.general.homepage.clone());

        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("rwb")
                .with_inner_size([1280.0, 800.0])
                .with_min_inner_size([640.0, 400.0]),
            ..Default::default()
        };

        eframe::run_native(
            "rwb",
            options,
            Box::new(move |cc| Ok(Box::new(rwb::app::BrowserApp::new(cc, cfg, start_url)))),
        )
        .map_err(|e| anyhow::anyhow!("eframe error: {e}"))?;
    }

    #[cfg(not(feature = "gui"))]
    {
        anyhow::bail!("rwb was compiled without GUI support. Rebuild with `--features gui`.");
    }

    Ok(())
}
