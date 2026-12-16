mod commands;
mod config;
mod error;
mod platforms;
mod store;
mod stores;
mod utils;
mod web;

use anyhow::Result;
use clap::{Parser, Subcommand};
use console::style;

#[derive(Parser)]
#[command(
    name = "shipper",
    about = "Ship your mobile apps to stores from your Mac",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,

    /// Verbose output
    #[arg(short, long, global = true)]
    verbose: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Deploy your app to stores
    Deploy {
        #[command(subcommand)]
        platform: DeployTarget,

        /// Show what would happen without actually building or uploading
        #[arg(long, global = true)]
        dry_run: bool,
    },
    /// Initialize shipper in the current project
    Init,
    /// Validate shipper.toml and ~/.shipper/config.toml
    Validate,
    /// Start the local web UI in the foreground (Ctrl+C stops it)
    Web {
        /// Address to listen on (use 0.0.0.0 to allow other machines)
        #[arg(long, default_value = web::DEFAULT_HOST)]
        host: String,
        /// Port to listen on
        #[arg(long, default_value_t = web::DEFAULT_PORT)]
        port: u16,
        /// Don't open the browser automatically
        #[arg(long)]
        no_open: bool,
        /// Create a new access token (signs out every open browser tab)
        #[arg(long)]
        new_token: bool,
        /// Internal: run as the background service
        #[arg(long, hide = true)]
        background: bool,
    },
    /// Run the web UI as a background service
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
    /// Check that the build tools shipper needs are installed
    Doctor,
}

#[derive(Subcommand)]
enum ServiceAction {
    /// Start the web UI in the background
    Start {
        #[arg(long, default_value = web::DEFAULT_HOST)]
        host: String,
        #[arg(long, default_value_t = web::DEFAULT_PORT)]
        port: u16,
        /// Open the browser once it is running
        #[arg(long)]
        open: bool,
    },
    /// Stop the background web UI
    Stop,
    /// Restart the background web UI
    Restart {
        #[arg(long, default_value = web::DEFAULT_HOST)]
        host: String,
        #[arg(long, default_value_t = web::DEFAULT_PORT)]
        port: u16,
    },
    /// Show whether the web UI is running, and its URL
    Status,
    /// Start the web UI automatically at login (launchd / systemd --user)
    Install {
        #[arg(long, default_value = web::DEFAULT_HOST)]
        host: String,
        #[arg(long, default_value_t = web::DEFAULT_PORT)]
        port: u16,
    },
    /// Remove the login service
    Uninstall,
}

#[derive(Subcommand, Clone)]
pub enum DeployTarget {
    /// Build and submit iOS app to TestFlight / App Store
    Ios,
    /// Build and submit Android app to Play Store
    Android,
    /// Deploy iOS and Android in parallel
    All,
}

#[tokio::main]
async fn main() -> Result<()> {
    // reqwest is built without a bundled crypto provider (so we don't pull in
    // aws-lc-rs, whose OpenSSL-style licence and C build we avoid); install
    // ring as the process-wide default before any HTTPS. rustls marks ring's
    // provider deprecated only because it lacks post-quantum key exchange,
    // which the App Store / Play / Telegram APIs don't require.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();

    let cli = Cli::parse();

    // Load the global config before the logger so `global.log_level` can
    // set the default filter. Project config (shipper.toml) is loaded later
    // inside each subcommand and may legitimately be absent (e.g. `init`).
    let global = config::load_global_or_default();
    utils::logger::init(cli.verbose, &global.global.log_level);

    // Deploys started by the web UI stream their output to the browser; the
    // banner would only add noise there.
    let web_child = std::env::var_os(store::RUN_ID_ENV).is_some();
    let background = matches!(
        cli.command,
        Commands::Web {
            background: true,
            ..
        }
    );
    if !web_child && !background {
        print_banner();
    }

    match cli.command {
        Commands::Deploy { platform, dry_run } => {
            if dry_run {
                commands::deploy::dry_run(platform, global)?;
            } else {
                commands::deploy::run(platform, global).await?;
            }
        }
        Commands::Init => {
            commands::init::run().await?;
        }
        Commands::Validate => {
            commands::validate::run()?;
        }
        Commands::Web {
            host,
            port,
            no_open,
            new_token,
            background,
        } => {
            if new_token {
                web::service::rotate_token_cli()?;
            }
            web::serve(web::ServeOptions {
                host,
                port,
                open: !no_open && !background,
                background,
            })
            .await?;
        }
        Commands::Service { action } => match action {
            ServiceAction::Start { host, port, open } => {
                web::service::start(&host, port, open).await?
            }
            ServiceAction::Stop => web::service::stop().await?,
            ServiceAction::Restart { host, port } => {
                web::service::stop().await?;
                web::service::start(&host, port, false).await?;
            }
            ServiceAction::Status => web::service::status().await?,
            ServiceAction::Install { host, port } => web::service::install(&host, port).await?,
            ServiceAction::Uninstall => web::service::uninstall().await?,
        },
        Commands::Doctor => {
            web::doctor_cli().await?;
        }
    }

    Ok(())
}

fn print_banner() {
    let version = env!("CARGO_PKG_VERSION");

    // Stars
    println!(
        "  {}   {}   {}   {}",
        style("·").dim(),
        style("*").yellow().dim(),
        style("·").dim(),
        style("*").yellow().dim()
    );
    // Nose cone (7 spaces, centered over 5-wide body)
    println!(
        "       {}{}{}",
        style("╱").cyan(),
        style("▲").cyan().bold(),
        style("╲").cyan()
    );
    // Window — "APP" being shipped
    println!(
        "      {}{}{}  {} {}",
        style("│").cyan(),
        style("APP").cyan().bold(),
        style("│").cyan(),
        style("shipper").bold(),
        style(version).dim()
    );
    // Separator
    println!(
        "      {}───{}  {}",
        style("│").cyan(),
        style("│").cyan(),
        style("ship it.").dim()
    );
    // Base
    println!("      {}─┬─{}", style("╰").cyan(), style("╯").cyan());
    // Exhaust
    println!("        {}", style("│").dim());
    // Flames
    println!(
        "       {}{}{}",
        style("╱").yellow(),
        style("│").yellow(),
        style("╲").yellow()
    );
    // Sparks
    println!(
        "      {} {} {}",
        style("·").yellow().dim(),
        style("·").yellow().dim(),
        style("·").yellow().dim()
    );
    println!();
}
