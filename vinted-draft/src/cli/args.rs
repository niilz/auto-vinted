use super::*;
use clap::{Args, Parser, Subcommand};
use vinted_draft::values::{MeasurementArg, Price};

#[derive(Parser)]
#[command(
    version,
    about = "Fotos verarbeiten und das Vinted-Formular zur manuellen Prüfung ausfüllen"
)]
pub(super) enum Cli {
    Analyze {
        photo: PathBuf,
    },
    Preview {
        photo: PathBuf,
    },
    Grid {
        photo: PathBuf,
        analysis: PathBuf,
        #[arg(long)]
        out_dir: PathBuf,
    },
    Crop {
        photo: PathBuf,
        analysis: PathBuf,
        #[arg(long)]
        out: PathBuf,
    },
    Measure(MeasureArgs),
    Materials(MaterialsArgs),
    Bridge(BridgeArgs),
    BridgeExec {
        #[command(flatten)]
        connection: Connection,
        #[command(subcommand)]
        action: Action,
    },
    Create(Box<Create>),
}
#[derive(Args)]
pub(super) struct MeasureArgs {
    pub photo: PathBuf,
    pub analysis_path: PathBuf,
    #[arg(long = "input")]
    pub input_path: PathBuf,
    #[arg(long)]
    pub overlay: Option<PathBuf>,
}
#[derive(Args)]
pub(super) struct MaterialsArgs {
    #[arg(long = "dom")]
    pub dom_path: PathBuf,
    #[arg(long = "max-select")]
    pub max_selections: Option<usize>,
    #[arg(long)]
    pub crop_out: Option<PathBuf>,
    #[arg(required = true)]
    pub photos: Vec<PathBuf>,
}
#[derive(Args)]
pub(super) struct BridgeArgs {
    #[arg(long)]
    pub debug_snapshots: bool,
    #[arg(long, default_value = default_listener_addr())]
    pub addr: String,
    /// Zielverzeichnis für Debug-Snapshots (Standard: <repo>/tmp/vinted-dom)
    #[arg(long)]
    pub out_dir: Option<PathBuf>,
}
#[derive(Args)]
pub(super) struct Connection {
    #[arg(long, default_value = "http://127.0.0.1:4720")]
    pub url: String,
    #[arg(long,default_value_t=15,value_parser=clap::value_parser!(u64).range(1..=60))]
    pub timeout_secs: u64,
}
#[derive(Args)]
pub(super) struct Create {
    #[command(flatten)]
    pub connection: Connection,
    #[arg(long = "photo")]
    pub photos: Vec<PathBuf>,
    #[arg(long)]
    pub overview: Option<PathBuf>,
    #[arg(long)]
    pub analysis: Option<PathBuf>,
    #[arg(long,default_value=DEFAULT_ROOT_CATEGORY)]
    pub root: String,
    #[arg(long)]
    pub title: Option<String>,
    #[arg(long)]
    pub description: Option<String>,
    #[arg(long)]
    pub price: Option<Price>,
    #[arg(long)]
    pub brand: Option<String>,
    #[arg(long)]
    pub size: Option<String>,
    #[arg(long)]
    pub condition: Option<String>,
    #[arg(long)]
    pub package_size: Option<String>,
    #[arg(long)]
    pub measurements_report: Option<PathBuf>,
    #[arg(long)]
    pub measure: Vec<MeasurementArg>,
    /// Zielverzeichnis für Entwurfssitzungen (Standard: <repo>/tmp/drafts)
    #[arg(long)]
    pub drafts_dir: Option<PathBuf>,
    /// Nur den blockierten Teil einer gebundenen Sitzung nach Kategorieauswahl ausführen.
    #[arg(long, requires="selected_category",requires="photos",conflicts_with_all=["title","description","price","overview","analysis","measure","measurements_report"])]
    pub after_category: Option<PathBuf>,
    #[arg(long, requires = "after_category")]
    pub selected_category: Option<String>,
    #[arg(long, requires = "after_category")]
    pub category_route: Option<String>,
}
#[derive(Subcommand)]
pub(super) enum Action {
    /// Request a fresh Firefox tab for this run and inspect the empty form.
    OpenTab,
    /// Park this run's test tab. No navigation or tab closing.
    FinishTab,
    Inspect {
        note: Option<String>,
    },
    Click {
        target: String,
        #[arg(long)]
        exact: bool,
    },
    Text {
        target: String,
        value: String,
    },
    Key {
        key: String,
    },
    Photo {
        path: PathBuf,
    },
    PackageSize {
        label: String,
    },
    AutoCategory {
        photo: PathBuf,
        #[arg(long,default_value=DEFAULT_ROOT_CATEGORY)]
        root: String,
    },
    AutoMaterials {
        #[arg(required = true)]
        photos: Vec<PathBuf>,
        #[arg(long = "max-select")]
        max_selections: Option<usize>,
        #[arg(long)]
        crop_out: Option<PathBuf>,
    },
    AutoAttributes {
        #[arg(long)]
        photo: Option<PathBuf>,
        #[arg(long)]
        brand: Option<String>,
        #[arg(long)]
        size: Option<String>,
        #[arg(long)]
        condition: Option<String>,
    },
    AutoLabels {
        #[arg(required = true)]
        photos: Vec<PathBuf>,
        #[arg(long, value_delimiter = ',')]
        brand_candidates: Vec<String>,
        #[arg(long)]
        brand_crop_out: Option<PathBuf>,
        #[arg(long)]
        size_crop_out: Option<PathBuf>,
    },
    AutoMeasurements {
        #[arg(long)]
        inspect_only: bool,
        #[arg(long)]
        report: Option<PathBuf>,
        #[arg(long,required_unless_present_any=["inspect_only","report"])]
        set: Vec<MeasurementArg>,
    },
}
