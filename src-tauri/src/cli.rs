use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::Command;

use crate::error::{AppError, AppResult};
use crate::paths::{
    validate_absolute_path, validate_backup_archive_path, validate_config_path,
    validate_directory_path, validate_html_snapshot_path, validate_init_config_path,
    validate_init_data_dir, validate_log_file_path, validate_topic_manifest_path, EngineLocation,
};

/// Upper bounds keep a runaway engine from exhausting webview memory.
const MAX_STDOUT: usize = 4 * 1024 * 1024;
const MAX_STDERR: usize = 128 * 1024;

const DEFAULT_DAYS: u32 = 7;
const DEFAULT_LAG_DAYS: u32 = 2;

/// Insight commands (logs/tasks) share one bounded input contract.
const LOG_BOTS: &[&str] = &["googlebot", "yandexbot", "bingbot", "other"];
const TASK_STATES: &[&str] = &["open", "in_progress", "verified", "dismissed"];
const MAX_TASK_KIND_LEN: usize = 64;
const MAX_TASK_RULE_LEN: usize = 256;
const MAX_TASK_URL_LEN: usize = 2048;
const MAX_TASK_PROPERTY_LEN: usize = 512;
const MAX_TASK_PAYLOAD_BYTES: usize = 16 * 1024;
const MAX_TASKS_LIMIT: u32 = 500;
/// `portfolio list` returns a bounded roll-up; the shell keeps the same cap.
const MAX_PORTFOLIO_LIMIT: u32 = 50;
/// `indexing status`/`indexing history` rows per provider (engine max 1000).
const MAX_INDEXING_ROWS: u32 = 1_000;
/// One Bing submit is split into provider batches by the engine; the shell
/// still caps the webview-supplied list so argv cannot grow without bound.
const MAX_BING_SUBMIT_URLS: usize = 10_000;
/// A confirm token is `<expiry>:<hmac>`; keep the charset narrow so nothing
/// but the token itself can reach argv.
const MAX_CONFIRM_TOKEN_LEN: usize = 512;

/// How long `stop_tracked_children` waits for killed sidecars to disappear
/// before the update is refused.
pub const ENGINE_STOP_WAIT: Duration = Duration::from_millis(2_000);
const ENGINE_STOP_POLL: Duration = Duration::from_millis(25);
/// How long a delivered SIGKILL may take to actually remove the process.
#[cfg(unix)]
const ENGINE_KILL_WAIT: Duration = Duration::from_millis(2_000);

/// Every command the webview may run. There is no generic executable input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CliCommandId {
    Version,
    Stats,
    ConfigShow,
    Doctor,
    Properties,
    AuthStatus,
    /// OAuth connector (`auth login`). The engine opens the consent page and
    /// stores the tokens in its own secret store; no token crosses IPC.
    AuthLogin,
    ReportWeekly,
    ReportDiff,
    ContentDecay,
    RobustAnomalies,
    EvidenceGraph,
    ActionCatalogue,
    AgentConsilium,
    ExperimentStatus,
    ExperimentDecisionPreview,
    ExperimentDecisionRecord,
    ExperimentRegisterPreview,
    ExperimentRegisterRecord,
    ExperimentPower,
    ExperimentEvaluationPreview,
    ExperimentEvaluationArchive,
    KnowledgeSearch,
    KnowledgeAnnPreview,
    KnowledgeAnnCreate,
    Crawl,
    JobList,
    JobStatus,
    JobRecoverInspect,
    JobRecoverFailed,
    JobStart,
    JobRun,
    JobCancel,
    /// Read-only, robots-respecting AEO markup inspection.
    GeoContent,
    /// Static robots and llms.txt policy observations.
    GeoPolicy,
    /// Read-only analysis of one approved topic inventory.
    GeoTopics,
    GeoRegression,
    GeoSchemaRegression,
    /// Onboarding: writes a new `seo.toml` and its data directory.
    Init,
    /// Render a scheduler artefact (cron/systemd/windows); never installs it.
    SchedulePrint,
    /// Analyze one approved local access log; read-only.
    LogsAnalyze,
    /// Local finding/task lifecycle (schema v3).
    TasksList,
    TasksAdd,
    TasksUpdate,
    /// Portable local backup zip; writes only the chosen directory.
    BackupCreate,
    /// Two-phase restore of a backup zip; plan without a token, apply with one.
    BackupRestore,
    /// Read-only multi-site roll-up over local project databases.
    PortfolioList,
    /// Install the weekly/daily report job in the host scheduler.
    ScheduleInstall,
    /// Two-phase Bing sitemap submit; plan without a token, apply with one.
    SitemapSubmit,
    /// Two-phase IndexNow submit built from the project sitemap.
    IndexNowSubmit,
    /// Two-phase native Bing URL submission; plan without a token, apply with one.
    BingSubmit,
    /// Read-only list of known Bing sitemaps and their status.
    BingSitemaps,
    /// Read-only list of Bing crawl issues.
    BingIssues,
    /// Read-only Bing URL submission quota.
    BingQuota,
    /// Read-only Google URL Inspection for one absolute URL.
    GscInspect,
    /// Read-only list of the property's Google sitemaps.
    GscSitemaps,
    /// Read-only Yandex indexing history, search events and counters.
    YandexIndexing,
    /// Read-only Yandex sitemap list.
    YandexSitemaps,
    /// Read-only Yandex recrawl queue.
    YandexQueue,
    /// Read-only Bing page-level traffic statistics.
    BingPages,
    /// Read-only Bing daily traffic statistics.
    BingTraffic,
    /// Read-only Bing six-month crawl statistics.
    BingCrawl,
    /// Read-only Bing index details for one URL or `domain:` target.
    BingUrlinfo,
    /// Read-only Bing query/page join.
    BingJoins,
    /// Read-only Yandex Metrika organic landing pages.
    MetrikaPages,
    /// Read-only Yandex Metrika configured goals.
    MetrikaGoals,
    /// Read-only Yandex Metrika device breakdown.
    MetrikaDevices,
    /// Read-only Yandex Metrika country breakdown.
    MetrikaCountries,
    /// Read-only Yandex Metrika engagement totals.
    MetrikaEngagement,
    /// Read-only Yandex Metrika visits over time.
    MetrikaBytime,
    /// Read-only Lighthouse lab audits for one URL.
    CwvAudits,
    /// Read-only CrUX weekly p75 history for one URL or origin.
    CwvHistory,
    /// Read-only indexing queue, per-provider counts and quota snapshot.
    IndexingStatus,
    /// Read-only record of past indexing runs.
    IndexingHistory,
    /// Local durable indexing evidence, never dispatches.
    IndexingWriteAttempts,
    /// Local report delivery attempts, never sends.
    ReportDeliveryAttempts,
    /// Read-only host scheduler state for one job kind; installs nothing.
    ScheduleStatus,
    /// Internal commands used by dedicated auth commands; they are deliberately
    /// absent from the generic `cli_run` allow-list.
    AuthSet,
    AuthLogout,
}

/// How a command changes state. `init`, the task lifecycle, backups and the
/// host scheduler write local state only; `sitemap_submit` and `indexnow_submit`
/// change remote provider state and are gated by a reviewed plan plus token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WriteKind {
    /// Read-only: no file or provider state changes.
    None,
    /// Creates local files under a user-approved directory (`init`).
    LocalState,
    /// Changes remote provider state after a confirmed write gate.
    ProviderState,
}

impl CliCommandId {
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim() {
            "version" => Ok(Self::Version),
            "stats" => Ok(Self::Stats),
            "config_show" => Ok(Self::ConfigShow),
            "doctor" => Ok(Self::Doctor),
            "properties" => Ok(Self::Properties),
            "auth_status" => Ok(Self::AuthStatus),
            "auth_login" => Ok(Self::AuthLogin),
            "report_weekly" => Ok(Self::ReportWeekly),
            "report_diff" => Ok(Self::ReportDiff),
            "content_decay" => Ok(Self::ContentDecay),
            "robust_anomalies" => Ok(Self::RobustAnomalies),
            "evidence_graph" => Ok(Self::EvidenceGraph),
            "action_catalogue" => Ok(Self::ActionCatalogue),
            "agent_consilium" => Ok(Self::AgentConsilium),
            "experiment_status" => Ok(Self::ExperimentStatus),
            "experiment_decision_preview" => Ok(Self::ExperimentDecisionPreview),
            "experiment_decision_record" => Ok(Self::ExperimentDecisionRecord),
            "experiment_register_preview" => Ok(Self::ExperimentRegisterPreview),
            "experiment_register_record" => Ok(Self::ExperimentRegisterRecord),
            "experiment_power" => Ok(Self::ExperimentPower),
            "experiment_evaluation_preview" => Ok(Self::ExperimentEvaluationPreview),
            "experiment_evaluation_archive" => Ok(Self::ExperimentEvaluationArchive),
            "knowledge_search" => Ok(Self::KnowledgeSearch),
            "knowledge_ann_preview" => Ok(Self::KnowledgeAnnPreview),
            "knowledge_ann_create" => Ok(Self::KnowledgeAnnCreate),
            "crawl" => Ok(Self::Crawl),
            "job_list" => Ok(Self::JobList),
            "job_status" => Ok(Self::JobStatus),
            "job_recover_inspect" => Ok(Self::JobRecoverInspect),
            "job_recover_failed" => Ok(Self::JobRecoverFailed),
            "job_start" => Ok(Self::JobStart),
            "job_run" => Ok(Self::JobRun),
            "job_cancel" => Ok(Self::JobCancel),
            "geo_content" => Ok(Self::GeoContent),
            "geo_policy" => Ok(Self::GeoPolicy),
            "geo_topics" => Ok(Self::GeoTopics),
            "geo_regression" => Ok(Self::GeoRegression),
            "geo_schema_regression" => Ok(Self::GeoSchemaRegression),
            "init" => Ok(Self::Init),
            "schedule_print" => Ok(Self::SchedulePrint),
            "logs_analyze" => Ok(Self::LogsAnalyze),
            "tasks_list" => Ok(Self::TasksList),
            "tasks_add" => Ok(Self::TasksAdd),
            "tasks_update" => Ok(Self::TasksUpdate),
            "backup_create" => Ok(Self::BackupCreate),
            "backup_restore" => Ok(Self::BackupRestore),
            "portfolio_list" => Ok(Self::PortfolioList),
            "schedule_install" => Ok(Self::ScheduleInstall),
            "sitemap_submit" => Ok(Self::SitemapSubmit),
            "indexnow_submit" => Ok(Self::IndexNowSubmit),
            "bing_submit" => Ok(Self::BingSubmit),
            "bing_sitemaps" => Ok(Self::BingSitemaps),
            "bing_issues" => Ok(Self::BingIssues),
            "bing_quota" => Ok(Self::BingQuota),
            "gsc_inspect" => Ok(Self::GscInspect),
            "gsc_sitemaps" => Ok(Self::GscSitemaps),
            "yandex_indexing" => Ok(Self::YandexIndexing),
            "yandex_sitemaps" => Ok(Self::YandexSitemaps),
            "yandex_queue" => Ok(Self::YandexQueue),
            "bing_pages" => Ok(Self::BingPages),
            "bing_traffic" => Ok(Self::BingTraffic),
            "bing_crawl" => Ok(Self::BingCrawl),
            "bing_urlinfo" => Ok(Self::BingUrlinfo),
            "bing_joins" => Ok(Self::BingJoins),
            "metrika_pages" => Ok(Self::MetrikaPages),
            "metrika_goals" => Ok(Self::MetrikaGoals),
            "metrika_devices" => Ok(Self::MetrikaDevices),
            "metrika_countries" => Ok(Self::MetrikaCountries),
            "metrika_engagement" => Ok(Self::MetrikaEngagement),
            "metrika_bytime" => Ok(Self::MetrikaBytime),
            "cwv_audits" => Ok(Self::CwvAudits),
            "cwv_history" => Ok(Self::CwvHistory),
            "indexing_status" => Ok(Self::IndexingStatus),
            "indexing_history" => Ok(Self::IndexingHistory),
            "indexing_write_attempts" => Ok(Self::IndexingWriteAttempts),
            "report_delivery_attempts" => Ok(Self::ReportDeliveryAttempts),
            "schedule_status" => Ok(Self::ScheduleStatus),
            other => Err(AppError::new(
                "INVALID_COMMAND",
                format!("command {other:?} is not in the desktop allow-list"),
            )
            .with_details(serde_json::json!({
                "allowed": [
                    "version", "stats", "config_show", "doctor", "properties",
                    "auth_status", "auth_login", "report_weekly", "report_diff", "content_decay", "crawl", "geo_content", "geo_policy", "geo_topics", "geo_regression", "geo_schema_regression",
                    "init", "schedule_print", "logs_analyze", "tasks_list",
                    "tasks_add", "tasks_update", "backup_create", "backup_restore",
                    "portfolio_list", "schedule_install", "sitemap_submit",
                    "indexnow_submit", "bing_submit", "bing_sitemaps",
                    "bing_issues", "bing_quota", "gsc_inspect", "gsc_sitemaps",
                    "yandex_indexing", "yandex_sitemaps", "yandex_queue",
                    "bing_pages", "bing_traffic", "bing_crawl", "bing_urlinfo",
                    "bing_joins", "metrika_pages", "metrika_goals",
                    "metrika_devices", "metrika_countries", "metrika_engagement",
                    "metrika_bytime", "cwv_audits", "cwv_history",
                    "indexing_status", "indexing_history", "indexing_write_attempts", "report_delivery_attempts", "schedule_status"
                ]
            }))),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Version => "version",
            Self::Stats => "stats",
            Self::ConfigShow => "config_show",
            Self::Doctor => "doctor",
            Self::Properties => "properties",
            Self::AuthStatus => "auth_status",
            Self::AuthLogin => "auth_login",
            Self::ReportWeekly => "report_weekly",
            Self::ReportDiff => "report_diff",
            Self::ContentDecay => "content_decay",
            Self::RobustAnomalies => "robust_anomalies",
            Self::EvidenceGraph => "evidence_graph",
            Self::ActionCatalogue => "action_catalogue",
            Self::AgentConsilium => "agent_consilium",
            Self::ExperimentStatus => "experiment_status",
            Self::ExperimentDecisionPreview => "experiment_decision_preview",
            Self::ExperimentDecisionRecord => "experiment_decision_record",
            Self::ExperimentRegisterPreview => "experiment_register_preview",
            Self::ExperimentRegisterRecord => "experiment_register_record",
            Self::ExperimentPower => "experiment_power",
            Self::ExperimentEvaluationPreview => "experiment_evaluation_preview",
            Self::ExperimentEvaluationArchive => "experiment_evaluation_archive",
            Self::KnowledgeSearch => "knowledge_search",
            Self::KnowledgeAnnPreview => "knowledge_ann_preview",
            Self::KnowledgeAnnCreate => "knowledge_ann_create",
            Self::Crawl => "crawl",
            Self::JobList => "job_list",
            Self::JobStatus => "job_status",
            Self::JobRecoverInspect => "job_recover_inspect",
            Self::JobRecoverFailed => "job_recover_failed",
            Self::JobStart => "job_start",
            Self::JobRun => "job_run",
            Self::JobCancel => "job_cancel",
            Self::GeoContent => "geo_content",
            Self::GeoPolicy => "geo_policy",
            Self::GeoTopics => "geo_topics",
            Self::GeoRegression => "geo_regression",
            Self::GeoSchemaRegression => "geo_schema_regression",
            Self::Init => "init",
            Self::SchedulePrint => "schedule_print",
            Self::LogsAnalyze => "logs_analyze",
            Self::TasksList => "tasks_list",
            Self::TasksAdd => "tasks_add",
            Self::TasksUpdate => "tasks_update",
            Self::BackupCreate => "backup_create",
            Self::BackupRestore => "backup_restore",
            Self::PortfolioList => "portfolio_list",
            Self::ScheduleInstall => "schedule_install",
            Self::SitemapSubmit => "sitemap_submit",
            Self::IndexNowSubmit => "indexnow_submit",
            Self::BingSubmit => "bing_submit",
            Self::BingSitemaps => "bing_sitemaps",
            Self::BingIssues => "bing_issues",
            Self::BingQuota => "bing_quota",
            Self::GscInspect => "gsc_inspect",
            Self::GscSitemaps => "gsc_sitemaps",
            Self::YandexIndexing => "yandex_indexing",
            Self::YandexSitemaps => "yandex_sitemaps",
            Self::YandexQueue => "yandex_queue",
            Self::BingPages => "bing_pages",
            Self::BingTraffic => "bing_traffic",
            Self::BingCrawl => "bing_crawl",
            Self::BingUrlinfo => "bing_urlinfo",
            Self::BingJoins => "bing_joins",
            Self::MetrikaPages => "metrika_pages",
            Self::MetrikaGoals => "metrika_goals",
            Self::MetrikaDevices => "metrika_devices",
            Self::MetrikaCountries => "metrika_countries",
            Self::MetrikaEngagement => "metrika_engagement",
            Self::MetrikaBytime => "metrika_bytime",
            Self::CwvAudits => "cwv_audits",
            Self::CwvHistory => "cwv_history",
            Self::IndexingStatus => "indexing_status",
            Self::IndexingHistory => "indexing_history",
            Self::IndexingWriteAttempts => "indexing_write_attempts",
            Self::ReportDeliveryAttempts => "report_delivery_attempts",
            Self::ScheduleStatus => "schedule_status",
            Self::AuthSet => "auth_set",
            Self::AuthLogout => "auth_delete",
        }
    }

    /// Read-only provider diagnostics. They share one contract: an existing
    /// project config, no write flag and no confirm token.
    pub fn is_diagnostics(self) -> bool {
        matches!(
            self,
            Self::GscInspect
                | Self::GscSitemaps
                | Self::YandexIndexing
                | Self::YandexSitemaps
                | Self::YandexQueue
                | Self::BingPages
                | Self::BingTraffic
                | Self::BingCrawl
                | Self::BingUrlinfo
                | Self::BingJoins
                | Self::MetrikaPages
                | Self::MetrikaGoals
                | Self::MetrikaDevices
                | Self::MetrikaCountries
                | Self::MetrikaEngagement
                | Self::MetrikaBytime
                | Self::CwvAudits
                | Self::CwvHistory
        )
    }

    /// Commands that need an existing project config file. `version`, `stats`,
    /// `doctor`, `properties`, `auth_status`, `init`, `logs_analyze` and
    /// `portfolio_list` may run without one; `auth_set` and `auth_delete` are
    /// reached through their dedicated commands.
    pub fn requires_config(self) -> bool {
        matches!(
            self,
            Self::ConfigShow
                | Self::AuthLogin
                | Self::ReportWeekly
                | Self::ReportDiff
                | Self::ContentDecay
                | Self::RobustAnomalies
                | Self::EvidenceGraph
                | Self::ActionCatalogue
                | Self::AgentConsilium
                | Self::ExperimentEvaluationPreview
                | Self::ExperimentEvaluationArchive
                | Self::Crawl
                | Self::JobList
                | Self::JobStatus
                | Self::JobRecoverInspect
                | Self::JobRecoverFailed
                | Self::JobStart
                | Self::JobRun
                | Self::JobCancel
                | Self::SchedulePrint
                | Self::ScheduleInstall
                | Self::TasksList
                | Self::TasksAdd
                | Self::TasksUpdate
                | Self::BackupCreate
                | Self::BackupRestore
                | Self::SitemapSubmit
                | Self::IndexNowSubmit
                | Self::BingSubmit
                | Self::BingSitemaps
                | Self::BingIssues
                | Self::BingQuota
                | Self::GscInspect
                | Self::GscSitemaps
                | Self::YandexIndexing
                | Self::YandexSitemaps
                | Self::YandexQueue
                | Self::BingPages
                | Self::BingTraffic
                | Self::BingCrawl
                | Self::BingUrlinfo
                | Self::BingJoins
                | Self::MetrikaPages
                | Self::MetrikaGoals
                | Self::MetrikaDevices
                | Self::MetrikaCountries
                | Self::MetrikaEngagement
                | Self::MetrikaBytime
                | Self::CwvAudits
                | Self::CwvHistory
                | Self::IndexingStatus
                | Self::IndexingHistory
                | Self::IndexingWriteAttempts
                | Self::ReportDeliveryAttempts
                | Self::ScheduleStatus
        )
    }

    /// How the command changes state. `init`, the task lifecycle, backups and
    /// the host scheduler write local state only; the indexing commands change
    /// remote provider state and never pass without a confirmed write gate.
    pub fn write_kind(self) -> WriteKind {
        match self {
            Self::Init
            | Self::TasksAdd
            | Self::TasksUpdate
            | Self::BackupCreate
            | Self::BackupRestore
            | Self::ScheduleInstall
            | Self::ExperimentDecisionRecord
            | Self::ExperimentRegisterRecord
            | Self::ExperimentEvaluationArchive
            | Self::KnowledgeAnnCreate
            | Self::JobStart
            | Self::JobRun
            | Self::JobCancel
            | Self::JobRecoverFailed => WriteKind::LocalState,
            Self::SitemapSubmit | Self::IndexNowSubmit | Self::BingSubmit => {
                WriteKind::ProviderState
            }
            _ => WriteKind::None,
        }
    }

    pub fn timeout(self) -> Duration {
        match self {
            Self::Crawl | Self::JobRun => Duration::from_secs(600),
            Self::JobList | Self::JobStatus | Self::JobStart | Self::JobCancel | Self::JobRecoverInspect | Self::JobRecoverFailed => Duration::from_secs(60),
            Self::KnowledgeSearch | Self::KnowledgeAnnPreview | Self::KnowledgeAnnCreate => Duration::from_secs(180),
            Self::AgentConsilium => Duration::from_secs(120),
            Self::GeoContent | Self::GeoPolicy | Self::GeoTopics | Self::GeoRegression | Self::GeoSchemaRegression => Duration::from_secs(120),
            Self::AuthSet | Self::AuthLogout => Duration::from_secs(120),
            // The Google loopback waits ~180s for consent; keep headroom for a
            // cold sidecar and the token exchange.
            Self::AuthLogin => Duration::from_secs(240),
            // A restore copies a whole database and may replace large files.
            Self::BackupRestore => Duration::from_secs(300),
            Self::Stats
            | Self::ReportWeekly
            | Self::ReportDiff
            | Self::ContentDecay
                | Self::RobustAnomalies
                | Self::EvidenceGraph
                | Self::ActionCatalogue
            | Self::BackupCreate
            | Self::SitemapSubmit
            | Self::IndexNowSubmit
            | Self::BingSubmit
            // The indexing card reads the queue, history and host job state.
            | Self::IndexingStatus
            | Self::IndexingHistory
            | Self::IndexingWriteAttempts
            | Self::ReportDeliveryAttempts
            | Self::ScheduleStatus
            // A Lighthouse run (PSI) can take longer than a plain provider read.
            | Self::CwvAudits => Duration::from_secs(120),
            // Onboarding may create a directory tree on a slow disk.
            Self::Init => Duration::from_secs(60),
            // A cold PyInstaller sidecar can spend well over ten seconds on
            // unpacking and antivirus scanning before it prints a version.
            Self::Version => Duration::from_secs(30),
            Self::LogsAnalyze
            | Self::TasksList
            | Self::TasksAdd
            | Self::TasksUpdate
            | Self::PortfolioList
            | Self::ExperimentStatus
            | Self::ExperimentDecisionPreview
            | Self::ExperimentDecisionRecord
            | Self::ExperimentRegisterPreview
            | Self::ExperimentRegisterRecord
            | Self::ExperimentPower
            | Self::ExperimentEvaluationPreview
            | Self::ExperimentEvaluationArchive
            | Self::ScheduleInstall
            | Self::BingSitemaps
            | Self::BingIssues
            | Self::BingQuota
            | Self::GscInspect
            | Self::GscSitemaps
            | Self::YandexIndexing
            | Self::YandexSitemaps
            | Self::YandexQueue
            | Self::BingPages
            | Self::BingTraffic
            | Self::BingCrawl
            | Self::BingUrlinfo
            | Self::BingJoins
            | Self::MetrikaPages
            | Self::MetrikaGoals
            | Self::MetrikaDevices
            | Self::MetrikaCountries
            | Self::MetrikaEngagement
            | Self::MetrikaBytime
            | Self::CwvHistory => Duration::from_secs(60),
            Self::ConfigShow
            | Self::Doctor
            | Self::Properties
            | Self::AuthStatus
            | Self::SchedulePrint => Duration::from_secs(30),
        }
    }

    /// Commands whose UI may expose a Cancel button. Only long local jobs are
    /// listed: a short read stays a synchronous call with no run banner, and a
    /// command absent from this list rejects a webview-supplied run id.
    ///
    /// `backup_restore` is cancellable in both phases. Cancelling the apply
    /// phase stops the engine mid-replace; the engine keeps a pre-restore copy,
    /// and the UI says the restore may need to be reviewed again.
    pub fn cancellable(self) -> bool {
        matches!(
            self,
            Self::Crawl
                | Self::ReportWeekly
                | Self::LogsAnalyze
                | Self::BackupCreate
                | Self::BackupRestore
                | Self::ScheduleInstall
        )
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct CliArgs {
    pub days: Option<u32>,
    pub lag_days: Option<u32>,
    pub base: Option<String>,
    pub head: Option<String>,
    pub previous_collection: Option<String>,
    pub current_collection: Option<String>,
    pub anomaly_trend: Option<bool>,
    pub anomaly_adaptive: Option<bool>,
    pub previous_run: Option<u64>,
    pub current_run: Option<u64>,
    pub graph_depth: Option<u32>,
    pub planner_model: Option<String>,
    pub reviewer_model: Option<String>,
    pub planner_provider: Option<String>,
    pub reviewer_provider: Option<String>,
    pub require_top_tier: Option<bool>,
    pub planner_port: Option<u32>,
    pub reviewer_port: Option<u32>,
    pub expected_graph_sha256: Option<String>,
    pub expected_catalogue_sha256: Option<String>,
    pub experiment_archive: Option<String>,
    pub protocol_sha256: Option<String>,
    pub experiment_decision: Option<String>,
    pub experiment_reason: Option<String>,
    pub expected_results: Option<Vec<String>>,
    pub decision_sha256: Option<String>,
    pub protocol_name: Option<String>,
    pub assumed_effect: Option<f64>,
    pub pair_sd: Option<f64>,
    pub target_power: Option<f64>,
    pub design_effect: Option<f64>,
    pub experiment_collections: Option<Vec<String>>,
    pub experiment_confounders: Option<Vec<String>>,
    pub experiment_result_sha256: Option<String>,
    pub knowledge_dir: Option<String>,
    pub manifest_name: Option<String>,
    pub manifest_sha256: Option<String>,
    pub ann_name: Option<String>,
    pub ann_sha256: Option<String>,
    pub knowledge_query: Option<String>,
    pub knowledge_mode: Option<String>,
    pub embedding_model: Option<String>,
    pub embedding_port: Option<u32>,

    pub job_id: Option<u64>,
    pub job_request_sha256: Option<String>,
    pub job_before_id: Option<u64>,
    pub job_limit: Option<u32>,
    pub job_start_url: Option<String>,
    pub job_max_urls: Option<u32>,
    pub start: Option<String>,
    pub max_urls: Option<u32>,
    pub observations: Option<bool>,
    pub baseline_file: Option<String>,
    pub candidate_file: Option<String>,
    /// Report output directory. Only `report_weekly` accepts it; the shell
    /// resolves the default and checks that any webview value stays under the
    /// app export directory.
    pub out: Option<String>,
    /// Used by the dedicated auth commands; never contains a secret.
    /// `sitemap_submit` and `bing_submit` only: must be `bing`.
    pub provider: Option<String>,
    /// `auth_login` only: print the authorization URL instead of opening it.
    pub no_browser: Option<bool>,
    /// `auth_login` only: GSC loopback callback port (0 = auto).
    pub port: Option<u32>,
    /// `auth_login` only: single-use Yandex authorization code, never a token.
    pub code: Option<String>,
    /// `auth_login` only: return the Yandex URL without exchanging a code.
    pub url_only: Option<bool>,
    /// `init` only: site URL or GSC property (`sc-domain:example.com`).
    pub property: Option<String>,
    /// `init` (creates it) and `schedule_print` (reads it): absolute config.
    pub config_path: Option<String>,
    /// `init` only: absolute data directory the engine creates.
    pub data_dir: Option<String>,
    /// `schedule_print` only: five-field cron expression.
    pub cron: Option<String>,
    /// `schedule_print` only: `cron`, `systemd` or `windows`.
    pub target: Option<String>,
    /// `logs_analyze` only: absolute regular access log, approved by the native
    /// dialog or located under the app data/export directories.
    pub file: Option<String>,
    /// `logs_analyze` only: `googlebot`, `yandexbot`, `bingbot`, `other` or
    /// empty (no bot filter).
    pub bot: Option<String>,
    /// `tasks_list`/`tasks_add` only: task kind filter or the kind to create.
    pub kind: Option<String>,
    /// `tasks_list`/`tasks_update` only: lifecycle state.
    pub state: Option<String>,
    /// `tasks_list` only: 1..=500 rows.
    pub limit: Option<u32>,
    /// `tasks_add`: affected URL (absolute or site-relative).
    /// `sitemap_submit`: optional absolute sitemap URL; the engine uses
    /// `{project.base_url}/sitemap.xml` when it is absent.
    pub url: Option<String>,
    /// `bing_submit` only: absolute http(s) URLs, one `--url` per entry.
    pub urls: Option<Vec<String>>,
    /// `bing_submit` only: read the URL list from the sitemap.
    pub from_sitemap: Option<bool>,
    /// `indexnow_submit` and `bing_submit` only: optional absolute sitemap URL;
    /// the engine uses `{project.base_url}/sitemap.xml` when it is absent.
    pub sitemap_url: Option<String>,
    /// `tasks_add` only: rule/finding id that produced the task.
    pub rule: Option<String>,
    /// `tasks_add` only: evidence object, encoded as compact JSON (16 KiB cap).
    pub payload: Option<Value>,
    /// `tasks_update`: positive task id. `yandex_sitemaps`/`yandex_queue`:
    /// provider sitemap or recrawl task id (a string, never a flag).
    pub id: Option<String>,
    /// `backup_create` only: replace a same-second archive.
    pub force: Option<bool>,
    /// `backup_restore` apply phase and `schedule_install` write opt-in. The
    /// plan/preview phases must not set it.
    pub allow_write: Option<bool>,
    /// `backup_restore` only: `confirm_token` returned by the plan phase.
    pub confirm: Option<String>,
    /// `portfolio_list` only: absolute directory picked in the native dialog.
    pub root: Option<String>,
    /// `gsc_inspect` only: BCP-47 language for localized states.
    pub language: Option<String>,
    /// `gsc_sitemaps` only: sitemap index URL whose summary is also read.
    pub sitemap_index: Option<String>,
    /// `yandex_indexing`/`yandex_queue` only: first day, YYYY-MM-DD.
    pub date_from: Option<String>,
    /// `yandex_indexing`/`yandex_queue` only: last day, YYYY-MM-DD.
    pub date_to: Option<String>,
    /// `yandex_sitemaps` only: list the children of one sitemap index.
    pub parent_id: Option<String>,
    /// `yandex_queue` only: first provider row.
    pub offset: Option<u32>,
    /// `bing_joins` only: search query; lists the pages that received impressions.
    pub query: Option<String>,
    /// `bing_joins` only: page URL or `domain:<host>`; lists its queries.
    pub page: Option<String>,
    /// `metrika_bytime` only: day, week or month.
    pub group: Option<String>,
    /// `cwv_audits` only: mobile or desktop.
    pub strategy: Option<String>,
    /// `cwv_audits` only: Lighthouse categories; one `--category` per entry.
    pub category: Option<Vec<String>>,
    /// `cwv_history` only: phone, desktop or tablet.
    pub device: Option<String>,
    /// `cwv_history` only: weekly collection periods (1..=40).
    pub weeks: Option<u32>,
    /// `cwv_history` only: origin URL (mutually exclusive with `url`).
    pub origin: Option<String>,
    /// `indexing_status` only: read Bing/Yandex quotas live instead of the
    /// stored snapshot. Read-only; the engine never submits anything.
    pub live: Option<bool>,
}

impl CliArgs {
    /// Fields owned by `init`/`schedule_print`. Every other command rejects
    /// them instead of silently ignoring a path or a schedule.
    fn has_init_or_schedule_args(&self) -> bool {
        self.property.is_some()
            || self.config_path.is_some()
            || self.data_dir.is_some()
            || self.cron.is_some()
            || self.target.is_some()
    }

    fn has_schedule_args(&self) -> bool {
        self.config_path.is_some()
            || self.data_dir.is_some()
            || self.cron.is_some()
            || self.target.is_some()
    }

    fn has_report_args(&self) -> bool {
        self.days.is_some()
            || self.lag_days.is_some()
            || self.base.is_some()
            || self.head.is_some()
            || self.start.is_some()
            || self.max_urls.is_some()
            || self.out.is_some()
            || self.provider.is_some()
    }

    fn has_log_or_task_args(&self) -> bool {
        self.file.is_some()
            || self.bot.is_some()
            || self.kind.is_some()
            || self.state.is_some()
            || self.limit.is_some()
            || self.url.is_some()
            || self.rule.is_some()
            || self.payload.is_some()
            || self.id.is_some()
            || self.force.is_some()
    }

    /// Write-gate arguments that only `backup_restore` accepts.
    fn has_restore_args(&self) -> bool {
        self.allow_write.is_some() || self.confirm.is_some()
    }

    /// IndexNow's sitemap option is only valid for `indexnow_submit`; every
    /// other command rejects it instead of silently ignoring a URL.
    fn has_indexing_args(&self) -> bool {
        self.sitemap_url.is_some()
    }

    /// OAuth connector fields are only valid for `auth_login`; every other
    /// command rejects them instead of silently ignoring a login attempt.
    fn has_oauth_login_args(&self) -> bool {
        self.no_browser.is_some()
            || self.port.is_some()
            || self.code.is_some()
            || self.url_only.is_some()
    }

    /// Fields that only the read-only diagnostics commands accept. The shared
    /// fields (`days`, `lagDays`, `limit`, `url`, `id`) are validated per
    /// command; every other field is rejected here before the match.
    fn has_diagnostic_args(&self) -> bool {
        self.language.is_some()
            || self.sitemap_index.is_some()
            || self.date_from.is_some()
            || self.date_to.is_some()
            || self.parent_id.is_some()
            || self.offset.is_some()
            || self.query.is_some()
            || self.page.is_some()
            || self.group.is_some()
            || self.strategy.is_some()
            || self.category.is_some()
            || self.device.is_some()
            || self.weeks.is_some()
            || self.origin.is_some()
    }
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CliRunResult {
    pub command: String,
    pub exit_code: Option<i32>,
    pub envelope: Value,
    pub stderr: String,
    pub duration_ms: u64,
    pub truncated: bool,
    /// `true` for a command that only writes local files (`init`); provider
    /// quota and remote state are untouched.
    pub writes_local_state: bool,
}

pub const AUTH_PROVIDERS: &[&str] = &[
    "gsc", "yandex", "metrika", "bing", "crux", "psi", "smtp", "telegram",
];

pub fn normalize_auth_provider(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if AUTH_PROVIDERS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("provider {raw:?} is not supported for auth"),
        )
        .with_details(serde_json::json!({ "allowed": AUTH_PROVIDERS })))
    }
}

/// `auth login` only supports the providers with an OAuth connector. The wider
/// `auth set`/`auth status` list stays on [`AUTH_PROVIDERS`].
pub const OAUTH_LOGIN_PROVIDERS: &[&str] = &["gsc", "yandex", "metrika"];

/// An authorization code is opaque, single-use text. Keep it to one bounded
/// argv element with no whitespace or control characters; the engine rejects a
/// missing code anyway, but the shell refuses an empty/oversized one first.
const MAX_OAUTH_CODE_LEN: usize = 4096;

pub fn normalize_oauth_login_provider(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if OAUTH_LOGIN_PROVIDERS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("provider {raw:?} has no OAuth login flow"),
        )
        .with_details(serde_json::json!({ "allowed": OAUTH_LOGIN_PROVIDERS })))
    }
}

fn validate_oauth_code(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "code must not be empty"));
    }
    if value.len() > MAX_OAUTH_CODE_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("code is longer than {MAX_OAUTH_CODE_LEN} characters"),
        ));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "code must not contain whitespace or control characters",
        ));
    }
    Ok(value.to_string())
}

/// Build the exact argv for an allow-listed command. `--json` is always
/// present; `--config` is appended by [`build_command`].
pub fn build_argv(command: CliCommandId, args: &CliArgs) -> AppResult<Vec<String>> {
    validate_args(command, args)?;
    let days = args.days.unwrap_or(DEFAULT_DAYS).to_string();
    let lag_days = args.lag_days.unwrap_or(DEFAULT_LAG_DAYS).to_string();

    let argv = match command {
        CliCommandId::Version => vec!["version".into(), "--json".into()],
        CliCommandId::Stats => vec![
            "stats".into(),
            "--days".into(),
            days,
            "--lag-days".into(),
            lag_days,
            "--json".into(),
        ],
        CliCommandId::ConfigShow => vec!["config".into(), "show".into(), "--json".into()],
        CliCommandId::Doctor => vec!["doctor".into(), "--json".into()],
        CliCommandId::Properties => vec!["properties".into(), "--json".into()],
        CliCommandId::AuthStatus => {
            vec!["auth".into(), "status".into(), "--json".into()]
        }
        CliCommandId::AuthLogin => {
            let provider = normalize_oauth_login_provider(args.provider.as_deref().unwrap_or(""))?;
            let mut argv = vec!["auth".into(), "login".into(), "--provider".into(), provider];
            if args.no_browser == Some(true) {
                argv.push("--no-browser".into());
            }
            if let Some(port) = args.port {
                validate_range(port, 0, 65535, "port")?;
                argv.push("--port".into());
                argv.push(port.to_string());
            }
            if args.url_only == Some(true) {
                argv.push("--url-only".into());
            }
            if let Some(code) = args.code.as_deref() {
                argv.push("--code".into());
                argv.push(validate_oauth_code(code)?);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::ReportWeekly => {
            let mut argv = vec![
                "report".into(),
                "weekly".into(),
                "--days".into(),
                days,
                "--lag-days".into(),
                lag_days,
            ];
            if let Some(out) = args.out.as_deref() {
                argv.push("--out".into());
                argv.push(
                    validate_absolute_path(out, "report output")?
                        .display()
                        .to_string(),
                );
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::KnowledgeSearch => {
            let path = knowledge_manifest(args)?;
            let mode = required_arg(args.knowledge_mode.as_deref(), "knowledgeMode")?;
            let mut argv = vec![
                "report".into(),
                "knowledge-multi-search".into(),
                "--manifest".into(),
                path.display().to_string(),
                "--manifest-sha256".into(),
                collection_id(args.manifest_sha256.as_deref())?.into(),
                // Use equals syntax: a query beginning with a dash is data, never an option.
                format!(
                    "--query={}",
                    required_arg(args.knowledge_query.as_deref(), "knowledgeQuery")?
                ),
                "--limit".into(),
                "10".into(),
                "--strict".into(),
                "--json".into(),
            ];
            if mode != "lexical" {
                argv.extend([
                    "--local-embedding-model".into(),
                    required_arg(args.embedding_model.as_deref(), "embeddingModel")?.into(),
                    "--local-embedding-port".into(),
                    args.embedding_port.unwrap_or(1234).to_string(),
                ]);
                if mode == "hybrid" {
                    argv.push("--hybrid".into());
                }
                if mode == "ann" {
                    argv.extend(["--ann-candidates".into(), "64".into()]);
                    if args.ann_name.is_some() {
                        argv.extend([
                            "--ann-index".into(),
                            knowledge_ann_path(args, false)?.display().to_string(),
                            "--ann-index-sha256".into(),
                            collection_id(args.ann_sha256.as_deref())?.into(),
                        ]);
                    }
                }
            }
            argv
        }
        CliCommandId::KnowledgeAnnPreview | CliCommandId::KnowledgeAnnCreate => {
            let mut argv = vec![
                "report".into(),
                "knowledge-ann-build".into(),
                "--manifest".into(),
                knowledge_manifest(args)?.display().to_string(),
                "--manifest-sha256".into(),
                collection_id(args.manifest_sha256.as_deref())?.into(),
                "--output".into(),
                knowledge_ann_path(args, true)?.display().to_string(),
                "--local-embedding-model".into(),
                required_arg(args.embedding_model.as_deref(), "embeddingModel")?.into(),
                "--strict".into(),
                "--json".into(),
            ];
            if command == CliCommandId::KnowledgeAnnCreate {
                argv.extend([
                    "--expected-sha256".into(),
                    collection_id(args.ann_sha256.as_deref())?.into(),
                    "--allow-write".into(),
                ]);
            }
            argv
        }
        CliCommandId::AgentConsilium => {
            let planner_provider = review_provider(args.planner_provider.as_deref())?;
            let reviewer_provider = review_provider(args.reviewer_provider.as_deref())?;
            let mut argv = vec![
                "report".into(),
                "agent-review".into(),
                "--previous-run".into(),
                graph_run_id(args.previous_run)?.to_string(),
                "--current-run".into(),
                graph_run_id(args.current_run)?.to_string(),
                "--url".into(),
                graph_url(args.url.as_deref())?.into(),
                "--depth".into(),
                args.graph_depth.unwrap_or(1).to_string(),
                "--page-limit".into(),
                "30".into(),
                "--max-actions".into(),
                "10".into(),
                "--planner".into(),
                review_model(args.planner_model.as_deref())?.into(),
                "--planner-provider".into(),
                planner_provider.into(),
                "--planner-port".into(),
                review_port(args.planner_port)?.to_string(),
                "--reviewer".into(),
                review_model(args.reviewer_model.as_deref())?.into(),
                "--reviewer-provider".into(),
                reviewer_provider.into(),
                "--reviewer-port".into(),
                review_port(args.reviewer_port)?.to_string(),
                "--expected-graph-sha256".into(),
                collection_id(args.expected_graph_sha256.as_deref())?.into(),
                "--expected-catalogue-sha256".into(),
                collection_id(args.expected_catalogue_sha256.as_deref())?.into(),
                "--evidence-context".into(),
                "--strict".into(),
                "--json".into(),
            ];
            if args.require_top_tier == Some(true) {
                argv.push("--require-top-tier".into());
            }
            if planner_provider != "local" || reviewer_provider != "local" {
                argv.push("--allow-cloud-review".into());
            }
            argv
        }
        CliCommandId::ExperimentDecisionPreview | CliCommandId::ExperimentDecisionRecord => {
            let mut argv = vec![
                "report".into(),
                "experiment-decide".into(),
                "--archive-dir".into(),
                validate_directory_path(
                    required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                    "experiment archive",
                )?
                .display()
                .to_string(),
                "--protocol-sha256".into(),
                collection_id(args.protocol_sha256.as_deref())?.into(),
                "--decision".into(),
                required_arg(args.experiment_decision.as_deref(), "experimentDecision")?.into(),
                "--reason".into(),
                required_arg(args.experiment_reason.as_deref(), "experimentReason")?.into(),
                "--json".into(),
            ];
            for hash in args.expected_results.as_deref().unwrap_or_default() {
                argv.extend([
                    "--expected-result".into(),
                    collection_id(Some(hash))?.into(),
                ]);
            }
            if command == CliCommandId::ExperimentDecisionRecord {
                argv.extend([
                    "--decision-sha256".into(),
                    collection_id(args.decision_sha256.as_deref())?.into(),
                    "--allow-write".into(),
                ]);
            }
            argv
        }
        CliCommandId::ExperimentRegisterPreview
        | CliCommandId::ExperimentRegisterRecord
        | CliCommandId::ExperimentPower => {
            let power = command == CliCommandId::ExperimentPower;
            let mut argv = vec![
                "report".into(),
                if power {
                    "experiment-power"
                } else {
                    "experiment-register"
                }
                .into(),
                "--protocol".into(),
                experiment_protocol_path(args)?.display().to_string(),
                "--protocol-sha256".into(),
                collection_id(args.protocol_sha256.as_deref())?.into(),
                "--json".into(),
            ];
            if power {
                for (flag, value) in [
                    (
                        "--assumed-effect",
                        experiment_number(args.assumed_effect, -1_000_000., 1_000_000., "effect")?,
                    ),
                    (
                        "--pair-sd",
                        experiment_number(args.pair_sd, 0.000001, 1_000_000., "SD")?,
                    ),
                    (
                        "--target-power",
                        experiment_number(args.target_power, 0.5, 0.999, "power")?,
                    ),
                    (
                        "--design-effect",
                        experiment_number(args.design_effect, 1., 1000., "design effect")?,
                    ),
                ] {
                    argv.push(format!("{flag}={value}"));
                }
                argv.push("--strict".into());
            } else {
                argv.extend([
                    "--archive-dir".into(),
                    validate_directory_path(
                        required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                        "experiment archive",
                    )?
                    .display()
                    .to_string(),
                ]);
                if command == CliCommandId::ExperimentRegisterRecord {
                    argv.push("--allow-write".into());
                }
            }
            argv
        }
        CliCommandId::ExperimentEvaluationPreview | CliCommandId::ExperimentEvaluationArchive => {
            let mut argv = vec![
                "report".into(),
                "seo-experiment".into(),
                "--protocol".into(),
                archived_experiment_protocol(args)?.display().to_string(),
                "--protocol-sha256".into(),
                collection_id(args.protocol_sha256.as_deref())?.into(),
                "--strict".into(),
                "--json".into(),
            ];
            for (flag, value) in ["--pre1", "--pre2", "--post"]
                .iter()
                .zip(args.experiment_collections.as_deref().unwrap_or_default())
            {
                argv.extend([(*flag).into(), value.clone()]);
            }
            for (flag, value) in [
                "--concurrent-release",
                "--algorithm-change",
                "--tracking-change",
                "--cohort-interference",
            ]
            .iter()
            .zip(args.experiment_confounders.as_deref().unwrap_or_default())
            {
                argv.extend([(*flag).into(), value.clone()]);
            }
            if command == CliCommandId::ExperimentEvaluationArchive {
                argv.extend([
                    "--archive-dir".into(),
                    validate_directory_path(
                        required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                        "experiment archive",
                    )?
                    .display()
                    .to_string(),
                    "--allow-write".into(),
                    "--expected-result-sha256".into(),
                    collection_id(args.experiment_result_sha256.as_deref())?.into(),
                ]);
            } else {
                argv.push("--preview-result".into());
            }
            argv
        }
        CliCommandId::ExperimentStatus => vec![
            "report".into(),
            "experiment-status".into(),
            "--archive-dir".into(),
            validate_directory_path(
                required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                "experiment archive",
            )?
            .display()
            .to_string(),
            "--protocol-sha256".into(),
            collection_id(args.protocol_sha256.as_deref())?.into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::ActionCatalogue => vec![
            "report".into(),
            "action-plan".into(),
            "--previous-run".into(),
            graph_run_id(args.previous_run)?.to_string(),
            "--current-run".into(),
            graph_run_id(args.current_run)?.to_string(),
            "--url".into(),
            graph_url(args.url.as_deref())?.into(),
            "--depth".into(),
            args.graph_depth.unwrap_or(1).to_string(),
            "--page-limit".into(),
            "30".into(),
            "--max-actions".into(),
            "10".into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::EvidenceGraph => vec![
            "report".into(),
            "evidence-graph".into(),
            "--previous-run".into(),
            graph_run_id(args.previous_run)?.to_string(),
            "--current-run".into(),
            graph_run_id(args.current_run)?.to_string(),
            "--url".into(),
            graph_url(args.url.as_deref())?.into(),
            "--depth".into(),
            args.graph_depth.unwrap_or(1).to_string(),
            "--limit".into(),
            "30".into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::RobustAnomalies => {
            let mut argv = vec![
                "report".into(),
                "robust-anomalies".into(),
                "--previous".into(),
                collection_id(args.previous_collection.as_deref())?.into(),
                "--current".into(),
                collection_id(args.current_collection.as_deref())?.into(),
                "--weekly".into(),
                "--strict".into(),
                "--json".into(),
            ];
            if args.anomaly_trend == Some(true) {
                argv.push("--trend".into());
            }
            if args.anomaly_adaptive == Some(true) {
                argv.push("--adaptive".into());
            }
            argv
        }
        CliCommandId::ContentDecay => vec![
            "report".into(),
            "content-decay".into(),
            "--previous".into(),
            collection_id(args.previous_collection.as_deref())?.into(),
            "--current".into(),
            collection_id(args.current_collection.as_deref())?.into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::ReportDiff => {
            let mut argv = vec!["report".into(), "diff".into()];
            if let Some(base) = args.base.as_deref() {
                argv.push("--base".into());
                argv.push(validate_period(base, "base")?.to_string());
            }
            if let Some(head) = args.head.as_deref() {
                argv.push("--head".into());
                argv.push(validate_period(head, "head")?.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::GeoRegression | CliCommandId::GeoSchemaRegression => {
            let sub = if command == CliCommandId::GeoRegression {
                "regression"
            } else {
                "schema-regression"
            };
            vec![
                "geo".into(),
                sub.into(),
                "--baseline".into(),
                validate_html_snapshot_path(required_arg(
                    args.baseline_file.as_deref(),
                    "baselineFile",
                )?)?
                .display()
                .to_string(),
                "--candidate".into(),
                validate_html_snapshot_path(required_arg(
                    args.candidate_file.as_deref(),
                    "candidateFile",
                )?)?
                .display()
                .to_string(),
                "--json".into(),
            ]
        }
        CliCommandId::GeoTopics => vec![
            "geo".into(),
            "topics".into(),
            "--manifest".into(),
            validate_topic_manifest_path(required_arg(args.file.as_deref(), "file")?)?
                .display()
                .to_string(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::GeoPolicy => vec![
            "geo".into(),
            "policy".into(),
            "--site".into(),
            validate_http_url(required_arg(args.url.as_deref(), "url")?, "site origin")?.into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::GeoContent => vec![
            "geo".into(),
            "content".into(),
            "--url".into(),
            validate_http_url(required_arg(args.url.as_deref(), "url")?, "page URL")?.into(),
            "--strict".into(),
            "--json".into(),
        ],
        CliCommandId::JobList
        | CliCommandId::JobStatus
        | CliCommandId::JobRecoverInspect
        | CliCommandId::JobRecoverFailed
        | CliCommandId::JobStart
        | CliCommandId::JobRun
        | CliCommandId::JobCancel => {
            let mut argv = vec![
                "job".into(),
                command.id().trim_start_matches("job_").replace("_", "-"),
            ];
            if matches!(
                command,
                CliCommandId::JobStatus
                    | CliCommandId::JobRun
                    | CliCommandId::JobCancel
                    | CliCommandId::JobRecoverInspect
                    | CliCommandId::JobRecoverFailed
            ) {
                argv.push(graph_run_id(args.job_id)?.to_string());
            }
            if command == CliCommandId::JobList {
                argv.extend(["--limit".into(), args.job_limit.unwrap_or(50).to_string()]);
                if let Some(id) = args.job_before_id {
                    argv.extend(["--before-id".into(), graph_run_id(Some(id))?.to_string()]);
                }
            }
            if matches!(command, CliCommandId::JobStart | CliCommandId::JobRun) {
                argv.extend([
                    "--start".into(),
                    graph_url(args.job_start_url.as_deref())?.into(),
                    "--max-urls".into(),
                    args.job_max_urls.unwrap_or(100).to_string(),
                ]);
            }
            if command == CliCommandId::JobRun {
                argv.push("--allow-network".into());
            }
            if command == CliCommandId::JobRecoverFailed {
                argv.extend([
                    "--request-sha256".into(),
                    args.job_request_sha256.clone().unwrap_or_default(),
                    "--confirm-local-interrupted".into(),
                ]);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::Crawl => {
            let mut argv = vec!["crawl".into()];
            if let Some(start) = args.start.as_deref() {
                argv.push("--start".into());
                argv.push(validate_url(start)?.to_string());
            }
            if let Some(max_urls) = args.max_urls {
                argv.push("--max-urls".into());
                argv.push(max_urls.to_string());
            }
            if args.observations == Some(true) {
                argv.push("--observations".into());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::AuthSet => {
            let provider = normalize_auth_provider(args.provider.as_deref().unwrap_or(""))?;
            vec![
                "auth".into(),
                "set".into(),
                "--provider".into(),
                provider,
                "--stdin".into(),
                "--json".into(),
            ]
        }
        CliCommandId::AuthLogout => {
            let provider = normalize_auth_provider(args.provider.as_deref().unwrap_or(""))?;
            vec![
                "auth".into(),
                "logout".into(),
                "--provider".into(),
                provider,
                "--json".into(),
            ]
        }
        CliCommandId::Init => {
            let property = validate_property(args.property.as_deref().unwrap_or(""))?;
            let config = validate_init_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let data_dir = validate_init_data_dir(args.data_dir.as_deref().unwrap_or(""))?;
            vec![
                "init".into(),
                "--property".into(),
                property,
                "--config".into(),
                config.display().to_string(),
                "--data-dir".into(),
                data_dir.display().to_string(),
                "--json".into(),
            ]
        }
        CliCommandId::SchedulePrint => {
            let cron = normalize_cron(args.cron.as_deref().unwrap_or(""))?;
            let target = normalize_schedule_target(args.target.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "schedule".into(),
                "print".into(),
                "--cron".into(),
                cron,
                "--target".into(),
                target,
            ];
            if let Some(config) = args.config_path.as_deref() {
                argv.push("--config".into());
                argv.push(validate_config_path(config)?.display().to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::LogsAnalyze => {
            let file = validate_log_file_path(args.file.as_deref().unwrap_or(""), "log file")?;
            let mut argv = vec![
                "logs".into(),
                "analyze".into(),
                "--file".into(),
                file.display().to_string(),
            ];
            if let Some(bot) = normalize_log_bot(args.bot.as_deref())? {
                argv.push("--bot".into());
                argv.push(bot);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::TasksList => {
            let mut argv = vec!["tasks".into(), "list".into()];
            if let Some(property) = args.property.as_deref() {
                argv.push("--property".into());
                argv.push(validate_task_property(property)?);
            }
            if let Some(kind) = args.kind.as_deref() {
                argv.push("--kind".into());
                argv.push(validate_task_kind(kind)?);
            }
            if let Some(state) = args.state.as_deref() {
                argv.push("--state".into());
                argv.push(normalize_task_state(state)?);
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_TASKS_LIMIT, "limit")?;
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::TasksAdd => {
            let kind = validate_task_kind(args.kind.as_deref().unwrap_or(""))?;
            let url = validate_task_url(args.url.as_deref().unwrap_or(""))?;
            let rule = validate_task_rule(args.rule.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "tasks".into(),
                "add".into(),
                "--kind".into(),
                kind,
                "--url".into(),
                url,
                "--rule".into(),
                rule,
            ];
            if let Some(property) = args.property.as_deref() {
                argv.push("--property".into());
                argv.push(validate_task_property(property)?);
            }
            if let Some(payload) = args.payload.as_ref() {
                argv.push("--payload".into());
                argv.push(encode_task_payload(payload)?);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::TasksUpdate => {
            let id = args
                .id
                .as_deref()
                .and_then(|raw| raw.trim().parse::<i64>().ok())
                .filter(|value| *value > 0)
                .ok_or_else(|| {
                    AppError::new("INVALID_ARGUMENT", "id must be a positive integer")
                })?;
            let state = normalize_task_state(args.state.as_deref().unwrap_or(""))?;
            vec![
                "tasks".into(),
                "update".into(),
                id.to_string(),
                "--state".into(),
                state,
                "--json".into(),
            ]
        }
        CliCommandId::BackupCreate => {
            let out = validate_absolute_path(args.out.as_deref().unwrap_or(""), "backup output")?;
            if !out.is_dir() {
                return Err(AppError::new(
                    "INVALID_PATH",
                    format!("backup output is not a directory: {}", out.display()),
                ));
            }
            let mut argv = vec![
                "backup".into(),
                "create".into(),
                "--out".into(),
                out.display().to_string(),
            ];
            if args.force == Some(true) {
                argv.push("--force".into());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::BackupRestore => {
            let file = validate_backup_archive_path(args.file.as_deref().unwrap_or(""))?;
            let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "backup".into(),
                "restore".into(),
                "--file".into(),
                file.display().to_string(),
                "--config".into(),
                config.display().to_string(),
            ];
            if args.allow_write == Some(true) {
                argv.push("--allow-write".into());
            }
            if let Some(token) = args.confirm.as_deref() {
                argv.push("--confirm".into());
                argv.push(validate_confirm_token(token)?);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::PortfolioList => {
            let root =
                validate_directory_path(args.root.as_deref().unwrap_or(""), "portfolio root")?;
            let mut argv = vec![
                "portfolio".into(),
                "list".into(),
                "--root".into(),
                root.display().to_string(),
            ];
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_PORTFOLIO_LIMIT, "limit")?;
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::ScheduleInstall => {
            let kind = normalize_schedule_kind(args.kind.as_deref().unwrap_or(""))?;
            let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let mut argv = vec!["schedule".into(), "install".into(), "--kind".into(), kind];
            if let Some(cron) = args.cron.as_deref() {
                argv.push("--cron".into());
                argv.push(normalize_cron(cron)?);
            }
            argv.push("--config".into());
            argv.push(config.display().to_string());
            // The engine plans by default and touches the host scheduler only
            // with this opt-in. `validate_args` requires it, and the only UI
            // path that sets it is the confirmation dialog.
            argv.push("--allow-write".into());
            argv.push("--json".into());
            argv
        }
        CliCommandId::SitemapSubmit => {
            let provider = normalize_indexing_provider(args.provider.as_deref().unwrap_or(""))?;
            let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "sitemap".into(),
                "submit".into(),
                "--provider".into(),
                provider,
                "--config".into(),
                config.display().to_string(),
            ];
            if let Some(url) = args.url.as_deref() {
                argv.push("--url".into());
                argv.push(validate_http_url(url, "sitemap URL")?.to_string());
            }
            append_write_gate(&mut argv, args)?;
            argv.push("--json".into());
            argv
        }
        CliCommandId::IndexNowSubmit => {
            let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "indexnow".into(),
                "submit".into(),
                "--from-sitemap".into(),
                "--config".into(),
                config.display().to_string(),
            ];
            if let Some(url) = args.sitemap_url.as_deref() {
                argv.push("--sitemap-url".into());
                argv.push(validate_http_url(url, "sitemap URL")?.to_string());
            }
            append_write_gate(&mut argv, args)?;
            argv.push("--json".into());
            argv
        }
        CliCommandId::BingSubmit => {
            // The command group is already Bing; an optional provider field is
            // accepted for UI symmetry but never emitted as `--provider`.
            if let Some(provider) = args.provider.as_deref() {
                normalize_indexing_provider(provider)?;
            }
            let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
            let mut argv = vec![
                "bing".into(),
                "submit".into(),
                "--config".into(),
                config.display().to_string(),
            ];
            for url in args.urls.as_deref().unwrap_or_default() {
                argv.push("--url".into());
                argv.push(validate_http_url(url, "submit URL")?.to_string());
            }
            if args.from_sitemap == Some(true) {
                argv.push("--from-sitemap".into());
            }
            if let Some(url) = args.sitemap_url.as_deref() {
                argv.push("--sitemap-url".into());
                argv.push(validate_http_url(url, "sitemap URL")?.to_string());
            }
            append_write_gate(&mut argv, args)?;
            argv.push("--json".into());
            argv
        }
        CliCommandId::BingSitemaps => bing_read_argv("sitemaps", args)?,
        CliCommandId::BingIssues => bing_read_argv("issues", args)?,
        CliCommandId::BingQuota => bing_read_argv("quota", args)?,
        CliCommandId::GscInspect => {
            let url = validate_http_url(required_arg(args.url.as_deref(), "url")?, "url")?;
            let mut argv = vec!["gsc".into(), "inspect".into(), "--url".into(), url.into()];
            if let Some(language) = args.language.as_deref() {
                argv.push("--language".into());
                argv.push(normalize_language(language)?);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::GscSitemaps => {
            let mut argv = vec!["gsc".into(), "sitemaps".into()];
            if let Some(index) = args.sitemap_index.as_deref() {
                argv.push("--sitemap-index".into());
                argv.push(validate_http_url(index, "sitemap index")?.into());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::YandexIndexing => {
            let mut argv = vec!["yandex".into(), "indexing".into()];
            append_date_window(&mut argv, args)?;
            argv.push("--json".into());
            argv
        }
        CliCommandId::YandexSitemaps => {
            let mut argv = vec!["yandex".into(), "sitemaps".into()];
            if let Some(id) = args.id.as_deref() {
                argv.push("--id".into());
                argv.push(normalize_provider_id(id, "id")?);
            }
            if let Some(parent) = args.parent_id.as_deref() {
                argv.push("--parent-id".into());
                argv.push(normalize_provider_id(parent, "parentId")?);
            }
            if let Some(limit) = args.limit {
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::YandexQueue => {
            let mut argv = vec!["yandex".into(), "queue".into()];
            if let Some(id) = args.id.as_deref() {
                argv.push("--id".into());
                argv.push(normalize_provider_id(id, "id")?);
            }
            if let Some(limit) = args.limit {
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            if let Some(offset) = args.offset {
                argv.push("--offset".into());
                argv.push(offset.to_string());
            }
            append_date_window(&mut argv, args)?;
            argv.push("--json".into());
            argv
        }
        CliCommandId::BingPages => bing_stats_argv("pages"),
        CliCommandId::BingTraffic => bing_stats_argv("traffic"),
        CliCommandId::BingCrawl => bing_stats_argv("crawl"),
        CliCommandId::BingUrlinfo => {
            let url = validate_bing_target(required_arg(args.url.as_deref(), "url")?, "url")?;
            vec![
                "bing".into(),
                "urlinfo".into(),
                "--url".into(),
                url,
                "--json".into(),
            ]
        }
        CliCommandId::BingJoins => {
            let mut argv = vec!["bing".into(), "joins".into()];
            if let Some(query) = args.query.as_deref() {
                argv.push("--query".into());
                argv.push(normalize_query_text(query)?);
            }
            if let Some(page) = args.page.as_deref() {
                argv.push("--page".into());
                argv.push(validate_bing_target(page, "page")?);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::MetrikaPages => metrika_read_argv("pages", args, true)?,
        CliCommandId::MetrikaGoals => metrika_read_argv("goals", args, true)?,
        CliCommandId::MetrikaDevices => metrika_read_argv("devices", args, true)?,
        CliCommandId::MetrikaCountries => metrika_read_argv("countries", args, true)?,
        CliCommandId::MetrikaEngagement => metrika_read_argv("engagement", args, false)?,
        CliCommandId::MetrikaBytime => {
            let mut argv = metrika_read_argv("bytime", args, false)?;
            // `--group` goes before the trailing `--json`.
            if let Some(group) = args.group.as_deref() {
                let json = argv.pop();
                argv.push("--group".into());
                argv.push(normalize_metrika_group(group)?);
                if let Some(json) = json {
                    argv.push(json);
                }
            }
            argv
        }
        CliCommandId::CwvAudits => {
            let url = validate_http_url(required_arg(args.url.as_deref(), "url")?, "url")?;
            let mut argv = vec!["cwv".into(), "audits".into(), "--url".into(), url.into()];
            if let Some(strategy) = args.strategy.as_deref() {
                argv.push("--strategy".into());
                argv.push(normalize_cwv_strategy(strategy)?);
            }
            for category in normalize_cwv_categories(args.category.as_deref())? {
                argv.push("--category".into());
                argv.push(category);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::CwvHistory => {
            let url = args
                .url
                .as_deref()
                .map(|value| validate_http_url(value, "url"))
                .transpose()?;
            let origin = args
                .origin
                .as_deref()
                .map(|value| validate_http_url(value, "origin"))
                .transpose()?;
            let mut argv = vec!["cwv".into(), "history".into()];
            if let Some(url) = url {
                argv.push("--url".into());
                argv.push(url.into());
            }
            if let Some(origin) = origin {
                argv.push("--origin".into());
                argv.push(origin.into());
            }
            if let Some(device) = args.device.as_deref() {
                argv.push("--device".into());
                argv.push(normalize_cwv_device(device)?);
            }
            if let Some(weeks) = args.weeks {
                argv.push("--weeks".into());
                argv.push(weeks.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::IndexingStatus => {
            let provider =
                normalize_indexing_status_provider(args.provider.as_deref().unwrap_or("all"))?;
            let mut argv = vec![
                "indexing".into(),
                "status".into(),
                "--provider".into(),
                provider,
            ];
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_INDEXING_ROWS, "limit")?;
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            if args.live == Some(true) {
                argv.push("--live".into());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::IndexingHistory => {
            let mut argv = vec!["indexing".into(), "history".into()];
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_INDEXING_ROWS, "limit")?;
                argv.push("--limit".into());
                argv.push(limit.to_string());
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::IndexingWriteAttempts | CliCommandId::ReportDeliveryAttempts => {
            let mut argv = if command == CliCommandId::IndexingWriteAttempts {
                vec!["indexing".into(), "write-attempts".into()]
            } else {
                vec![
                    "report".into(),
                    "delivery-attempts".into(),
                    "--include-resolved".into(),
                ]
            };
            if let Some(id) = args.id.as_deref() {
                argv.extend(["--attempt-id".into(), id.into()]);
            }
            if let Some(limit) = args.limit {
                argv.extend(["--limit".into(), limit.to_string()]);
            }
            if let Some(offset) = args.offset {
                argv.extend(["--offset".into(), offset.to_string()]);
            }
            argv.push("--json".into());
            argv
        }
        CliCommandId::ScheduleStatus => {
            let kind = normalize_schedule_status_kind(args.kind.as_deref().unwrap_or(""))?;
            let mut argv = vec!["schedule".into(), "status".into(), "--kind".into(), kind];
            if let Some(target) = args.target.as_deref() {
                argv.push("--target".into());
                argv.push(normalize_schedule_target(target)?);
            }
            argv.push("--json".into());
            argv
        }
    };
    Ok(argv)
}

/// The three read-only Bing views share one shape: the active config and
/// `--json`, with no write flag, token or provider field.
fn bing_read_argv(subcommand: &str, args: &CliArgs) -> AppResult<Vec<String>> {
    let config = validate_config_path(args.config_path.as_deref().unwrap_or(""))?;
    Ok(vec![
        "bing".into(),
        subcommand.into(),
        "--config".into(),
        config.display().to_string(),
        "--json".into(),
    ])
}

/// Bing statistics reads take the site from `providers.bing.site`; the desktop
/// never sends `--site`, so one workspace cannot read another site's rows.
fn bing_stats_argv(subcommand: &str) -> Vec<String> {
    vec!["bing".into(), subcommand.into(), "--json".into()]
}

/// Every `metrika` read uses the same window flags; `limit` is omitted for the
/// commands whose engine signature does not accept it.
fn metrika_read_argv(
    subcommand: &str,
    args: &CliArgs,
    include_limit: bool,
) -> AppResult<Vec<String>> {
    let days = args.days.unwrap_or(DEFAULT_DAYS).to_string();
    let lag_days = args.lag_days.unwrap_or(DEFAULT_LAG_DAYS).to_string();
    let mut argv = vec![
        "metrika".into(),
        subcommand.into(),
        "--days".into(),
        days,
        "--lag-days".into(),
        lag_days,
    ];
    if include_limit {
        if let Some(limit) = args.limit {
            argv.push("--limit".into());
            argv.push(limit.to_string());
        }
    }
    argv.push("--json".into());
    Ok(argv)
}

fn append_date_window(argv: &mut Vec<String>, args: &CliArgs) -> AppResult<()> {
    if let Some(from) = args.date_from.as_deref() {
        argv.push("--date-from".into());
        argv.push(normalize_iso_date(from, "dateFrom")?.into());
    }
    if let Some(to) = args.date_to.as_deref() {
        argv.push("--date-to".into());
        argv.push(normalize_iso_date(to, "dateTo")?.into());
    }
    Ok(())
}

fn required_arg<'a>(value: Option<&'a str>, label: &str) -> AppResult<&'a str> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AppError::new("INVALID_ARGUMENT", format!("{label} is required")))
}

/// BCP-47 is broader than the engine needs; the shell keeps the value to
/// language subtags so nothing but a locale can reach argv.
fn normalize_language(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.len() < 2 || value.len() > 35 {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "language must be a 2..35 character BCP-47 tag",
        ));
    }
    if !value.starts_with(|ch: char| ch.is_ascii_alphabetic())
        || value.ends_with('-')
        || value.contains("--")
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("language {raw:?} is not a BCP-47 language tag"),
        ));
    }
    Ok(value.to_string())
}

fn normalize_iso_date<'a>(raw: &'a str, label: &str) -> AppResult<&'a str> {
    let value = raw.trim();
    if !is_iso_date(value) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must be YYYY-MM-DD, got {raw:?}"),
        ));
    }
    Ok(value)
}

/// Provider ids (sitemap, parent sitemap, recrawl task) are opaque strings.
/// The shell only enforces a bounded, option-safe charset.
fn normalize_provider_id(raw: &str, label: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} is empty"),
        ));
    }
    if value.len() > 128 || value.starts_with('-') {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must be at most 128 characters and must not start with '-'"),
        ));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must not contain whitespace or control characters"),
        ));
    }
    Ok(value.to_string())
}

/// `bing joins --query` is free text, so spaces are allowed; control
/// characters and an option prefix are not.
fn normalize_query_text(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "query is empty"));
    }
    if value.len() > 512 {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "query is longer than 512 characters",
        ));
    }
    if value.starts_with('-') || value.chars().any(char::is_control) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "query must not start with '-' or contain control characters",
        ));
    }
    Ok(value.to_string())
}

/// Bing's `GetUrlInfo`/`GetPageQueryStats` accept an absolute URL or
/// `domain:<host>`; nothing else.
fn validate_bing_target(raw: &str, label: &str) -> AppResult<String> {
    let value = raw.trim();
    if let Some(host) = value.strip_prefix("domain:") {
        if !is_host_like(host) {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                format!("{label} has an invalid domain target: {raw:?}"),
            ));
        }
        return Ok(format!("domain:{}", host.to_ascii_lowercase()));
    }
    validate_http_url(value, label).map(str::to_string)
}

const METRIKA_GROUPS: &[&str] = &["day", "week", "month"];
const CWV_STRATEGIES: &[&str] = &["mobile", "desktop"];
const CWV_DEVICES: &[&str] = &["phone", "desktop", "tablet"];
const CWV_CATEGORIES: &[&str] = &["performance", "seo", "accessibility", "best-practices"];

fn normalize_metrika_group(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if METRIKA_GROUPS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("group {raw:?} is not a Metrika interval"),
        )
        .with_details(serde_json::json!({ "allowed": METRIKA_GROUPS })))
    }
}

fn normalize_cwv_strategy(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if CWV_STRATEGIES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("strategy {raw:?} is not supported by Lighthouse"),
        )
        .with_details(serde_json::json!({ "allowed": CWV_STRATEGIES })))
    }
}

fn normalize_cwv_device(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if CWV_DEVICES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("device {raw:?} is not a CrUX form factor"),
        )
        .with_details(serde_json::json!({ "allowed": CWV_DEVICES })))
    }
}

fn normalize_cwv_categories(values: Option<&[String]>) -> AppResult<Vec<String>> {
    let mut categories: Vec<String> = Vec::new();
    for raw in values.unwrap_or_default() {
        let value = raw.trim().to_ascii_lowercase();
        if !CWV_CATEGORIES.contains(&value.as_str()) {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                format!("category {raw:?} is not a Lighthouse category"),
            )
            .with_details(serde_json::json!({ "allowed": CWV_CATEGORIES })));
        }
        if !categories.contains(&value) {
            categories.push(value);
        }
    }
    Ok(categories)
}

/// Every argument the webview actually set. The diagnostics commands accept a
/// short per-command allow-list, so a field that belongs to another command is
/// rejected instead of being silently ignored.
fn set_arg_fields(args: &CliArgs) -> BTreeSet<&'static str> {
    let mut fields = BTreeSet::new();
    let mut add = |name: &'static str, present: bool| {
        if present {
            fields.insert(name);
        }
    };
    add("days", args.days.is_some());
    add("lagDays", args.lag_days.is_some());
    add("base", args.base.is_some());
    add("head", args.head.is_some());
    add("previousCollection", args.previous_collection.is_some());
    add("currentCollection", args.current_collection.is_some());
    add("anomalyTrend", args.anomaly_trend.is_some());
    add("anomalyAdaptive", args.anomaly_adaptive.is_some());
    add("previousRun", args.previous_run.is_some());
    add("currentRun", args.current_run.is_some());
    add("graphDepth", args.graph_depth.is_some());
    add("plannerModel", args.planner_model.is_some());
    add("reviewerModel", args.reviewer_model.is_some());
    add("plannerProvider", args.planner_provider.is_some());
    add("reviewerProvider", args.reviewer_provider.is_some());
    add("requireTopTier", args.require_top_tier.is_some());
    add("plannerPort", args.planner_port.is_some());
    add("reviewerPort", args.reviewer_port.is_some());
    add("expectedGraphSha256", args.expected_graph_sha256.is_some());
    add(
        "expectedCatalogueSha256",
        args.expected_catalogue_sha256.is_some(),
    );
    add("experimentArchive", args.experiment_archive.is_some());
    add("protocolSha256", args.protocol_sha256.is_some());
    add("experimentDecision", args.experiment_decision.is_some());
    add("experimentReason", args.experiment_reason.is_some());
    add("expectedResults", args.expected_results.is_some());
    add("decisionSha256", args.decision_sha256.is_some());
    add("protocolName", args.protocol_name.is_some());
    add("assumedEffect", args.assumed_effect.is_some());
    add("pairSd", args.pair_sd.is_some());
    add("targetPower", args.target_power.is_some());
    add("designEffect", args.design_effect.is_some());
    add(
        "experimentCollections",
        args.experiment_collections.is_some(),
    );
    add(
        "experimentConfounders",
        args.experiment_confounders.is_some(),
    );
    add(
        "experimentResultSha256",
        args.experiment_result_sha256.is_some(),
    );
    add("knowledgeDir", args.knowledge_dir.is_some());
    add("manifestName", args.manifest_name.is_some());
    add("manifestSha256", args.manifest_sha256.is_some());
    add("annName", args.ann_name.is_some());
    add("annSha256", args.ann_sha256.is_some());
    add("knowledgeQuery", args.knowledge_query.is_some());
    add("knowledgeMode", args.knowledge_mode.is_some());
    add("embeddingModel", args.embedding_model.is_some());
    add("embeddingPort", args.embedding_port.is_some());
    add("jobId", args.job_id.is_some());
    add("jobBeforeId", args.job_before_id.is_some());
    add("jobRequestSha256", args.job_request_sha256.is_some());
    add("jobLimit", args.job_limit.is_some());
    add("jobStartUrl", args.job_start_url.is_some());
    add("jobMaxUrls", args.job_max_urls.is_some());
    add("start", args.start.is_some());
    add("maxUrls", args.max_urls.is_some());
    add("observations", args.observations.is_some());
    add("baselineFile", args.baseline_file.is_some());
    add("candidateFile", args.candidate_file.is_some());
    add("out", args.out.is_some());
    add("provider", args.provider.is_some());
    add("property", args.property.is_some());
    add("configPath", args.config_path.is_some());
    add("dataDir", args.data_dir.is_some());
    add("cron", args.cron.is_some());
    add("target", args.target.is_some());
    add("file", args.file.is_some());
    add("bot", args.bot.is_some());
    add("kind", args.kind.is_some());
    add("state", args.state.is_some());
    add("limit", args.limit.is_some());
    add("url", args.url.is_some());
    add("urls", args.urls.is_some());
    add("fromSitemap", args.from_sitemap.is_some());
    add("sitemapUrl", args.sitemap_url.is_some());
    add("rule", args.rule.is_some());
    add("payload", args.payload.is_some());
    add("id", args.id.is_some());
    add("force", args.force.is_some());
    add("allowWrite", args.allow_write.is_some());
    add("confirm", args.confirm.is_some());
    add("root", args.root.is_some());
    add("language", args.language.is_some());
    add("sitemapIndex", args.sitemap_index.is_some());
    add("dateFrom", args.date_from.is_some());
    add("dateTo", args.date_to.is_some());
    add("parentId", args.parent_id.is_some());
    add("offset", args.offset.is_some());
    add("query", args.query.is_some());
    add("page", args.page.is_some());
    add("group", args.group.is_some());
    add("strategy", args.strategy.is_some());
    add("category", args.category.is_some());
    add("device", args.device.is_some());
    add("weeks", args.weeks.is_some());
    add("origin", args.origin.is_some());
    add("live", args.live.is_some());
    fields
}

fn reject_unexpected_args(
    command: CliCommandId,
    args: &CliArgs,
    allowed: &[&str],
) -> AppResult<()> {
    let allowed: BTreeSet<&str> = allowed.iter().copied().collect();
    let fields = set_arg_fields(args);
    let unexpected: Vec<&str> = fields.difference(&allowed).copied().collect();
    if unexpected.is_empty() {
        return Ok(());
    }
    Err(AppError::new(
        "INVALID_ARGUMENT",
        format!("{} does not accept {}", command.id(), unexpected.join(", ")),
    )
    .with_details(serde_json::json!({
        "command": command.id(),
        "unexpected": unexpected,
        "allowed": allowed,
    })))
}

/// The write opt-in and token are appended only when the UI confirmed the
/// reviewed plan. A token without the opt-in is rejected by `validate_args`.
fn append_write_gate(argv: &mut Vec<String>, args: &CliArgs) -> AppResult<()> {
    if args.allow_write == Some(true) {
        argv.push("--allow-write".into());
    }
    if let Some(token) = args.confirm.as_deref() {
        argv.push("--confirm".into());
        argv.push(validate_confirm_token(token)?);
    }
    Ok(())
}

/// Only Bing exposes a sitemap submit or native URL submission endpoint in the
/// desktop contract. The engine may grow other providers later; until then the
/// shell refuses them.
fn normalize_indexing_provider(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if value == "bing" {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("provider {raw:?} is not supported for Bing indexing"),
        )
        .with_details(serde_json::json!({ "allowed": ["bing"] })))
    }
}

/// `indexing status` reads every provider the engine knows. The card asks for
/// `all`; a narrower value is still a read-only filter.
const INDEXING_STATUS_PROVIDERS: &[&str] = &["all", "bing", "yandex", "gsc", "indexnow"];

fn normalize_indexing_status_provider(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if INDEXING_STATUS_PROVIDERS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("provider {raw:?} is not an indexing provider"),
        )
        .with_details(serde_json::json!({ "allowed": INDEXING_STATUS_PROVIDERS })))
    }
}

fn knowledge_manifest(args: &CliArgs) -> AppResult<std::path::PathBuf> {
    let dir = validate_directory_path(
        required_arg(args.knowledge_dir.as_deref(), "knowledgeDir")?,
        "knowledge directory",
    )?;
    let name = required_arg(args.manifest_name.as_deref(), "manifestName")?;
    let stem = name.strip_suffix(".json").unwrap_or("");
    if stem.is_empty()
        || stem.len() > 81
        || !stem
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON" | "PRN" | "AUX" | "NUL"
        )
        || (stem.len() == 4
            && (stem.to_ascii_uppercase().starts_with("COM")
                || stem.to_ascii_uppercase().starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "manifest must be a simple JSON filename",
        ));
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|_| AppError::new("INVALID_PATH", "manifest unavailable"))?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() > 16384
        || std::fs::canonicalize(&path)
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            != std::fs::canonicalize(&dir).ok()
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "manifest must be a bounded regular file in approved directory",
        ));
    }
    Ok(path)
}

fn knowledge_ann_path(args: &CliArgs, new_file: bool) -> AppResult<std::path::PathBuf> {
    let manifest = knowledge_manifest(args)?;
    let name = required_arg(args.ann_name.as_deref(), "annName")?;
    let stem = name.strip_suffix(".json").unwrap_or("");
    if stem.is_empty()
        || stem.len() > 81
        || !stem
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || matches!(
            stem.to_ascii_uppercase().as_str(),
            "CON" | "PRN" | "AUX" | "NUL"
        )
        || (stem.len() == 4
            && (stem.to_ascii_uppercase().starts_with("COM")
                || stem.to_ascii_uppercase().starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "ANN artifact must be a simple JSON filename",
        ));
    }
    let dir = manifest
        .parent()
        .ok_or_else(|| AppError::new("INVALID_PATH", "manifest parent unavailable"))?;
    let path = dir.join(name);
    if new_file {
        match std::fs::symlink_metadata(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(path),
            _ => {
                return Err(AppError::new(
                    "INVALID_PATH",
                    "ANN artifact destination must not exist",
                ))
            }
        }
    }
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|_| AppError::new("INVALID_PATH", "ANN artifact unavailable"))?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() > 3_000_000
        || std::fs::canonicalize(&path)
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            != std::fs::canonicalize(dir).ok()
        || std::fs::canonicalize(&path).ok() == std::fs::canonicalize(&manifest).ok()
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "ANN artifact must be a bounded regular file beside manifest",
        ));
    }
    Ok(path)
}

fn archived_experiment_protocol(args: &CliArgs) -> AppResult<std::path::PathBuf> {
    let mut copy = args.clone();
    copy.protocol_name = Some(format!(
        "protocol-{}.json",
        collection_id(args.protocol_sha256.as_deref())?
    ));
    experiment_protocol_path(&copy)
}

fn experiment_protocol_path(args: &CliArgs) -> AppResult<std::path::PathBuf> {
    let dir = validate_directory_path(
        required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
        "experiment archive",
    )?;
    let name = required_arg(args.protocol_name.as_deref(), "protocolName")?;
    let stem = name.strip_suffix(".json").unwrap_or("");
    let upper = stem.to_ascii_uppercase();
    if stem.is_empty()
        || stem.len() > 100
        || !stem.as_bytes()[0].is_ascii_alphanumeric()
        || !stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
        || matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "protocol must be a simple JSON filename",
        ));
    }
    let path = dir.join(name);
    let meta = std::fs::symlink_metadata(&path)
        .map_err(|_| AppError::new("INVALID_PATH", "protocol unavailable"))?;
    if !meta.is_file()
        || meta.file_type().is_symlink()
        || meta.len() > 2_000_000
        || std::fs::canonicalize(&path)
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            != std::fs::canonicalize(&dir).ok()
    {
        return Err(AppError::new(
            "INVALID_PATH",
            "protocol must be a bounded regular file in approved directory",
        ));
    }
    Ok(path)
}

fn experiment_number(value: Option<f64>, min: f64, max: f64, label: &str) -> AppResult<f64> {
    value
        .filter(|x| x.is_finite() && *x >= min && *x <= max)
        .ok_or_else(|| AppError::new("INVALID_ARGUMENT", format!("invalid {label}")))
}

fn collection_id(value: Option<&str>) -> AppResult<&str> {
    let value = required_arg(value, "collection SHA-256")?;
    if value.len() != 64
        || !value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "expected lowercase collection SHA-256",
        ));
    }
    Ok(value)
}

fn validate_args(command: CliCommandId, args: &CliArgs) -> AppResult<()> {
    let reject = |field: &str| -> AppResult<()> {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{field} is not accepted by {}", command.id()),
        ))
    };

    if !matches!(
        command,
        CliCommandId::JobList
            | CliCommandId::JobStatus
            | CliCommandId::JobRecoverInspect
            | CliCommandId::JobRecoverFailed
            | CliCommandId::JobStart
            | CliCommandId::JobRun
            | CliCommandId::JobCancel
    ) && (args.job_id.is_some()
        || args.job_request_sha256.is_some()
        || args.job_before_id.is_some()
        || args.job_limit.is_some()
        || args.job_start_url.is_some()
        || args.job_max_urls.is_some())
    {
        return reject("managed job arguments");
    }
    if !matches!(
        command,
        CliCommandId::GeoRegression | CliCommandId::GeoSchemaRegression
    ) && (args.baseline_file.is_some() || args.candidate_file.is_some())
    {
        return reject("snapshot files");
    }
    if command != CliCommandId::Crawl && args.observations.is_some() {
        return reject("observations");
    }
    if !matches!(
        command,
        CliCommandId::ContentDecay | CliCommandId::RobustAnomalies
    ) && (args.previous_collection.is_some() || args.current_collection.is_some())
    {
        return reject("collection IDs");
    }
    if command != CliCommandId::RobustAnomalies
        && (args.anomaly_trend.is_some() || args.anomaly_adaptive.is_some())
    {
        return reject("anomalyTrend");
    }
    if !matches!(
        command,
        CliCommandId::EvidenceGraph | CliCommandId::ActionCatalogue | CliCommandId::AgentConsilium
    ) && (args.previous_run.is_some()
        || args.current_run.is_some()
        || args.graph_depth.is_some())
    {
        return reject("graph arguments");
    }
    if command != CliCommandId::AgentConsilium
        && (args.planner_model.is_some()
            || args.reviewer_model.is_some()
            || args.planner_provider.is_some()
            || args.reviewer_provider.is_some()
            || args.require_top_tier.is_some()
            || args.planner_port.is_some()
            || args.reviewer_port.is_some()
            || args.expected_graph_sha256.is_some()
            || args.expected_catalogue_sha256.is_some())
    {
        return reject("consilium arguments");
    }
    if !matches!(
        command,
        CliCommandId::ExperimentStatus
            | CliCommandId::ExperimentDecisionPreview
            | CliCommandId::ExperimentDecisionRecord
            | CliCommandId::ExperimentRegisterPreview
            | CliCommandId::ExperimentRegisterRecord
            | CliCommandId::ExperimentPower
            | CliCommandId::ExperimentEvaluationPreview
            | CliCommandId::ExperimentEvaluationArchive
    ) && (args.experiment_archive.is_some()
        || args.protocol_sha256.is_some()
        || args.experiment_decision.is_some()
        || args.experiment_reason.is_some()
        || args.expected_results.is_some()
        || args.decision_sha256.is_some()
        || args.protocol_name.is_some()
        || args.assumed_effect.is_some()
        || args.pair_sd.is_some()
        || args.target_power.is_some()
        || args.design_effect.is_some()
        || args.experiment_collections.is_some()
        || args.experiment_confounders.is_some()
        || args.experiment_result_sha256.is_some())
    {
        return reject("experiment archive arguments");
    }
    if !matches!(
        command,
        CliCommandId::KnowledgeSearch
            | CliCommandId::KnowledgeAnnPreview
            | CliCommandId::KnowledgeAnnCreate
    ) && (args.ann_name.is_some()
        || args.ann_sha256.is_some()
        || args.knowledge_dir.is_some()
        || args.manifest_name.is_some()
        || args.manifest_sha256.is_some()
        || args.knowledge_query.is_some()
        || args.knowledge_mode.is_some()
        || args.embedding_model.is_some()
        || args.embedding_port.is_some())
    {
        return reject("knowledge search arguments");
    }
    // The per-URL list and the sitemap-source switch belong to `bing_submit`.
    // A single top-level guard keeps every other arm from silently ignoring
    // them as the command surface grows.
    if command != CliCommandId::BingSubmit && (args.urls.is_some() || args.from_sitemap.is_some()) {
        return reject("urls/fromSitemap");
    }
    // OAuth connector fields belong to `auth_login`. Rejecting them once here
    // keeps every other command from silently ignoring a login attempt.
    if command != CliCommandId::AuthLogin && args.has_oauth_login_args() {
        return reject("oauth login arguments");
    }
    // Diagnostics fields belong to the read-only platform reads. Every other
    // command rejects them here, so a new field cannot be ignored silently.
    if !command.is_diagnostics()
        && !matches!(
            command,
            CliCommandId::IndexingWriteAttempts | CliCommandId::ReportDeliveryAttempts
        )
        && args.has_diagnostic_args()
    {
        return reject("diagnostic arguments");
    }

    if command.is_diagnostics() {
        return validate_diagnostics_args(command, args);
    }

    match command {
        CliCommandId::JobList => {
            reject_unexpected_args(command, args, &["jobLimit", "jobBeforeId"])?;
            validate_range(args.job_limit.unwrap_or(50), 1, 200, "jobLimit")?;
            if let Some(id) = args.job_before_id {
                graph_run_id(Some(id))?;
            }
        }
        CliCommandId::JobRecoverFailed => {
            reject_unexpected_args(command, args, &["jobId", "jobRequestSha256"])?;
            graph_run_id(args.job_id)?;
            let digest = args.job_request_sha256.as_deref().unwrap_or("");
            if digest.len() != 64
                || !digest
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "Expected exact lowercase request SHA-256",
                ));
            }
        }
        CliCommandId::JobStatus | CliCommandId::JobCancel | CliCommandId::JobRecoverInspect => {
            reject_unexpected_args(command, args, &["jobId"])?;
            graph_run_id(args.job_id)?;
        }
        CliCommandId::JobStart | CliCommandId::JobRun => {
            let allowed = if command == CliCommandId::JobRun {
                &["jobId", "jobStartUrl", "jobMaxUrls"][..]
            } else {
                &["jobStartUrl", "jobMaxUrls"][..]
            };
            reject_unexpected_args(command, args, allowed)?;
            if command == CliCommandId::JobRun {
                graph_run_id(args.job_id)?;
            }
            graph_url(args.job_start_url.as_deref())?;
            validate_range(args.job_max_urls.unwrap_or(100), 1, 1000, "jobMaxUrls")?;
        }
        CliCommandId::KnowledgeSearch => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "knowledgeDir",
                    "manifestName",
                    "manifestSha256",
                    "knowledgeQuery",
                    "knowledgeMode",
                    "annName",
                    "annSha256",
                    "embeddingModel",
                    "embeddingPort",
                ],
            )?;
            knowledge_manifest(args)?;
            collection_id(args.manifest_sha256.as_deref())?;
            let query = required_arg(args.knowledge_query.as_deref(), "knowledgeQuery")?;
            if query.chars().count() > 400 || query.chars().any(|c| c.is_control()) {
                return reject("invalid knowledge query");
            }
            if args.ann_name.is_some() || args.ann_sha256.is_some() {
                if args.knowledge_mode.as_deref() != Some("ann") {
                    return reject("persistent index requires ANN");
                }
                knowledge_ann_path(args, false)?;
                collection_id(args.ann_sha256.as_deref())?;
            }
            match args.knowledge_mode.as_deref() {
                Some("lexical")
                    if args.embedding_model.is_none() && args.embedding_port.is_none() => {}
                Some("cosine" | "hybrid" | "ann") => {
                    let model = required_arg(args.embedding_model.as_deref(), "embeddingModel")?;
                    if model.len() > 128
                        || !model
                            .as_bytes()
                            .first()
                            .is_some_and(|b| b.is_ascii_alphanumeric())
                        || !model
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
                    {
                        return reject("invalid embedding model alias");
                    }
                    validate_range(
                        args.embedding_port.unwrap_or(1234),
                        1,
                        65535,
                        "embedding port",
                    )?;
                }
                _ => return reject("invalid knowledge mode or embedding arguments"),
            }
        }
        CliCommandId::KnowledgeAnnPreview | CliCommandId::KnowledgeAnnCreate => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "knowledgeDir",
                    "manifestName",
                    "manifestSha256",
                    "annName",
                    "annSha256",
                    "embeddingModel",
                ],
            )?;
            knowledge_manifest(args)?;
            collection_id(args.manifest_sha256.as_deref())?;
            knowledge_ann_path(args, true)?;
            let model = required_arg(args.embedding_model.as_deref(), "embeddingModel")?;
            if model.len() > 128
                || !model
                    .as_bytes()
                    .first()
                    .is_some_and(|b| b.is_ascii_alphanumeric())
                || !model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
            {
                return reject("invalid embedding model alias");
            }
            if command == CliCommandId::KnowledgeAnnCreate {
                collection_id(args.ann_sha256.as_deref())?;
            } else if args.ann_sha256.is_some() {
                return reject("preview accepts no artifact digest");
            }
        }
        CliCommandId::AgentConsilium => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "previousRun",
                    "currentRun",
                    "url",
                    "graphDepth",
                    "plannerModel",
                    "reviewerModel",
                    "plannerProvider",
                    "reviewerProvider",
                    "requireTopTier",
                    "plannerPort",
                    "reviewerPort",
                    "expectedGraphSha256",
                    "expectedCatalogueSha256",
                ],
            )?;
            if graph_run_id(args.previous_run)? == graph_run_id(args.current_run)? {
                return reject("identical run IDs");
            }
            graph_url(args.url.as_deref())?;
            validate_range(args.graph_depth.unwrap_or(1), 0, 3, "graphDepth")?;
            let planner = review_provider(args.planner_provider.as_deref())?;
            let reviewer = review_provider(args.reviewer_provider.as_deref())?;
            if planner == reviewer
                && review_model(args.planner_model.as_deref())?
                    == review_model(args.reviewer_model.as_deref())?
            {
                return reject("identical review model identities");
            }
            if (planner != "local" && review_port(args.planner_port)? != 1234)
                || (reviewer != "local" && review_port(args.reviewer_port)? != 1234)
            {
                return reject("cloud review does not accept port overrides");
            }
            review_port(args.planner_port)?;
            review_port(args.reviewer_port)?;
            collection_id(args.expected_graph_sha256.as_deref())?;
            collection_id(args.expected_catalogue_sha256.as_deref())?;
        }
        CliCommandId::ExperimentDecisionPreview | CliCommandId::ExperimentDecisionRecord => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "experimentArchive",
                    "protocolSha256",
                    "experimentDecision",
                    "experimentReason",
                    "expectedResults",
                    "decisionSha256",
                ],
            )?;
            validate_directory_path(
                required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                "experiment archive",
            )?;
            collection_id(args.protocol_sha256.as_deref())?;
            let hashes = args
                .expected_results
                .as_deref()
                .ok_or_else(|| AppError::new("INVALID_ARGUMENT", "expectedResults is required"))?;
            if hashes.len() > 32 || hashes.windows(2).any(|p| p[0] >= p[1]) {
                return reject("invalid result inventory");
            }
            for hash in hashes {
                collection_id(Some(hash))?;
            }
            match (
                args.experiment_decision.as_deref(),
                args.experiment_reason.as_deref(),
            ) {
                (Some("completed"), Some("review_finished")) if !hashes.is_empty() => {}
                (
                    Some("cancelled"),
                    Some("intervention_cancelled" | "data_unavailable" | "protocol_error"),
                ) if hashes.is_empty() => {}
                _ => return reject("invalid terminal decision or reason"),
            }
            if command == CliCommandId::ExperimentDecisionRecord {
                collection_id(args.decision_sha256.as_deref())?;
            } else if args.decision_sha256.is_some() {
                return reject("preview accepts no decision digest");
            }
        }
        CliCommandId::ExperimentRegisterPreview
        | CliCommandId::ExperimentRegisterRecord
        | CliCommandId::ExperimentPower => {
            let mut allowed = vec!["experimentArchive", "protocolSha256", "protocolName"];
            if command == CliCommandId::ExperimentPower {
                allowed.extend(["assumedEffect", "pairSd", "targetPower", "designEffect"]);
                experiment_number(args.assumed_effect, -1_000_000., 1_000_000., "effect")?;
                experiment_number(args.pair_sd, 0.000001, 1_000_000., "SD")?;
                experiment_number(args.target_power, 0.5, 0.999, "power")?;
                experiment_number(args.design_effect, 1., 1000., "design effect")?;
            }
            reject_unexpected_args(command, args, &allowed)?;
            experiment_protocol_path(args)?;
            collection_id(args.protocol_sha256.as_deref())?;
        }
        CliCommandId::ExperimentEvaluationPreview | CliCommandId::ExperimentEvaluationArchive => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "experimentArchive",
                    "protocolSha256",
                    "experimentCollections",
                    "experimentConfounders",
                    "experimentResultSha256",
                ],
            )?;
            archived_experiment_protocol(args)?;
            let ids = args.experiment_collections.as_deref().unwrap_or_default();
            let confounders = args.experiment_confounders.as_deref().unwrap_or_default();
            if ids.len() != 3 || ids.iter().collect::<BTreeSet<_>>().len() != 3 {
                return reject("three distinct collection IDs required");
            }
            for id in ids {
                collection_id(Some(id))?;
            }
            if confounders.len() != 4
                || confounders
                    .iter()
                    .any(|v| !matches!(v.as_str(), "unknown" | "clear" | "present"))
            {
                return reject("four explicit confounder attestations required");
            }
            if command == CliCommandId::ExperimentEvaluationArchive {
                collection_id(args.experiment_result_sha256.as_deref())?;
            } else if args.experiment_result_sha256.is_some() {
                return reject("preview accepts no result digest");
            }
        }
        CliCommandId::ExperimentStatus => {
            reject_unexpected_args(command, args, &["experimentArchive", "protocolSha256"])?;
            validate_directory_path(
                required_arg(args.experiment_archive.as_deref(), "experimentArchive")?,
                "experiment archive",
            )?;
            collection_id(args.protocol_sha256.as_deref())?;
        }
        CliCommandId::EvidenceGraph | CliCommandId::ActionCatalogue => {
            reject_unexpected_args(
                command,
                args,
                &["previousRun", "currentRun", "url", "graphDepth"],
            )?;
            if graph_run_id(args.previous_run)? == graph_run_id(args.current_run)? {
                return reject("identical run IDs");
            }
            graph_url(args.url.as_deref())?;
            validate_range(args.graph_depth.unwrap_or(1), 0, 3, "graphDepth")?;
        }
        CliCommandId::RobustAnomalies => {
            reject_unexpected_args(
                command,
                args,
                &[
                    "previousCollection",
                    "currentCollection",
                    "anomalyTrend",
                    "anomalyAdaptive",
                ],
            )?;
            if args.anomaly_adaptive == Some(true) && args.anomaly_trend == Some(true) {
                return reject("mutually exclusive anomaly profiles");
            }
            if collection_id(args.previous_collection.as_deref())?
                == collection_id(args.current_collection.as_deref())?
            {
                return reject("identical collection IDs");
            }
        }
        CliCommandId::ContentDecay => {
            reject_unexpected_args(command, args, &["previousCollection", "currentCollection"])?;
            if collection_id(args.previous_collection.as_deref())?
                == collection_id(args.current_collection.as_deref())?
            {
                return reject("identical collection IDs");
            }
        }
        CliCommandId::GeoRegression | CliCommandId::GeoSchemaRegression => {
            reject_unexpected_args(command, args, &["baselineFile", "candidateFile"])?;
            validate_html_snapshot_path(required_arg(
                args.baseline_file.as_deref(),
                "baselineFile",
            )?)?;
            validate_html_snapshot_path(required_arg(
                args.candidate_file.as_deref(),
                "candidateFile",
            )?)?;
        }
        CliCommandId::GeoTopics => {
            reject_unexpected_args(command, args, &["file"])?;
            validate_topic_manifest_path(required_arg(args.file.as_deref(), "file")?)?;
        }
        CliCommandId::GeoPolicy => {
            reject_unexpected_args(command, args, &["url"])?;
            let url = validate_http_url(required_arg(args.url.as_deref(), "url")?, "site origin")?;
            let rest = url.split_once("://").map(|(_, rest)| rest).unwrap_or("");
            if url.contains('?')
                || url.contains('#')
                || url.contains('\\')
                || rest.trim_end_matches('/').contains('/')
                || rest.ends_with("//")
            {
                return reject("site must be an origin");
            }
        }
        CliCommandId::GeoContent => {
            reject_unexpected_args(command, args, &["url"])?;
            let url = validate_http_url(required_arg(args.url.as_deref(), "url")?, "page URL")?;
            if url.contains('#') || url.contains('\\') {
                return reject("URL fragment/backslash");
            }
        }
        CliCommandId::Stats => {
            if args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.provider.is_some()
                || args.out.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("base/head/start/maxUrls/provider/out/init/schedule");
            }
            validate_range(args.days.unwrap_or(DEFAULT_DAYS), 1, 365, "days")?;
            validate_range(args.lag_days.unwrap_or(DEFAULT_LAG_DAYS), 0, 30, "lagDays")?;
        }
        CliCommandId::ReportWeekly => {
            if args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.provider.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("base/head/start/maxUrls/provider/init/schedule");
            }
            validate_range(args.days.unwrap_or(DEFAULT_DAYS), 1, 365, "days")?;
            validate_range(args.lag_days.unwrap_or(DEFAULT_LAG_DAYS), 0, 30, "lagDays")?;
            if let Some(out) = args.out.as_deref() {
                validate_absolute_path(out, "report output")?;
            }
        }
        CliCommandId::ReportDiff => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.provider.is_some()
                || args.out.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("days/lagDays/start/maxUrls/provider/out/init/schedule");
            }
            if let Some(base) = args.base.as_deref() {
                validate_period(base, "base")?;
            }
            if let Some(head) = args.head.as_deref() {
                validate_period(head, "head")?;
            }
        }
        CliCommandId::Crawl => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.provider.is_some()
                || args.out.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("days/lagDays/base/head/provider/out/init/schedule");
            }
            if let Some(start) = args.start.as_deref() {
                validate_url(start)?;
            }
            if let Some(max_urls) = args.max_urls {
                validate_range(max_urls, 1, 10_000, "maxUrls")?;
            }
        }
        CliCommandId::Version
        | CliCommandId::ConfigShow
        | CliCommandId::Doctor
        | CliCommandId::Properties
        | CliCommandId::AuthStatus => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("all arguments");
            }
        }
        CliCommandId::AuthSet | CliCommandId::AuthLogout => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("days/lagDays/base/head/start/maxUrls/out/init/schedule");
            }
            if args.provider.is_none() {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "provider is required for auth commands",
                ));
            }
        }
        CliCommandId::AuthLogin => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.has_init_or_schedule_args()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than provider/noBrowser/port/code/urlOnly");
            }
            let provider = normalize_oauth_login_provider(args.provider.as_deref().unwrap_or(""))?;
            if let Some(port) = args.port {
                validate_range(port, 0, 65535, "port")?;
                // The loopback callback is a Google-only feature; Yandex uses a
                // verification code, so a port would be silently ignored.
                if provider != "gsc" {
                    return Err(AppError::new(
                        "INVALID_ARGUMENT",
                        "port is only accepted for the Google Search Console flow",
                    ));
                }
            }
            let url_only = args.url_only == Some(true);
            if url_only && provider == "gsc" {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "urlOnly is only accepted for yandex and metrika",
                ));
            }
            if let Some(code) = args.code.as_deref() {
                if url_only {
                    return Err(AppError::new(
                        "INVALID_ARGUMENT",
                        "code cannot be combined with urlOnly",
                    ));
                }
                validate_oauth_code(code)?;
            }
        }
        CliCommandId::Init => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than property/configPath/dataDir");
            }
            let property = args.property.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "property is required for init")
            })?;
            validate_property(property)?;
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "configPath is required for init")
            })?;
            validate_init_config_path(config)?;
            let data_dir = args
                .data_dir
                .as_deref()
                .ok_or_else(|| AppError::new("INVALID_ARGUMENT", "dataDir is required for init"))?;
            validate_init_data_dir(data_dir)?;
        }
        CliCommandId::SchedulePrint => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.has_log_or_task_args()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject(
                    "days/lagDays/base/head/start/maxUrls/out/provider/property/dataDir",
                );
            }
            let cron = args.cron.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "cron is required for schedule_print")
            })?;
            normalize_cron(cron)?;
            let target = args.target.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "target is required for schedule_print")
            })?;
            normalize_schedule_target(target)?;
            if let Some(config) = args.config_path.as_deref() {
                validate_config_path(config)?;
            }
        }
        CliCommandId::LogsAnalyze => {
            if args.has_report_args()
                || args.has_init_or_schedule_args()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than file/bot");
            }
            let file = args.file.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "file is required for logs_analyze")
            })?;
            validate_log_file_path(file, "log file")?;
            normalize_log_bot(args.bot.as_deref())?;
        }
        CliCommandId::TasksList => {
            if args.has_report_args()
                || args.has_schedule_args()
                || args.file.is_some()
                || args.bot.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than property/kind/state/limit");
            }
            if let Some(property) = args.property.as_deref() {
                validate_task_property(property)?;
            }
            if let Some(kind) = args.kind.as_deref() {
                validate_task_kind(kind)?;
            }
            if let Some(state) = args.state.as_deref() {
                normalize_task_state(state)?;
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_TASKS_LIMIT, "limit")?;
            }
        }
        CliCommandId::TasksAdd => {
            if args.has_report_args()
                || args.has_schedule_args()
                || args.file.is_some()
                || args.bot.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than kind/url/rule/property/payload");
            }
            let kind = args.kind.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "kind is required for tasks_add")
            })?;
            validate_task_kind(kind)?;
            let url = args.url.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "url is required for tasks_add")
            })?;
            validate_task_url(url)?;
            let rule = args.rule.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "rule is required for tasks_add")
            })?;
            validate_task_rule(rule)?;
            if let Some(property) = args.property.as_deref() {
                validate_task_property(property)?;
            }
            if let Some(payload) = args.payload.as_ref() {
                encode_task_payload(payload)?;
            }
        }
        CliCommandId::TasksUpdate => {
            if args.has_report_args()
                || args.has_init_or_schedule_args()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.force.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than id/state");
            }
            if args
                .id
                .as_deref()
                .and_then(|raw| raw.trim().parse::<i64>().ok())
                .is_none_or(|value| value <= 0)
            {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "id must be a positive integer",
                ));
            }
            let state = args.state.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "state is required for tasks_update")
            })?;
            normalize_task_state(state)?;
        }
        CliCommandId::BackupCreate => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.provider.is_some()
                || args.has_init_or_schedule_args()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than out/force");
            }
            let out = args.out.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "out is required for backup_create")
            })?;
            let path = validate_absolute_path(out, "backup output")?;
            if !path.is_dir() {
                return Err(AppError::new(
                    "INVALID_PATH",
                    format!("backup output is not a directory: {}", path.display()),
                ));
            }
        }
        CliCommandId::BackupRestore => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than file/configPath/allowWrite/confirm");
            }
            let file = args.file.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "file is required for backup_restore")
            })?;
            validate_backup_archive_path(file)?;
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "configPath is required for backup_restore",
                )
            })?;
            validate_config_path(config)?;
            // The plan is the only phase without a token; a token without the
            // explicit opt-in would ask the engine to apply without consent.
            if args.confirm.is_some() && args.allow_write != Some(true) {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "confirm requires allowWrite=true",
                ));
            }
            if let Some(token) = args.confirm.as_deref() {
                validate_confirm_token(token)?;
            }
        }
        CliCommandId::PortfolioList => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.config_path.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.has_restore_args()
                || args.has_indexing_args()
            {
                return reject("an argument other than root/limit");
            }
            let root = args.root.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "root is required for portfolio_list")
            })?;
            validate_directory_path(root, "portfolio root")?;
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_PORTFOLIO_LIMIT, "limit")?;
            }
        }
        CliCommandId::ScheduleInstall => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.confirm.is_some()
                || args.has_indexing_args()
                || args.root.is_some()
            {
                return reject("an argument other than kind/cron/configPath/allowWrite");
            }
            let kind = args.kind.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "kind is required for schedule_install")
            })?;
            normalize_schedule_kind(kind)?;
            if let Some(cron) = args.cron.as_deref() {
                normalize_cron(cron)?;
            }
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "configPath is required for schedule_install",
                )
            })?;
            validate_config_path(config)?;
            // The engine plans by default. A host write happens only when the
            // user confirmed the dialog and the webview set this opt-in.
            if args.allow_write != Some(true) {
                return Err(AppError::new(
                    "CONFIRM_REQUIRED",
                    "schedule_install writes a host job; pass allowWrite=true only after the user confirms",
                )
                .with_details(serde_json::json!({
                    "command": "schedule_install",
                    "requires": "allowWrite",
                })));
            }
        }
        CliCommandId::SitemapSubmit => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.sitemap_url.is_some()
                || args.root.is_some()
            {
                return reject("an argument other than provider/url/configPath/allowWrite/confirm");
            }
            let provider = args.provider.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "provider is required for sitemap_submit",
                )
            })?;
            normalize_indexing_provider(provider)?;
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "configPath is required for sitemap_submit",
                )
            })?;
            validate_config_path(config)?;
            if let Some(url) = args.url.as_deref() {
                validate_http_url(url, "sitemap URL")?;
            }
            validate_indexing_write(command, args)?;
        }
        CliCommandId::IndexNowSubmit => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.root.is_some()
            {
                return reject("an argument other than sitemapUrl/configPath/allowWrite/confirm");
            }
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    "configPath is required for indexnow_submit",
                )
            })?;
            validate_config_path(config)?;
            if let Some(url) = args.sitemap_url.as_deref() {
                validate_http_url(url, "sitemap URL")?;
            }
            validate_indexing_write(command, args)?;
        }
        CliCommandId::BingSubmit => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.root.is_some()
            {
                return reject(
                    "an argument other than urls/fromSitemap/sitemapUrl/provider/configPath/allowWrite/confirm",
                );
            }
            if let Some(provider) = args.provider.as_deref() {
                normalize_indexing_provider(provider)?;
            }
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new("INVALID_ARGUMENT", "configPath is required for bing_submit")
            })?;
            validate_config_path(config)?;
            let urls = args.urls.as_deref().unwrap_or_default();
            if urls.len() > MAX_BING_SUBMIT_URLS {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    format!(
                        "bing_submit accepts at most {MAX_BING_SUBMIT_URLS} URLs, got {}",
                        urls.len()
                    ),
                ));
            }
            for url in urls {
                validate_http_url(url, "submit URL")?;
            }
            if args.from_sitemap != Some(true) && args.sitemap_url.is_some() {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "sitemapUrl requires fromSitemap=true for bing_submit",
                ));
            }
            if let Some(url) = args.sitemap_url.as_deref() {
                validate_http_url(url, "sitemap URL")?;
            }
            if urls.is_empty() && args.from_sitemap != Some(true) {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "bing_submit requires at least one url or fromSitemap=true",
                ));
            }
            validate_indexing_write(command, args)?;
        }
        CliCommandId::BingSitemaps | CliCommandId::BingIssues | CliCommandId::BingQuota => {
            if args.days.is_some()
                || args.lag_days.is_some()
                || args.base.is_some()
                || args.head.is_some()
                || args.start.is_some()
                || args.max_urls.is_some()
                || args.out.is_some()
                || args.provider.is_some()
                || args.property.is_some()
                || args.data_dir.is_some()
                || args.cron.is_some()
                || args.target.is_some()
                || args.file.is_some()
                || args.bot.is_some()
                || args.kind.is_some()
                || args.state.is_some()
                || args.limit.is_some()
                || args.url.is_some()
                || args.rule.is_some()
                || args.payload.is_some()
                || args.id.is_some()
                || args.force.is_some()
                || args.sitemap_url.is_some()
                || args.allow_write.is_some()
                || args.confirm.is_some()
                || args.root.is_some()
            {
                return reject("an argument other than configPath");
            }
            let config = args.config_path.as_deref().ok_or_else(|| {
                AppError::new(
                    "INVALID_ARGUMENT",
                    format!("configPath is required for {}", command.id()),
                )
            })?;
            validate_config_path(config)?;
        }
        CliCommandId::IndexingStatus => {
            reject_unexpected_args(command, args, &["provider", "limit", "live"])?;
            if let Some(provider) = args.provider.as_deref() {
                normalize_indexing_status_provider(provider)?;
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_INDEXING_ROWS, "limit")?;
            }
        }
        CliCommandId::IndexingHistory => {
            reject_unexpected_args(command, args, &["limit"])?;
            if let Some(limit) = args.limit {
                validate_range(limit, 1, MAX_INDEXING_ROWS, "limit")?;
            }
        }
        CliCommandId::IndexingWriteAttempts | CliCommandId::ReportDeliveryAttempts => {
            if command == CliCommandId::IndexingWriteAttempts {
                reject_unexpected_args(command, args, &["id", "limit", "offset"])?;
                if let Some(id) = args.id.as_deref() {
                    if id.is_empty()
                        || !id.bytes().all(|b| b.is_ascii_digit())
                        || id.parse::<i64>().ok().is_none_or(|n| n < 1)
                    {
                        return reject("invalid attempt id");
                    }
                }
            } else {
                reject_unexpected_args(command, args, &["limit", "offset"])?;
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, 500, "limit")?;
            }
            if let Some(offset) = args.offset {
                validate_range(offset, 0, 1_000_000, "offset")?;
            }
        }
        CliCommandId::ScheduleStatus => {
            reject_unexpected_args(command, args, &["kind", "target"])?;
            let kind = required_arg(args.kind.as_deref(), "kind")?;
            normalize_schedule_status_kind(kind)?;
            if let Some(target) = args.target.as_deref() {
                normalize_schedule_target(target)?;
            }
        }
        // Every diagnostics command returned through `validate_diagnostics_args`
        // above; listing them here keeps this match exhaustive without a
        // catch-all that would hide a future variant.
        CliCommandId::GscInspect
        | CliCommandId::GscSitemaps
        | CliCommandId::YandexIndexing
        | CliCommandId::YandexSitemaps
        | CliCommandId::YandexQueue
        | CliCommandId::BingPages
        | CliCommandId::BingTraffic
        | CliCommandId::BingCrawl
        | CliCommandId::BingUrlinfo
        | CliCommandId::BingJoins
        | CliCommandId::MetrikaPages
        | CliCommandId::MetrikaGoals
        | CliCommandId::MetrikaDevices
        | CliCommandId::MetrikaCountries
        | CliCommandId::MetrikaEngagement
        | CliCommandId::MetrikaBytime
        | CliCommandId::CwvAudits
        | CliCommandId::CwvHistory => {
            unreachable!("diagnostics are validated before the command match")
        }
    }
    Ok(())
}

/// Read-only platform diagnostics. Each command has a short allow-list, and a
/// field that belongs to another command is rejected instead of being ignored.
/// No write flag, confirm token or arbitrary provider option is accepted.
fn validate_diagnostics_args(command: CliCommandId, args: &CliArgs) -> AppResult<()> {
    match command {
        CliCommandId::GscInspect => {
            reject_unexpected_args(command, args, &["url", "language"])?;
            validate_http_url(required_arg(args.url.as_deref(), "url")?, "url")?;
            if let Some(language) = args.language.as_deref() {
                normalize_language(language)?;
            }
        }
        CliCommandId::GscSitemaps => {
            reject_unexpected_args(command, args, &["sitemapIndex"])?;
            if let Some(index) = args.sitemap_index.as_deref() {
                validate_http_url(index, "sitemap index")?;
            }
        }
        CliCommandId::YandexIndexing => {
            reject_unexpected_args(command, args, &["dateFrom", "dateTo"])?;
            validate_date_window(args)?;
        }
        CliCommandId::YandexSitemaps => {
            reject_unexpected_args(command, args, &["id", "parentId", "limit"])?;
            if let Some(id) = args.id.as_deref() {
                normalize_provider_id(id, "id")?;
            }
            if let Some(parent) = args.parent_id.as_deref() {
                normalize_provider_id(parent, "parentId")?;
            }
            if args.id.is_some() && args.parent_id.is_some() {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "id and parentId cannot be combined",
                ));
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, 500, "limit")?;
            }
        }
        CliCommandId::YandexQueue => {
            reject_unexpected_args(
                command,
                args,
                &["id", "limit", "offset", "dateFrom", "dateTo"],
            )?;
            if let Some(id) = args.id.as_deref() {
                normalize_provider_id(id, "id")?;
                if args.limit.is_some()
                    || args.offset.is_some()
                    || args.date_from.is_some()
                    || args.date_to.is_some()
                {
                    return Err(AppError::new(
                        "INVALID_ARGUMENT",
                        "a single recrawl task (id) cannot be combined with limit/offset/date window",
                    ));
                }
            }
            if let Some(limit) = args.limit {
                validate_range(limit, 1, 500, "limit")?;
            }
            if let Some(offset) = args.offset {
                validate_range(offset, 0, 1_000_000, "offset")?;
            }
            validate_date_window(args)?;
        }
        CliCommandId::BingPages | CliCommandId::BingTraffic | CliCommandId::BingCrawl => {
            reject_unexpected_args(command, args, &[])?;
        }
        CliCommandId::BingUrlinfo => {
            reject_unexpected_args(command, args, &["url"])?;
            validate_bing_target(required_arg(args.url.as_deref(), "url")?, "url")?;
        }
        CliCommandId::BingJoins => {
            reject_unexpected_args(command, args, &["query", "page"])?;
            if args.query.is_none() && args.page.is_none() {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "bing_joins requires query and/or page",
                ));
            }
            if let Some(query) = args.query.as_deref() {
                normalize_query_text(query)?;
            }
            if let Some(page) = args.page.as_deref() {
                validate_bing_target(page, "page")?;
            }
        }
        CliCommandId::MetrikaPages
        | CliCommandId::MetrikaGoals
        | CliCommandId::MetrikaDevices
        | CliCommandId::MetrikaCountries => {
            reject_unexpected_args(command, args, &["days", "lagDays", "limit"])?;
            validate_days_window(args)?;
            if let Some(limit) = args.limit {
                validate_range(limit, 1, 500, "limit")?;
            }
        }
        CliCommandId::MetrikaEngagement => {
            reject_unexpected_args(command, args, &["days", "lagDays"])?;
            validate_days_window(args)?;
        }
        CliCommandId::MetrikaBytime => {
            reject_unexpected_args(command, args, &["days", "lagDays", "group"])?;
            validate_days_window(args)?;
            if let Some(group) = args.group.as_deref() {
                normalize_metrika_group(group)?;
            }
        }
        CliCommandId::CwvAudits => {
            reject_unexpected_args(command, args, &["url", "strategy", "category"])?;
            validate_http_url(required_arg(args.url.as_deref(), "url")?, "url")?;
            if let Some(strategy) = args.strategy.as_deref() {
                normalize_cwv_strategy(strategy)?;
            }
            normalize_cwv_categories(args.category.as_deref())?;
        }
        CliCommandId::CwvHistory => {
            reject_unexpected_args(command, args, &["url", "origin", "device", "weeks"])?;
            if args.url.is_some() == args.origin.is_some() {
                return Err(AppError::new(
                    "INVALID_ARGUMENT",
                    "cwv_history takes either url or origin, not both and not neither",
                ));
            }
            if let Some(url) = args.url.as_deref() {
                validate_http_url(url, "url")?;
            }
            if let Some(origin) = args.origin.as_deref() {
                validate_http_url(origin, "origin")?;
            }
            if let Some(device) = args.device.as_deref() {
                normalize_cwv_device(device)?;
            }
            if let Some(weeks) = args.weeks {
                validate_range(weeks, 1, 40, "weeks")?;
            }
        }
        _ => unreachable!("only diagnostics commands reach this validator"),
    }
    Ok(())
}

fn validate_days_window(args: &CliArgs) -> AppResult<()> {
    validate_range(args.days.unwrap_or(DEFAULT_DAYS), 1, 3660, "days")?;
    validate_range(args.lag_days.unwrap_or(DEFAULT_LAG_DAYS), 0, 30, "lagDays")
}

fn validate_date_window(args: &CliArgs) -> AppResult<()> {
    let from = args
        .date_from
        .as_deref()
        .map(|value| normalize_iso_date(value, "dateFrom"))
        .transpose()?;
    let to = args
        .date_to
        .as_deref()
        .map(|value| normalize_iso_date(value, "dateTo"))
        .transpose()?;
    if let (Some(from), Some(to)) = (from, to) {
        if from > to {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                format!("dateFrom {from} is after dateTo {to}"),
            ));
        }
    }
    Ok(())
}

/// The indexing commands have exactly two shapes: a plan with the explicit
/// write opt-in but no token, or an apply with both. The engine requires the
/// opt-in even to mint a plan token, so a call without it never reaches the
/// engine. A half-gated apply is refused for the same reason.
fn validate_indexing_write(command: CliCommandId, args: &CliArgs) -> AppResult<()> {
    match (args.allow_write, args.confirm.as_deref()) {
        (Some(true), None) => Ok(()),
        (Some(true), Some(token)) => {
            validate_confirm_token(token)?;
            Ok(())
        }
        (Some(false) | None, None) => Err(AppError::new(
            "INVALID_ARGUMENT",
            format!(
                "allowWrite=true is required for {}; the engine mints the plan token only for an explicit opt-in",
                command.id()
            ),
        )
        .with_details(serde_json::json!({
            "command": command.id(),
            "requires": "allowWrite",
        }))),
        (_, Some(_)) => Err(AppError::new(
            "INVALID_ARGUMENT",
            "confirm requires allowWrite=true",
        )),
    }
}

fn validate_range(value: u32, min: u32, max: u32, label: &str) -> AppResult<()> {
    if value < min || value > max {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must be between {min} and {max}, got {value}"),
        ));
    }
    Ok(())
}

fn validate_period<'a>(value: &'a str, label: &str) -> AppResult<&'a str> {
    let (start, end) = value.split_once("..").ok_or_else(|| {
        AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must be START..END, got {value:?}"),
        )
    })?;
    if !is_iso_date(start) || !is_iso_date(end) || start > end {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must be a valid YYYY-MM-DD..YYYY-MM-DD range, got {value:?}"),
        ));
    }
    Ok(value)
}

fn is_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let parse = |slice: &str| slice.parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (
        parse(&value[0..4]),
        parse(&value[5..7]),
        parse(&value[8..10]),
    ) else {
        return false;
    };
    if year < 1970 || !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn review_model(value: Option<&str>) -> AppResult<&str> {
    let model = required_arg(value, "review model")?;
    if model.len() > 128
        || !model
            .as_bytes()
            .first()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        || !model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "invalid review model alias",
        ));
    }
    Ok(model)
}

fn review_port(value: Option<u32>) -> AppResult<u32> {
    let port = value
        .ok_or_else(|| AppError::new("INVALID_ARGUMENT", "explicit local review port required"))?;
    validate_range(port, 1, 65535, "review port")?;
    Ok(port)
}

fn graph_run_id(value: Option<u64>) -> AppResult<u64> {
    value
        .filter(|v| (1..=9_007_199_254_740_991).contains(v))
        .ok_or_else(|| AppError::new("INVALID_ARGUMENT", "expected positive safe integer run ID"))
}

fn graph_url(value: Option<&str>) -> AppResult<&str> {
    let raw = required_arg(value, "url")?;
    if raw != raw.trim() || raw.contains('#') || raw.contains('\\') {
        return Err(AppError::new("INVALID_ARGUMENT", "ambiguous graph URL"));
    }
    validate_http_url(raw, "graph URL")
}

fn validate_url(value: &str) -> AppResult<&str> {
    validate_http_url(value, "start URL")
}

fn validate_http_url<'a>(value: &'a str, label: &str) -> AppResult<&'a str> {
    let trimmed = value.trim();
    if trimmed.len() > MAX_TASK_URL_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} is longer than {MAX_TASK_URL_LEN} characters"),
        ));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} must not contain whitespace or control characters"),
        ));
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| {
            AppError::new(
                "INVALID_ARGUMENT",
                format!("{label} must use http or https, got {trimmed:?}"),
            )
        })?;
    let authority = rest.split('/').next().unwrap_or("");
    if authority.is_empty()
        || authority.starts_with(':')
        || authority.contains('@')
        || authority.contains('?')
        || authority.contains('#')
        || authority.contains('\\')
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("{label} has an invalid host: {trimmed:?}"),
        ));
    }
    Ok(trimmed)
}

fn normalize_log_bot(raw: Option<&str>) -> AppResult<Option<String>> {
    let Some(raw) = raw else {
        return Ok(None);
    };
    let value = raw.trim().to_ascii_lowercase();
    if value.is_empty() {
        return Ok(None);
    }
    if LOG_BOTS.contains(&value.as_str()) {
        Ok(Some(value))
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("bot {raw:?} is not supported for logs_analyze"),
        )
        .with_details(serde_json::json!({ "allowed": LOG_BOTS })))
    }
}

fn normalize_task_state(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if TASK_STATES.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("state {raw:?} is not a task lifecycle state"),
        )
        .with_details(serde_json::json!({ "allowed": TASK_STATES })))
    }
}

fn validate_task_kind(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "kind is empty"));
    }
    if value.len() > MAX_TASK_KIND_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("kind is longer than {MAX_TASK_KIND_LEN} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "kind must not contain control characters",
        ));
    }
    Ok(value.to_string())
}

fn validate_task_rule(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "rule is empty"));
    }
    if value.len() > MAX_TASK_RULE_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("rule is longer than {MAX_TASK_RULE_LEN} characters"),
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "rule must not contain control characters",
        ));
    }
    Ok(value.to_string())
}

/// `tasks add --url` accepts an absolute http(s) URL or a site-relative path,
/// which is how crawl findings are recorded.
fn validate_task_url(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "url is empty"));
    }
    if trimmed.len() > MAX_TASK_URL_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("url is longer than {MAX_TASK_URL_LEN} characters"),
        ));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "url must not contain whitespace or control characters",
        ));
    }
    if trimmed.starts_with('/') && !trimmed.starts_with("//") {
        return Ok(trimmed.to_string());
    }
    validate_http_url(trimmed, "task URL").map(str::to_string)
}

fn validate_task_property(raw: &str) -> AppResult<String> {
    let value = raw.trim();
    if value.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "property is empty"));
    }
    if value.len() > MAX_TASK_PROPERTY_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("property is longer than {MAX_TASK_PROPERTY_LEN} characters"),
        ));
    }
    if value
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "property must not contain whitespace or control characters",
        ));
    }
    Ok(value.to_string())
}

/// The engine parses `--payload` as a JSON object and rejects credential-shaped
/// keys itself. The shell bounds the encoded size so a runaway webview cannot
/// push an arbitrarily large argv.
fn encode_task_payload(value: &Value) -> AppResult<String> {
    if !value.is_object() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "payload must be a JSON object",
        ));
    }
    let encoded = serde_json::to_string(value).map_err(|err| {
        AppError::new(
            "INVALID_ARGUMENT",
            format!("payload cannot be encoded as JSON: {err}"),
        )
    })?;
    if encoded.len() > MAX_TASK_PAYLOAD_BYTES {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("payload is larger than {MAX_TASK_PAYLOAD_BYTES} bytes"),
        )
        .with_details(serde_json::json!({ "maxBytes": MAX_TASK_PAYLOAD_BYTES })));
    }
    Ok(encoded)
}

/// Five-field cron expressions are the only shape all three scheduler targets
/// understand. The shell checks length and charset (no shell metacharacters, no
/// newlines); semantic ranges stay with the engine, which reports them with its
/// typed envelope.
const MAX_CRON_LEN: usize = 128;
const SCHEDULE_TARGETS: &[&str] = &["cron", "systemd", "windows"];

fn normalize_cron(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "cron is empty"));
    }
    if trimmed.len() > MAX_CRON_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("cron is longer than {MAX_CRON_LEN} characters"),
        ));
    }
    if trimmed
        .chars()
        .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '\t' | '*' | ',' | '-' | '/')))
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "cron may only contain letters, digits, spaces and * , - /",
        ));
    }
    let fields: Vec<&str> = trimmed.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("cron must have 5 fields, got {}", fields.len()),
        ));
    }
    Ok(fields.join(" "))
}

fn normalize_schedule_target(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if SCHEDULE_TARGETS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("schedule target {raw:?} is not supported"),
        )
        .with_details(serde_json::json!({ "allowed": SCHEDULE_TARGETS })))
    }
}

/// `schedule install` supports exactly the two report kinds the engine ships.
const SCHEDULE_KINDS: &[&str] = &["weekly", "daily"];

fn normalize_schedule_kind(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if SCHEDULE_KINDS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("schedule kind {raw:?} is not supported"),
        )
        .with_details(serde_json::json!({ "allowed": SCHEDULE_KINDS })))
    }
}

/// `schedule status` also reports the read-only indexing job. It is absent
/// from [`SCHEDULE_KINDS`] on purpose: the desktop has no install path for it.
const SCHEDULE_STATUS_KINDS: &[&str] = &["weekly", "daily", "indexing"];

fn normalize_schedule_status_kind(raw: &str) -> AppResult<String> {
    let value = raw.trim().to_ascii_lowercase();
    if SCHEDULE_STATUS_KINDS.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("schedule kind {raw:?} is not supported for status"),
        )
        .with_details(serde_json::json!({ "allowed": SCHEDULE_STATUS_KINDS })))
    }
}

/// The engine mints `<expiry>:<hmac>`; the shell only checks that the value is
/// a bounded token and cannot smuggle whitespace, control characters or an
/// option prefix into argv.
fn validate_confirm_token(raw: &str) -> AppResult<String> {
    if raw.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "confirm token is empty"));
    }
    if raw.len() > MAX_CONFIRM_TOKEN_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("confirm token is longer than {MAX_CONFIRM_TOKEN_LEN} characters"),
        ));
    }
    if raw.starts_with('-') {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "confirm token must not start with '-'",
        ));
    }
    if !raw
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ':' | '.' | '_' | '-'))
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "confirm token contains characters outside [A-Za-z0-9:._-]",
        ));
    }
    Ok(raw.to_string())
}

/// The `init` property is a site URL, a `sc-domain:` GSC property, or a bare
/// host. It is normalized to the form the engine writes into `seo.toml`.
fn validate_property(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "property is empty; pass a site URL or sc-domain: property",
        ));
    }
    if trimmed.len() > 2048 {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "property is longer than 2048 characters",
        ));
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_control() || ch.is_whitespace())
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "property must not contain whitespace or control characters",
        ));
    }
    if let Some(host) = trimmed.strip_prefix("sc-domain:") {
        let host = host.trim_end_matches('/');
        if !is_host_like(host) {
            return Err(AppError::new(
                "INVALID_ARGUMENT",
                format!("sc-domain property has an invalid host: {trimmed:?}"),
            ));
        }
        return Ok(format!("sc-domain:{}", host.to_ascii_lowercase()));
    }
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        validate_url(trimmed)?;
        return Ok(trimmed.to_string());
    }
    let host = trimmed.trim_end_matches('/');
    if !is_host_like(host) {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("property must be a URL or a host, got {trimmed:?}"),
        ));
    }
    Ok(format!("https://{}", host.to_ascii_lowercase()))
}

fn is_host_like(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with('.')
        && !host.starts_with('-')
        && !host.starts_with(':')
        && !host.ends_with('.')
        && !host.ends_with('-')
        && !host.ends_with(':')
        && host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':'))
}

fn build_command(
    location: &EngineLocation,
    config_path: Option<&Path>,
    argv: &[String],
    write_secret: &str,
) -> AppResult<Command> {
    if let Some(path) = config_path {
        if !path.is_absolute() {
            return Err(AppError::new(
                "INVALID_PATH",
                format!("--config must be absolute, got {}", path.display()),
            ));
        }
    }

    let mut command = Command::new(&location.path);
    command.args(argv);
    if let Some(path) = config_path {
        command.arg("--config").arg(path);
    }
    if let Some(parent) = config_path
        .and_then(Path::parent)
        .or_else(|| location.path.parent())
    {
        command.current_dir(parent);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    // A PyInstaller one-file bootloader starts the interpreter as its own
    // child. Giving the engine its own process group lets a timeout kill the
    // whole tree instead of leaving an interpreter that still locks the engine
    // executable (the class of bug that broke the 0.2.1 update).
    #[cfg(unix)]
    command.process_group(0);

    command.env_clear();
    for (key, value) in std::env::vars_os() {
        if is_inherited_env(&key.to_string_lossy()) {
            command.env(key, value);
        }
    }
    for key in cloud_review_keys(argv) {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    // The engine's write gate requires a non-empty secret even for a plan.
    // This per-session value is generated by the desktop and always overrides
    // an inherited `LV24_SEO_WRITE_SECRET`, so a token minted by an older
    // session cannot be replayed. It is never placed in argv or a log.
    if write_secret.is_empty() {
        return Err(AppError::new(
            "WRITE_SECRET",
            "the session write secret is empty",
        ));
    }
    command.env("LV24_SEO_WRITE_SECRET", write_secret);
    command
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("NO_COLOR", "1");

    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    Ok(command)
}

pub fn review_provider(value: Option<&str>) -> AppResult<&str> {
    match value.unwrap_or("local") {
        value @ ("local" | "openai" | "groq" | "mistral") => Ok(value),
        _ => Err(AppError::new("INVALID_ARGUMENT", "unknown review provider")),
    }
}

fn review_key(provider: &str) -> Option<&'static str> {
    match provider {
        "openai" => Some("LV24_SEO_OPENAI_API_KEY"),
        "groq" => Some("LV24_SEO_GROQ_API_KEY"),
        "mistral" => Some("LV24_SEO_MISTRAL_API_KEY"),
        _ => None,
    }
}

/// Only explicitly selected cloud review commands inherit their provider keys.
/// No secrets in argv; the native shell builds argv from an allow-list.
fn cloud_review_keys(argv: &[String]) -> BTreeSet<&'static str> {
    if argv.first().map(String::as_str) != Some("report")
        || argv.get(1).map(String::as_str) != Some("agent-review")
        || !argv.iter().any(|a| a == "--allow-cloud-review")
    {
        return BTreeSet::new();
    }
    argv.windows(2)
        .filter(|p| matches!(p[0].as_str(), "--planner-provider" | "--reviewer-provider"))
        .filter_map(|p| review_key(&p[1]))
        .collect()
}

fn is_inherited_env(key: &str) -> bool {
    const ALLOWED: &[&str] = &[
        "PATH",
        "SYSTEMROOT",
        "WINDIR",
        "TEMP",
        "TMP",
        "USERPROFILE",
        "HOME",
        "APPDATA",
        "LOCALAPPDATA",
        "USERNAME",
        "USER",
        "HOMEDRIVE",
        "HOMEPATH",
        "COMSPEC",
        "PATHEXT",
        "PROGRAMDATA",
        "PROGRAMFILES",
        "PROGRAMFILES(X86)",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "TZ",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "NO_PROXY",
        "ALL_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
        // Secret Service (keyring) needs the session bus and the XDG/TMP paths
        // on Linux. Without them `auth set` cannot reach the OS keychain.
        "DBUS_SESSION_BUS_ADDRESS",
        "XDG_RUNTIME_DIR",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_CACHE_HOME",
        "TMPDIR",
    ];
    let upper = key.to_ascii_uppercase();
    if ["openai", "groq", "mistral"]
        .iter()
        .filter_map(|p| review_key(p))
        .any(|k| upper == k)
    {
        return false;
    }
    ALLOWED.contains(&upper.as_str()) || upper.starts_with("LV24_SEO_")
}

/// Exact PIDs of engine sidecars spawned by this process and not reaped yet.
///
/// Only this registry may be killed before an update: matching by image name
/// (`taskkill /IM lv24*`, `pkill -f lv24`) would also hit another installed
/// copy, a portable build, or an unrelated process on the same machine.
#[derive(Default)]
struct ChildRegistry {
    pids: Mutex<BTreeSet<u32>>,
}

impl ChildRegistry {
    /// Track `pid` until the returned guard is dropped.
    fn track(&self, pid: u32) -> TrackedChild<'_> {
        self.lock().insert(pid);
        TrackedChild {
            registry: self,
            pid,
        }
    }

    fn tracked(&self) -> Vec<u32> {
        self.lock().iter().copied().collect()
    }

    fn untrack(&self, pid: u32) {
        self.lock().remove(&pid);
    }

    fn forget(&self, pids: &[u32]) {
        let mut tracked = self.lock();
        for pid in pids {
            tracked.remove(pid);
        }
    }

    fn lock(&self) -> MutexGuard<'_, BTreeSet<u32>> {
        // The lock only guards a set insert/remove, so poisoning carries no
        // partial state; recover instead of panicking the whole app.
        self.pids
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

static ENGINE_CHILDREN: LazyLock<ChildRegistry> = LazyLock::new(ChildRegistry::default);

/// Unregisters an engine PID when its run ends: normal completion, timeout,
/// stdin error, panic, or an explicit kill before an update.
struct TrackedChild<'a> {
    registry: &'a ChildRegistry,
    pid: u32,
}

impl Drop for TrackedChild<'_> {
    fn drop(&mut self) {
        self.registry.untrack(self.pid);
    }
}

fn track_engine_child(pid: u32) -> TrackedChild<'static> {
    ENGINE_CHILDREN.track(pid)
}

/// Exact PIDs of engine sidecars this app instance still tracks.
pub fn tracked_engine_pids() -> Vec<u32> {
    ENGINE_CHILDREN.tracked()
}

/// A webview-supplied run id is a short ASCII key. It identifies one run, never
/// a process, path or command, so it is safe to use as a registry key and in an
/// error detail.
const MAX_RUN_ID_LEN: usize = 64;

fn validate_run_id(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("INVALID_ARGUMENT", "run id is empty"));
    }
    if trimmed.len() > MAX_RUN_ID_LEN {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            format!("run id is longer than {MAX_RUN_ID_LEN} characters"),
        ));
    }
    if !trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    {
        return Err(AppError::new(
            "INVALID_ARGUMENT",
            "run id may only contain ASCII letters, digits, '-' and '_'",
        ));
    }
    Ok(trimmed.to_string())
}

/// One cancellable run. `pid` is the exact child this process spawned; it is
/// `None` between registration and spawn, and `finished` is the linearization
/// point after which a cancel is refused instead of racing the result.
#[derive(Default)]
struct RunEntry {
    pid: Option<u32>,
    cancelled: Arc<AtomicBool>,
    finished: bool,
}

enum CancelRequest {
    /// The run was active and this request won; `pid` is its exact child, if
    /// the spawn already happened.
    Accepted { pid: Option<u32> },
    /// Unknown id, already finished, or already cancelled. Nothing was killed.
    Refused,
}

/// Per-run registry: run id -> exact child PID and cancellation state.
///
/// The global [`ENGINE_CHILDREN`] registry answers "which sidecars must be
/// stopped before an update". This registry answers "which exact child belongs
/// to the run the user just cancelled". A cancel never matches by image name:
/// it signals one PID (and, on Unix, that PID's process group) that this
/// process spawned for this run.
#[derive(Default)]
struct RunRegistry {
    runs: Mutex<BTreeMap<String, RunEntry>>,
}

impl RunRegistry {
    /// Register `run_id` and return its guard. The guard removes the entry on
    /// every exit path, so a finished run can no longer be cancelled.
    fn begin<'a>(&'a self, run_id: &str) -> AppResult<RunGuard<'a>> {
        let run_id = validate_run_id(run_id)?;
        let cancelled = Arc::new(AtomicBool::new(false));
        let mut runs = self.lock();
        if runs.contains_key(&run_id) {
            return Err(AppError::new(
                "RUN_ALREADY_ACTIVE",
                format!("run {run_id:?} is already active"),
            )
            .with_details(serde_json::json!({ "runId": run_id })));
        }
        runs.insert(
            run_id.clone(),
            RunEntry {
                pid: None,
                cancelled: cancelled.clone(),
                finished: false,
            },
        );
        Ok(RunGuard {
            registry: self,
            run_id,
            cancelled,
        })
    }

    fn attach(&self, run_id: &str, pid: u32) {
        if let Some(entry) = self.lock().get_mut(run_id) {
            entry.pid = Some(pid);
        }
    }

    fn mark_finished(&self, run_id: &str) {
        if let Some(entry) = self.lock().get_mut(run_id) {
            entry.finished = true;
        }
    }

    fn request_cancel(&self, run_id: &str) -> CancelRequest {
        let mut runs = self.lock();
        let Some(entry) = runs.get_mut(run_id) else {
            return CancelRequest::Refused;
        };
        if entry.finished || entry.cancelled.load(Ordering::SeqCst) {
            return CancelRequest::Refused;
        }
        entry.cancelled.store(true, Ordering::SeqCst);
        CancelRequest::Accepted { pid: entry.pid }
    }

    fn finish(&self, run_id: &str) {
        self.lock().remove(run_id);
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, RunEntry>> {
        // The lock guards map lookups and flags, never a partial file write;
        // recover from a poisoned lock instead of panicking the app.
        self.runs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

static ACTIVE_RUNS: LazyLock<RunRegistry> = LazyLock::new(RunRegistry::default);

/// Unregisters a run when its call returns and exposes the cancellation flag to
/// the supervisor. Holding the guard is what makes a run cancellable.
struct RunGuard<'a> {
    registry: &'a RunRegistry,
    run_id: String,
    cancelled: Arc<AtomicBool>,
}

impl RunGuard<'_> {
    /// Record the exact PID. Returns `true` when a cancel arrived before the
    /// spawn completed; the caller must kill the new child and return
    /// `RUN_CANCELLED` without waiting for an envelope.
    fn attach(&self, pid: u32) -> bool {
        self.registry.attach(&self.run_id, pid);
        self.is_cancelled()
    }

    fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    /// The child result is decided from this point on. A later cancel reports
    /// `false` instead of claiming it stopped a run that already produced a
    /// result.
    fn mark_finished(&self) {
        self.registry.mark_finished(&self.run_id);
    }
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.registry.finish(&self.run_id);
    }
}

/// Cancel one active run by its stable id.
///
/// Returns `Ok(true)` only when this call won the race against an active run
/// and its exact child was signalled (or the cancel was remembered before the
/// spawn, so the new child is killed at attach). `Ok(false)` means the run
/// already finished, the id is unknown, or the PID no longer names the engine
/// sidecar, so the webview must not claim a cancellation.
pub async fn cancel_run(run_id: &str) -> AppResult<bool> {
    let run_id = validate_run_id(run_id)?;
    match ACTIVE_RUNS.request_cancel(&run_id) {
        CancelRequest::Refused => Ok(false),
        CancelRequest::Accepted { pid: None } => Ok(true),
        CancelRequest::Accepted { pid: Some(pid) } => Ok(cancel_engine_process(pid).await),
    }
}

/// Signal the exact child of a cancelled run and report whether it was killed.
///
/// The run registry only ever stores a PID from the `Child` this process
/// spawned, and the run guard keeps that child unreaped until the result is
/// decided. The extra check keeps a recycled or unrelated PID out of reach: the
/// PID must still be an engine image, or one of the exact children this process
/// currently tracks (a development engine may be a Python interpreter rather
/// than `lv24-seo`).
async fn cancel_engine_process(pid: u32) -> bool {
    if !process_alive(pid).await {
        return false;
    }
    if !is_engine_sidecar(pid).await && !tracked_engine_pids().contains(&pid) {
        log::warn!("cancelled run: PID {pid} is not a tracked engine child; not killing it");
        return false;
    }
    match terminate(pid).await {
        Ok(true) => {
            log::info!("cancelled engine sidecar {pid}");
            true
        }
        Ok(false) => {
            log::warn!("cancelled run: engine sidecar {pid} was already gone");
            false
        }
        Err(err) => {
            log::warn!("cancelled run: cannot kill engine sidecar {pid}: {err}");
            false
        }
    }
}

/// Kill every engine sidecar this app instance still tracks, wait until those
/// PIDs are gone, and report how many processes were terminated.
///
/// Called before the updater replaces files: a live sidecar keeps
/// `engine/lv24-seo/lv24-seo.exe` locked and the NSIS installer cannot replace
/// it. Only exact tracked PIDs are signalled; nothing is matched by name.
pub async fn stop_tracked_children(wait: Duration) -> AppResult<u32> {
    stop_children(&ENGINE_CHILDREN, wait).await
}

async fn stop_children(registry: &ChildRegistry, wait: Duration) -> AppResult<u32> {
    let pids = registry.tracked();
    if pids.is_empty() {
        return Ok(0);
    }

    let mut killed = 0u32;
    let mut failed = Vec::new();
    // PIDs that are gone, or that no longer name our engine. They are never
    // signalled and never wait for the stop deadline.
    let mut released = Vec::new();
    for pid in &pids {
        if !process_alive(*pid).await {
            released.push(*pid);
            continue;
        }
        // SEC-08: the PID may have been reused after a crash. Only an engine
        // image is ours; anything else is left untouched.
        if !is_engine_sidecar(*pid).await {
            log::warn!("tracked PID {pid} is no longer an engine sidecar; not killing it");
            released.push(*pid);
            continue;
        }
        match terminate(*pid).await {
            Ok(true) => killed += 1,
            // The sidecar exited on its own between the snapshot and the kill.
            Ok(false) => released.push(*pid),
            Err(err) => {
                log::warn!("cannot stop engine sidecar {pid}: {err}");
                failed.push(*pid);
            }
        }
    }
    if !failed.is_empty() {
        return Err(AppError::new(
            "ENGINE_STOP_FAILED",
            format!(
                "cannot stop engine sidecar process {}; the installer must not replace a locked engine",
                join_pids(&failed)
            ),
        )
        .with_details(serde_json::json!({ "pids": failed })));
    }

    let pending: Vec<u32> = pids
        .iter()
        .copied()
        .filter(|pid| !released.contains(pid))
        .collect();
    let deadline = Instant::now() + wait;
    loop {
        let mut alive = Vec::new();
        for pid in &pending {
            if process_alive(*pid).await {
                alive.push(*pid);
            }
        }
        if alive.is_empty() {
            break;
        }
        if Instant::now() >= deadline {
            return Err(AppError::new(
                "ENGINE_STOP_FAILED",
                format!(
                    "engine sidecar {} is still running; close it before installing",
                    join_pids(&alive)
                ),
            )
            .with_details(serde_json::json!({
                "pids": alive,
                "waitedMs": wait.as_millis() as u64,
            })));
        }
        tokio::time::sleep(ENGINE_STOP_POLL).await;
    }

    // The guards of finished runs may already have removed their PIDs; this
    // only clears entries whose child was killed here.
    registry.forget(&pids);
    if killed > 0 {
        log::info!("stopped {killed} engine sidecar process(es) before the update");
    }
    Ok(killed)
}

fn join_pids(pids: &[u32]) -> String {
    pids.iter()
        .map(u32::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Kill the whole tree of a child this process still owns.
///
/// The child handle is open while this runs, so the OS cannot have recycled the
/// PID: the kill can only reach our own sidecar (SEC-08). On Unix the engine is
/// its own process group leader, so a negative PID signals the bootloader and
/// the interpreter it started.
async fn kill_child_tree(child: &mut tokio::process::Child) {
    if let Some(pid) = child.id() {
        if let Err(err) = terminate_tree(pid).await {
            log::warn!("cannot kill the engine process tree {pid}: {err}");
        }
    }
    // `start_kill` is a no-op when the tree is already gone; `wait` reaps the
    // direct child so no zombie is left behind.
    let _ = child.start_kill();
    let _ = child.wait().await;
}

#[cfg(windows)]
async fn terminate_tree(pid: u32) -> std::io::Result<()> {
    Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;
    Ok(())
}

#[cfg(unix)]
async fn terminate_tree(pid: u32) -> std::io::Result<()> {
    // Exact PID first (the only signal whose delivery is guaranteed), then the
    // process group so the interpreter the bootloader started dies too.
    signal_pid(pid).await?;
    let _ = signal_group(pid).await;
    Ok(())
}

#[cfg(all(not(windows), not(unix)))]
async fn terminate_tree(_pid: u32) -> std::io::Result<()> {
    Ok(())
}

/// The image name of a live process. Used to confirm that a tracked PID still
/// belongs to our engine before it is signalled: after a crash the PID can be
/// reused by an unrelated process, and killing it would be collateral damage.
async fn process_image_name(pid: u32) -> Option<String> {
    #[cfg(windows)]
    {
        let output = Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await
            .ok()?;
        let line = String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string();
        // `"ping.exe","4242","Console","1","10 000 K"`
        let name = line.split("\",\"").next()?.trim_matches('"').to_string();
        (!name.is_empty()).then_some(name)
    }
    #[cfg(target_os = "linux")]
    {
        // `/proc/<pid>/exe` is the kernel's own answer: the resolved executable
        // path, with no 15 byte `comm` truncation and no dependency on `ps`
        // being installed in the image.
        if let Ok(target) = std::fs::read_link(format!("/proc/{pid}/exe")) {
            let name = target.to_string_lossy().trim().to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    #[cfg(unix)]
    {
        // macOS (and a Linux without `/proc`) reports the full executable path
        // through `comm`; the caller compares only the final component.
        let output = Command::new("ps")
            .args(["-o", "comm=", "-p", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output()
            .await
            .ok()?;
        let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
        (!name.is_empty()).then_some(name)
    }
    #[cfg(all(not(windows), not(unix)))]
    {
        let _ = pid;
        None
    }
}

/// True only when the live process behind `pid` is the engine executable.
/// An unknown image fails closed: a locked sidecar blocks the update, a killed
/// stranger cannot be undone.
async fn is_engine_sidecar(pid: u32) -> bool {
    let Some(name) = process_image_name(pid).await else {
        return false;
    };
    // Linux and macOS report the full executable path, Windows the image name.
    Path::new(&name)
        .file_name()
        .and_then(|value| value.to_str())
        .map(|value| value.eq_ignore_ascii_case(crate::paths::engine_exe_name()))
        .unwrap_or(false)
}

/// `Ok(true)` when the process is confirmed gone, `Ok(false)` when it was
/// already gone (or survived every signal).
///
/// The exact PID is signalled first: `kill -9 -<pid>` is not a reliable probe.
/// procps on Ubuntu 24.04 exits 0 for a process group that does not exist, so a
/// group-only kill can silently do nothing and still look successful. The group
/// signal follows (best effort) because the engine is spawned as a
/// process-group leader and the PyInstaller bootloader starts the interpreter in
/// that group.
#[cfg(windows)]
async fn terminate(pid: u32) -> std::io::Result<bool> {
    if !process_alive(pid).await {
        return Ok(false);
    }
    let status = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;
    Ok(status.success())
}

#[cfg(unix)]
async fn terminate(pid: u32) -> std::io::Result<bool> {
    if !process_alive(pid).await {
        return Ok(false);
    }
    signal_pid(pid).await?;
    // A non-leader (or an already empty group) is not an error: the exact PID
    // signal above is the one that must land.
    let _ = signal_group(pid).await;
    // Confirm the death. A signal that was accepted but not delivered must not
    // be reported as a kill.
    let deadline = Instant::now() + ENGINE_KILL_WAIT;
    loop {
        if !process_alive(pid).await {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        tokio::time::sleep(ENGINE_STOP_POLL).await;
    }
}

#[cfg(unix)]
async fn signal_pid(pid: u32) -> std::io::Result<()> {
    Command::new("kill")
        .args(["-9", "--", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;
    Ok(())
}

/// Negative PID = the process group whose leader is `pid`. The `--` separator is
/// mandatory: without it `kill` parses `-<pid>` as an option list and, on
/// procps 4.0.x, signals the caller's own process group (verified on Ubuntu
/// 24.04 and Debian bookworm) or silently does nothing.
#[cfg(unix)]
async fn signal_group(pid: u32) -> std::io::Result<()> {
    Command::new("kill")
        .args(["-9", "--", &format!("-{pid}")])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await?;
    Ok(())
}

#[cfg(windows)]
async fn process_alive(pid: u32) -> bool {
    let output = Command::new("tasklist")
        .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;
    let Ok(output) = output else {
        // Without a reliable answer, fail closed: report a still-running
        // sidecar instead of installing over a locked file.
        return true;
    };
    let needle = pid.to_string();
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let mut fields = line.split("\",\"");
        fields.next(); // image name
        fields
            .next()
            .map(|field| field.trim_matches('"').trim() == needle)
            .unwrap_or(false)
    })
}

#[cfg(unix)]
async fn process_alive(pid: u32) -> bool {
    let output = Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .output()
        .await;
    let Ok(output) = output else {
        return true;
    };
    if !output.status.success() {
        return false; // ps found no such process
    }
    let stat = String::from_utf8_lossy(&output.stdout);
    let stat = stat.trim();
    // A zombie is already dead; its parent (this app) still has to reap it.
    !stat.is_empty() && !stat.starts_with('Z')
}

/// Tauri ships Windows, Linux and macOS only; refuse instead of pretending on
/// any other target.
#[cfg(all(not(windows), not(unix)))]
async fn terminate(_pid: u32) -> std::io::Result<bool> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "stopping engine sidecars is not implemented on this platform",
    ))
}

#[cfg(all(not(windows), not(unix)))]
async fn process_alive(_pid: u32) -> bool {
    false
}

pub async fn run(
    location: &EngineLocation,
    config_path: Option<&Path>,
    command: CliCommandId,
    args: &CliArgs,
    write_secret: &str,
) -> AppResult<CliRunResult> {
    run_inner(
        location,
        config_path,
        command,
        args,
        None,
        None,
        write_secret,
    )
    .await
}

/// Same as [`run`], optionally writing bytes to the child's stdin. Auth uses
/// this path so secrets never appear in argv, logs, or error details.
pub async fn run_with_stdin(
    location: &EngineLocation,
    config_path: Option<&Path>,
    command: CliCommandId,
    args: &CliArgs,
    stdin_data: Option<&[u8]>,
    write_secret: &str,
) -> AppResult<CliRunResult> {
    run_inner(
        location,
        config_path,
        command,
        args,
        stdin_data,
        None,
        write_secret,
    )
    .await
}

/// A cancellable run. The webview supplies the stable run id; while the guard
/// is alive [`cancel_run`] can stop exactly this child. A successful cancel is
/// reported as `RUN_CANCELLED`, never as a timeout, a parse error or a generic
/// process failure.
pub async fn run_tracked(
    location: &EngineLocation,
    config_path: Option<&Path>,
    command: CliCommandId,
    args: &CliArgs,
    run_id: &str,
    write_secret: &str,
) -> AppResult<CliRunResult> {
    run_inner(
        location,
        config_path,
        command,
        args,
        None,
        Some(run_id),
        write_secret,
    )
    .await
}

async fn run_inner(
    location: &EngineLocation,
    config_path: Option<&Path>,
    command: CliCommandId,
    args: &CliArgs,
    stdin_data: Option<&[u8]>,
    run_id: Option<&str>,
    write_secret: &str,
) -> AppResult<CliRunResult> {
    let argv = build_argv(command, args)?;
    let run = match run_id {
        Some(run_id) => {
            if !command.cancellable() {
                return Err(AppError::new(
                    "RUN_NOT_CANCELLABLE",
                    format!("{} does not support background cancellation", command.id()),
                )
                .with_details(serde_json::json!({ "command": command.id() })));
            }
            // Registered before the spawn so a cancel that arrives while the
            // process is starting is remembered and kills the child at attach.
            Some(ACTIVE_RUNS.begin(run_id)?)
        }
        None => None,
    };
    let mut prepared = build_command(location, config_path, &argv, write_secret)?;
    if stdin_data.is_some() {
        prepared.stdin(Stdio::piped());
    }
    let started = Instant::now();
    let mut child = match prepared.spawn() {
        Ok(child) => child,
        Err(err) => {
            if let Some(run) = run.as_ref() {
                run.mark_finished();
            }
            return Err(AppError::new(
                "ENGINE_SPAWN",
                format!(
                    "cannot start lv24-seo at {}: {err}",
                    location.path.display()
                ),
            ));
        }
    };
    // The guard lives until `supervise` returns, so the PID is untracked on
    // every path (success, timeout, stdin error, panic).
    let _tracked = child.id().map(track_engine_child);
    if let Some(run) = run.as_ref() {
        if let Some(pid) = child.id() {
            if run.attach(pid) {
                // Cancel arrived before the spawn completed: kill the tree we
                // just created and report the cancellation, not a parse error.
                kill_child_tree(&mut child).await;
                run.mark_finished();
                return Err(cancelled_error(command));
            }
        }
    }
    supervise(
        child,
        command,
        stdin_data,
        command.timeout(),
        started,
        run.as_ref(),
    )
    .await
}

/// Collect one engine run under a single timeout budget. `started` is recorded
/// before the spawn so `duration_ms` covers the whole run, and the same budget
/// bounds both the stdin write and the process wait. `run` is the optional
/// per-run cancellation guard: every terminal path marks the run finished
/// before it reports a result, so a cancel cannot claim a run that already
/// produced an envelope.
async fn supervise(
    mut child: tokio::process::Child,
    command: CliCommandId,
    stdin_data: Option<&[u8]>,
    timeout: Duration,
    started: Instant,
    run: Option<&RunGuard<'_>>,
) -> AppResult<CliRunResult> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| AppError::new("ENGINE_SPAWN", "engine stdout pipe was not created"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| AppError::new("ENGINE_SPAWN", "engine stderr pipe was not created"))?;
    let stdout_task = tokio::spawn(read_bounded(stdout, MAX_STDOUT));
    let stderr_task = tokio::spawn(read_bounded(stderr, MAX_STDERR));

    if let Some(data) = stdin_data {
        let budget = timeout.saturating_sub(started.elapsed());
        match tokio::time::timeout(budget, write_stdin(&mut child, data)).await {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                kill_child_tree(&mut child).await;
                stdout_task.abort();
                stderr_task.abort();
                if finish_run(run) {
                    return Err(cancelled_error(command));
                }
                return Err(err);
            }
            Err(_) => {
                kill_child_tree(&mut child).await;
                stdout_task.abort();
                stderr_task.abort();
                if finish_run(run) {
                    return Err(cancelled_error(command));
                }
                return Err(timeout_error(command, timeout));
            }
        }
    }

    let remaining = timeout.saturating_sub(started.elapsed());
    let waited = tokio::time::timeout(remaining, child.wait()).await;

    let status = match waited {
        Ok(Ok(status)) => status,
        Ok(Err(err)) => {
            stdout_task.abort();
            stderr_task.abort();
            if finish_run(run) {
                return Err(cancelled_error(command));
            }
            return Err(AppError::new(
                "ENGINE_WAIT",
                format!("engine process failed: {err}"),
            ));
        }
        Err(_) => {
            kill_child_tree(&mut child).await;
            stdout_task.abort();
            stderr_task.abort();
            if finish_run(run) {
                return Err(cancelled_error(command));
            }
            return Err(timeout_error(command, timeout));
        }
    };

    // The child exited. If a cancel won the race, report that instead of
    // parsing the partial stdout the kill left behind.
    if finish_run(run) {
        stdout_task.abort();
        stderr_task.abort();
        return Err(cancelled_error(command));
    }

    let (stdout_bytes, stdout_truncated) = stdout_task
        .await
        .map_err(|err| AppError::new("ENGINE_READ", format!("stdout reader failed: {err}")))?;
    let (stderr_bytes, stderr_truncated) = stderr_task
        .await
        .map_err(|err| AppError::new("ENGINE_READ", format!("stderr reader failed: {err}")))?;

    if stdout_truncated {
        return Err(AppError::new(
            "CLI_OUTPUT_TOO_LARGE",
            format!(
                "lv24-seo {} wrote more than {} bytes of stdout",
                command.id(),
                MAX_STDOUT
            ),
        )
        .with_details(serde_json::json!({
            "command": command.id(),
            "limitBytes": MAX_STDOUT,
            "exitCode": status.code(),
        })));
    }

    let stdout_text = String::from_utf8_lossy(&stdout_bytes);
    let mut stderr_text = String::from_utf8_lossy(&stderr_bytes).into_owned();
    if stderr_truncated {
        stderr_text.push_str("\n[stderr truncated]");
    }
    let envelope = if command == CliCommandId::AuthSet {
        // Auth is the only command that may print a narrow confirmation object
        // after the envelope; read the first document as the envelope.
        parse_envelope_first(&stdout_text)
    } else {
        parse_envelope(&stdout_text)
    }
    .map_err(|err| {
        err.with_details(serde_json::json!({
            "command": command.id(),
            "exitCode": status.code(),
            "stdout": preview(&stdout_text),
            "stderr": preview(&stderr_text),
        }))
    })?;

    Ok(CliRunResult {
        command: command.id().to_string(),
        exit_code: status.code(),
        envelope,
        // The engine quotes config lines and argv in tracebacks; a credential
        // must never cross into the webview, the log or a screenshot.
        stderr: crate::error::redact_secrets(&stderr_text),
        duration_ms: started.elapsed().as_millis() as u64,
        truncated: stdout_truncated || stderr_truncated,
        writes_local_state: command.write_kind() == WriteKind::LocalState,
    })
}

/// Mark the run finished, then report whether a cancel won the race.
fn finish_run(run: Option<&RunGuard<'_>>) -> bool {
    match run {
        Some(run) => {
            run.mark_finished();
            run.is_cancelled()
        }
        None => false,
    }
}

fn cancelled_error(command: CliCommandId) -> AppError {
    AppError::new(
        "RUN_CANCELLED",
        format!("lv24-seo {} was cancelled", command.id()),
    )
    .with_details(serde_json::json!({ "command": command.id() }))
}

fn timeout_error(command: CliCommandId, timeout: Duration) -> AppError {
    AppError::new(
        "CLI_TIMEOUT",
        format!(
            "lv24-seo {} timed out after {}s",
            command.id(),
            timeout.as_secs()
        ),
    )
    .with_details(serde_json::json!({
        "command": command.id(),
        "timeoutSeconds": timeout.as_secs(),
    }))
}

async fn write_stdin(child: &mut tokio::process::Child, data: &[u8]) -> AppResult<()> {
    let mut handle = child
        .stdin
        .take()
        .ok_or_else(|| AppError::new("ENGINE_STDIN", "engine stdin pipe was not created"))?;
    handle.write_all(data).await?;
    handle.write_all(b"\n").await?;
    handle.shutdown().await?;
    Ok(())
}

async fn read_bounded<R>(mut reader: R, limit: usize) -> (Vec<u8>, bool)
where
    R: AsyncRead + Unpin,
{
    let mut captured = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        match reader.read(&mut buffer).await {
            Ok(0) => break,
            Ok(read) => {
                let remaining = limit.saturating_sub(captured.len());
                if remaining > 0 {
                    captured.extend_from_slice(&buffer[..read.min(remaining)]);
                }
                if read > remaining {
                    truncated = true;
                }
            }
            Err(_) => break,
        }
    }
    (captured, truncated)
}

/// Parse exactly one `{ok,data,meta,warnings}` envelope. Anything else is a
/// typed contract error rather than a panic.
pub fn parse_envelope(stdout: &str) -> AppResult<Value> {
    let trimmed = stdout.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            "CLI_INVALID_JSON",
            "lv24-seo produced no stdout; expected one JSON envelope",
        ));
    }
    let value: Value = serde_json::from_str(trimmed).map_err(|err| {
        AppError::new(
            "CLI_INVALID_JSON",
            format!("lv24-seo stdout is not valid JSON: {err}"),
        )
        .with_details(serde_json::json!({
            "preview": preview(trimmed),
        }))
    })?;
    validate_envelope(value)
}

/// Parse the first JSON document and ignore trailing documents. Only used for
/// `auth set`, whose CLI prints an extra non-secret confirmation object.
pub fn parse_envelope_first(stdout: &str) -> AppResult<Value> {
    let trimmed = stdout.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err(AppError::new(
            "CLI_INVALID_JSON",
            "lv24-seo produced no stdout; expected one JSON envelope",
        ));
    }
    let mut stream = serde_json::Deserializer::from_str(trimmed).into_iter::<Value>();
    let value = stream
        .next()
        .ok_or_else(|| AppError::new("CLI_INVALID_JSON", "lv24-seo produced no JSON envelope"))?;
    let value = value.map_err(|err| {
        AppError::new(
            "CLI_INVALID_JSON",
            format!("lv24-seo stdout is not valid JSON: {err}"),
        )
        .with_details(serde_json::json!({
            "preview": preview(trimmed),
        }))
    })?;
    validate_envelope(value)
}

fn validate_envelope(value: Value) -> AppResult<Value> {
    let object = value.as_object().ok_or_else(|| {
        AppError::new(
            "CLI_INVALID_ENVELOPE",
            "lv24-seo JSON is not an object envelope",
        )
    })?;
    if !object.get("ok").map(Value::is_boolean).unwrap_or(false) {
        return Err(AppError::new(
            "CLI_INVALID_ENVELOPE",
            "lv24-seo envelope has no boolean 'ok' field",
        ));
    }
    if let Some(warnings) = object.get("warnings") {
        if !warnings.is_array() {
            return Err(AppError::new(
                "CLI_INVALID_ENVELOPE",
                "lv24-seo envelope 'warnings' is not an array",
            ));
        }
    }
    if let Some(meta) = object.get("meta") {
        if !meta.is_object() {
            return Err(AppError::new(
                "CLI_INVALID_ENVELOPE",
                "lv24-seo envelope 'meta' is not an object",
            ));
        }
    }
    Ok(value)
}

fn preview(value: &str) -> String {
    const LIMIT: usize = 300;
    // Redact before truncating: a token cut in half by the preview would no
    // longer match the `token = "..."` pattern and would reach the webview.
    let compact = crate::error::redact_secrets(value)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut preview: String = compact.chars().take(LIMIT).collect();
    if compact.chars().count() > LIMIT {
        preview.push('…');
    }
    preview
}

/// Capability declarations are informational, never write authorization.
#[derive(Clone, Debug)]
pub struct EngineProbe {
    pub version: String,
    pub features: Option<Vec<String>>,
}

fn parse_engine_features(envelope: &Value) -> Option<Vec<String>> {
    let caps = envelope.pointer("/data/capabilities")?.as_object()?;
    if caps.len() != 2 || caps.get("schema_version")?.as_u64()? != 1 {
        return None;
    }
    let entries = caps.get("features")?.as_array()?;
    if entries.len() > 128 {
        return None;
    }
    let mut features = BTreeSet::new();
    for entry in entries {
        let id = entry.as_str()?;
        if id.len() > 96
            || !id.contains('.')
            || id.split('.').any(|part| {
                part.is_empty()
                    || !part
                        .bytes()
                        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
            })
            || !features.insert(id.to_owned())
        {
            return None;
        }
    }
    Some(features.into_iter().collect())
}

/// `lv24-seo version --json` handshake. It never blocks startup when the engine
/// is missing; callers treat the error as status data.
pub async fn probe_version(
    location: &EngineLocation,
    write_secret: &str,
) -> AppResult<EngineProbe> {
    let result = run(
        location,
        None,
        CliCommandId::Version,
        &CliArgs::default(),
        write_secret,
    )
    .await?;
    let ok = result
        .envelope
        .get("ok")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let version = result
        .envelope
        .pointer("/data/version")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty());
    match (ok, version) {
        (true, Some(version)) if result.exit_code == Some(0) => Ok(EngineProbe {
            version: version.to_string(),
            features: parse_engine_features(&result.envelope),
        }),
        _ => Err(AppError::new(
            "ENGINE_VERSION",
            "lv24-seo version --json returned no version",
        )
        .with_details(serde_json::json!({
            "exitCode": result.exit_code,
            "envelope": result.envelope,
            "stderr": result.stderr,
        }))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_search_fixed_local_modes_and_manifest_path() {
        let c = CliCommandId::parse("knowledge_search").unwrap();
        assert!(!c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("manifest.json"), b"{}").unwrap();
        let mut args = CliArgs {
            knowledge_dir: Some(root.path().display().to_string()),
            manifest_name: Some("manifest.json".into()),
            manifest_sha256: Some("a".repeat(64)),
            knowledge_query: Some("--allow-write".into()),
            knowledge_mode: Some("lexical".into()),
            ..Default::default()
        };
        let argv = build_argv(c, &args).unwrap();
        assert!(argv.contains(&"--query=--allow-write".into()));
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        args.manifest_name = Some("../manifest.json".into());
        assert!(build_argv(c, &args).is_err());
        args.manifest_name = Some("manifest.json".into());
        args.embedding_model = Some("model".into());
        assert!(build_argv(c, &args).is_err());
        args.knowledge_mode = Some("ann".into());
        args.embedding_port = Some(1234);
        let argv = build_argv(c, &args).unwrap();
        assert!(argv.windows(2).any(|p| p == ["--ann-candidates", "64"]));
        assert!(!argv.contains(&"--hybrid".into()));
        args.knowledge_mode = Some("hybrid".into());
        assert!(build_argv(c, &args).unwrap().contains(&"--hybrid".into()));
        args.embedding_model = Some("--allow-cloud-review".into());
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn experiment_evaluation_requires_registered_protocol_and_exact_result_digest() {
        let preview = CliCommandId::ExperimentEvaluationPreview;
        let archive = CliCommandId::ExperimentEvaluationArchive;
        assert_eq!(preview.write_kind(), WriteKind::None);
        assert_eq!(archive.write_kind(), WriteKind::LocalState);
        assert!(preview.requires_config() && archive.requires_config());
        let root = tempfile::tempdir().unwrap();
        let sha = "a".repeat(64);
        let mut args = CliArgs {
            experiment_archive: Some(root.path().display().to_string()),
            protocol_sha256: Some(sha.clone()),
            experiment_collections: Some(vec!["b".repeat(64), "c".repeat(64), "d".repeat(64)]),
            experiment_confounders: Some(vec![
                "unknown".into(),
                "clear".into(),
                "present".into(),
                "unknown".into(),
            ]),
            ..Default::default()
        };
        assert!(build_argv(preview, &args).is_err());
        std::fs::write(root.path().join(format!("protocol-{sha}.json")), b"{}").unwrap();
        let argv = build_argv(preview, &args).unwrap();
        assert_eq!(&argv[..2], ["report", "seo-experiment"]);
        assert!(argv.contains(&"--preview-result".into()));
        assert!(argv.contains(&"--strict".into()));
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(!argv.contains(&"--archive-dir".into()));
        assert!(build_argv(archive, &args).is_err());
        args.experiment_result_sha256 = Some("e".repeat(64));
        assert!(build_argv(preview, &args).is_err());
        let argv = build_argv(archive, &args).unwrap();
        assert!(argv.contains(&"--allow-write".into()));
        assert!(!argv.contains(&"--preview-result".into()));
        assert!(argv
            .windows(2)
            .any(|p| p[0] == "--expected-result-sha256" && p[1] == "e".repeat(64)));
        assert!(argv
            .windows(2)
            .any(|p| p[0] == "--tracking-change" && p[1] == "present"));
        assert!(build_argv(CliCommandId::ExperimentStatus, &args).is_err());
        let valid = args.clone();
        for ids in [
            vec!["b".repeat(64); 3],
            vec!["--allow-write".into(); 3],
            vec!["b".repeat(64)],
        ] {
            args.experiment_collections = Some(ids);
            assert!(build_argv(archive, &args).is_err());
        }
        args = valid.clone();
        args.experiment_confounders = Some(vec!["clear".into(); 3]);
        assert!(build_argv(archive, &args).is_err());
        args = valid.clone();
        args.experiment_confounders = Some(vec!["--allow-write".into(); 4]);
        assert!(build_argv(archive, &args).is_err());
        args = valid.clone();
        args.protocol_name = Some("other.json".into());
        assert!(build_argv(archive, &args).is_err());
        args = valid.clone();
        args.allow_write = Some(true);
        assert!(build_argv(archive, &args).is_err());
        args = valid;
        args.experiment_result_sha256 = Some("wrong".into());
        assert!(build_argv(archive, &args).is_err());
    }

    #[test]
    fn experiment_preparation_rejects_untrusted_paths_and_assumptions() {
        let preview = CliCommandId::ExperimentRegisterPreview;
        let record = CliCommandId::ExperimentRegisterRecord;
        let power = CliCommandId::ExperimentPower;
        assert_eq!(preview.write_kind(), WriteKind::None);
        assert_eq!(record.write_kind(), WriteKind::LocalState);
        assert_eq!(power.write_kind(), WriteKind::None);
        assert!(!record.requires_config() && !power.requires_config());
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("protocol.json"), b"{}").unwrap();
        let mut args = CliArgs {
            experiment_archive: Some(root.path().display().to_string()),
            protocol_name: Some("protocol.json".into()),
            protocol_sha256: Some("a".repeat(64)),
            ..Default::default()
        };
        let argv = build_argv(preview, &args).unwrap();
        assert_eq!(&argv[..2], ["report", "experiment-register"]);
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(build_argv(record, &args)
            .unwrap()
            .contains(&"--allow-write".into()));
        for name in [
            "../protocol.json",
            "C:/protocol.json",
            "CON.json",
            "protocol.txt",
            "missing.json",
            "--allow-write",
        ] {
            args.protocol_name = Some(name.into());
            assert!(build_argv(record, &args).is_err(), "{name}");
        }
        args.protocol_name = Some("protocol.json".into());
        assert!(build_argv(power, &args).is_err());
        args.assumed_effect = Some(-1.0);
        args.pair_sd = Some(0.3);
        args.target_power = Some(0.8);
        args.design_effect = Some(1.0);
        let argv = build_argv(power, &args).unwrap();
        assert_eq!(&argv[..2], ["report", "experiment-power"]);
        assert!(argv.contains(&"--assumed-effect=-1".into()));
        assert!(argv.contains(&"--strict".into()));
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(build_argv(record, &args).is_err());
        for invalid in [0.0, f64::INFINITY, f64::NAN, 1_000_001.] {
            args.pair_sd = Some(invalid);
            assert!(build_argv(power, &args).is_err());
        }
        args.pair_sd = Some(0.3);
        args.allow_write = Some(true);
        assert!(build_argv(power, &args).is_err());
        assert!(build_argv(CliCommandId::Version, &args).is_err());
    }

    #[test]
    fn experiment_terminal_decision_requires_exact_inventory_and_digest() {
        let preview = CliCommandId::parse("experiment_decision_preview").unwrap();
        let record = CliCommandId::parse("experiment_decision_record").unwrap();
        assert_eq!(preview.write_kind(), WriteKind::None);
        assert_eq!(record.write_kind(), WriteKind::LocalState);
        assert!(!record.requires_config());
        let root = tempfile::tempdir().unwrap();
        let mut args = CliArgs {
            experiment_archive: Some(root.path().display().to_string()),
            protocol_sha256: Some("a".repeat(64)),
            experiment_decision: Some("completed".into()),
            experiment_reason: Some("review_finished".into()),
            expected_results: Some(vec!["b".repeat(64), "c".repeat(64)]),
            ..Default::default()
        };
        let argv = build_argv(preview, &args).unwrap();
        assert_eq!(&argv[..2], ["report", "experiment-decide"]);
        assert_eq!(argv.iter().filter(|x| *x == "--expected-result").count(), 2);
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(build_argv(record, &args).is_err());
        args.decision_sha256 = Some("d".repeat(64));
        assert!(build_argv(preview, &args).is_err());
        let argv = build_argv(record, &args).unwrap();
        assert!(argv.contains(&"--allow-write".into()));
        assert!(argv
            .windows(2)
            .any(|p| p[0] == "--decision-sha256" && p[1] == "d".repeat(64)));
        for hashes in [
            vec![],
            vec!["b".repeat(64), "b".repeat(64)],
            vec!["c".repeat(64), "b".repeat(64)],
            vec!["--allow-write".into()],
            vec!["b".repeat(64); 33],
        ] {
            args.expected_results = Some(hashes);
            assert!(build_argv(record, &args).is_err());
        }
        args.experiment_decision = Some("cancelled".into());
        args.experiment_reason = Some("data_unavailable".into());
        args.expected_results = Some(vec![]);
        assert!(build_argv(record, &args).is_ok());
        args.allow_write = Some(true);
        assert!(build_argv(record, &args).is_err());
        args.allow_write = None;
        assert!(build_argv(CliCommandId::ExperimentStatus, &args).is_err());
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        args.experiment_reason = Some("--allow-write".into());
        assert!(build_argv(record, &args).is_err());
    }

    #[test]
    fn persistent_ann_preview_create_and_search_have_distinct_gates() {
        let preview = CliCommandId::parse("knowledge_ann_preview").unwrap();
        let create = CliCommandId::parse("knowledge_ann_create").unwrap();
        let search = CliCommandId::KnowledgeSearch;
        assert_eq!(preview.write_kind(), WriteKind::None);
        assert_eq!(create.write_kind(), WriteKind::LocalState);
        assert!(!create.requires_config());
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("manifest.json"), b"{}").unwrap();
        let mut args = CliArgs {
            knowledge_dir: Some(root.path().display().to_string()),
            manifest_name: Some("manifest.json".into()),
            manifest_sha256: Some("a".repeat(64)),
            ann_name: Some("ann-index.json".into()),
            embedding_model: Some("mock".into()),
            ..Default::default()
        };
        let argv = build_argv(preview, &args).unwrap();
        assert_eq!(&argv[..2], ["report", "knowledge-ann-build"]);
        assert!(!argv.contains(&"--allow-write".into()));
        assert!(!root.path().join("ann-index.json").exists());
        assert!(build_argv(create, &args).is_err());
        args.ann_sha256 = Some("b".repeat(64));
        assert!(build_argv(preview, &args).is_err());
        let argv = build_argv(create, &args).unwrap();
        assert!(argv.contains(&"--allow-write".into()));
        assert!(argv
            .windows(2)
            .any(|pair| pair[0] == "--expected-sha256" && pair[1] == "b".repeat(64)));
        args.allow_write = Some(true);
        assert!(build_argv(create, &args).is_err());
        args.allow_write = None;
        for bad in [
            "../ann.json",
            "CON.json",
            "manifest.json",
            "--allow-write",
            "ann.txt",
        ] {
            args.ann_name = Some(bad.into());
            assert!(build_argv(create, &args).is_err(), "{bad}");
        }
        args.ann_name = Some("ann-index.json".into());
        args.knowledge_query = Some("noindex".into());
        args.knowledge_mode = Some("ann".into());
        assert!(build_argv(search, &args).is_err());
        std::fs::write(root.path().join("ann-index.json"), b"{}").unwrap();
        let argv = build_argv(search, &args).unwrap();
        assert!(argv.contains(&"--ann-index".into()));
        assert!(argv
            .windows(2)
            .any(|pair| pair[0] == "--ann-index-sha256" && pair[1] == "b".repeat(64)));
        assert!(!argv.contains(&"--allow-write".into()));
        args.knowledge_mode = Some("cosine".into());
        assert!(build_argv(search, &args).is_err());
        args.knowledge_mode = Some("ann".into());
        args.ann_sha256 = None;
        assert!(build_argv(search, &args).is_err());
        args.ann_sha256 = Some("b".repeat(64));
        args.knowledge_query = None;
        args.knowledge_mode = None;
        assert!(build_argv(create, &args).is_err());
        assert!(build_argv(CliCommandId::Version, &args).is_err());
    }

    #[test]
    fn cloud_consilium_scopes_provider_keys_and_rejects_endpoint_overrides() {
        let c = CliCommandId::AgentConsilium;
        let mut args = CliArgs {
            previous_run: Some(1),
            current_run: Some(2),
            graph_depth: Some(1),
            url: Some("https://example.com/a".into()),
            planner_model: Some("planner".into()),
            reviewer_model: Some("reviewer".into()),
            planner_provider: Some("local".into()),
            reviewer_provider: Some("mistral".into()),
            planner_port: Some(1234),
            reviewer_port: Some(1234),
            expected_graph_sha256: Some("a".repeat(64)),
            expected_catalogue_sha256: Some("b".repeat(64)),
            ..Default::default()
        };
        let argv = build_argv(c, &args).unwrap();
        assert!(argv.contains(&"--allow-cloud-review".into()));
        assert_eq!(
            cloud_review_keys(&argv),
            BTreeSet::from(["LV24_SEO_MISTRAL_API_KEY"])
        );
        for key in [
            "LV24_SEO_MISTRAL_API_KEY",
            "lv24_seo_openai_api_key",
            "LV24_SEO_GROQ_API_KEY",
        ] {
            assert!(!is_inherited_env(key));
        }
        args.planner_provider = Some("openai".into());
        args.reviewer_provider = Some("groq".into());
        let argv = build_argv(c, &args).unwrap();
        assert_eq!(
            cloud_review_keys(&argv),
            BTreeSet::from(["LV24_SEO_OPENAI_API_KEY", "LV24_SEO_GROQ_API_KEY"])
        );
        assert!(cloud_review_keys(&["version".into(), "--json".into()]).is_empty());
        let no_consent: Vec<_> = argv
            .into_iter()
            .filter(|a| a != "--allow-cloud-review")
            .collect();
        assert!(cloud_review_keys(&no_consent).is_empty());
        args.reviewer_port = Some(8080);
        assert!(build_argv(c, &args).is_err());
        args.reviewer_port = Some(1234);
        args.reviewer_provider = Some("https://example.com".into());
        assert!(build_argv(c, &args).is_err());
        args.reviewer_provider = Some("openai".into());
        args.reviewer_model = args.planner_model.clone();
        assert!(build_argv(c, &args).is_err());
        args.reviewer_provider = Some("groq".into());
        assert!(build_argv(c, &args).is_ok());
        args.allow_write = Some(true);
        assert!(build_argv(c, &args).is_err());
        assert!(build_argv(CliCommandId::Version, &args).is_err());
    }

    #[test]
    fn top_tier_review_uses_only_explicit_flag_and_fixed_command() {
        let c = CliCommandId::AgentConsilium;
        let mut args = CliArgs {
            previous_run: Some(1),
            current_run: Some(2),
            graph_depth: Some(1),
            url: Some("https://example.com/a".into()),
            planner_model: Some("planner".into()),
            reviewer_model: Some("reviewer".into()),
            planner_port: Some(1234),
            reviewer_port: Some(1234),
            expected_graph_sha256: Some("a".repeat(64)),
            expected_catalogue_sha256: Some("b".repeat(64)),
            ..Default::default()
        };
        assert!(!build_argv(c, &args)
            .unwrap()
            .contains(&"--require-top-tier".into()));
        args.require_top_tier = Some(true);
        let argv = build_argv(c, &args).unwrap();
        assert!(argv.contains(&"--require-top-tier".into()));
        assert!(argv.contains(&"--strict".into()) && argv.contains(&"--evidence-context".into()));
        assert!(
            !argv.contains(&"--allow-write".into())
                && !argv.contains(&"--allow-cloud-review".into())
        );
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        args.require_top_tier = Some(false);
        assert!(!build_argv(c, &args)
            .unwrap()
            .contains(&"--require-top-tier".into()));
    }

    #[test]
    fn local_consilium_fixed_argv_rejects_external_or_stale_inputs() {
        let c = CliCommandId::parse("agent_consilium").unwrap();
        assert!(c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let mut args = CliArgs {
            previous_run: Some(1),
            current_run: Some(2),
            graph_depth: Some(1),
            url: Some("https://example.com/a".into()),
            planner_model: Some("planner".into()),
            reviewer_model: Some("reviewer".into()),
            planner_port: Some(1234),
            reviewer_port: Some(8080),
            expected_graph_sha256: Some("a".repeat(64)),
            expected_catalogue_sha256: Some("b".repeat(64)),
            ..Default::default()
        };
        let argv = build_argv(c, &args).unwrap();
        assert_eq!(
            argv,
            vec![
                "report",
                "agent-review",
                "--previous-run",
                "1",
                "--current-run",
                "2",
                "--url",
                "https://example.com/a",
                "--depth",
                "1",
                "--page-limit",
                "30",
                "--max-actions",
                "10",
                "--planner",
                "planner",
                "--planner-provider",
                "local",
                "--planner-port",
                "1234",
                "--reviewer",
                "reviewer",
                "--reviewer-provider",
                "local",
                "--reviewer-port",
                "8080",
                "--expected-graph-sha256",
                &"a".repeat(64),
                "--expected-catalogue-sha256",
                &"b".repeat(64),
                "--evidence-context",
                "--strict",
                "--json"
            ]
        );
        assert!(build_argv(CliCommandId::EvidenceGraph, &args).is_err());
        args.allow_write = Some(true);
        assert!(build_argv(c, &args).is_err());
        args.allow_write = None;
        args.provider = Some("openai".into());
        assert!(build_argv(c, &args).is_err());
        args.provider = None;
        args.planner_model = Some("--allow-cloud-review".into());
        assert!(build_argv(c, &args).is_err());
        args.planner_model = Some("reviewer".into());
        assert!(build_argv(c, &args).is_err());
        args.planner_model = Some("planner".into());
        args.planner_port = Some(0);
        assert!(build_argv(c, &args).is_err());
        args.planner_port = Some(1234);
        args.expected_catalogue_sha256 = None;
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn experiment_status_fixed_read_only_argv() {
        let c = CliCommandId::parse("experiment_status").unwrap();
        assert!(!c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let root = tempfile::tempdir().unwrap();
        let path = root.path().display().to_string();
        let sha = "a".repeat(64);
        let mut args = CliArgs {
            experiment_archive: Some(path.clone()),
            protocol_sha256: Some(sha.clone()),
            ..Default::default()
        };
        assert_eq!(
            build_argv(c, &args).unwrap(),
            vec![
                "report",
                "experiment-status",
                "--archive-dir",
                &path,
                "--protocol-sha256",
                &sha,
                "--strict",
                "--json"
            ]
        );
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        args.allow_write = Some(true);
        assert!(build_argv(c, &args).is_err());
        args.allow_write = None;
        args.protocol_sha256 = Some("--allow-write".into());
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn action_catalogue_fixed_read_only_argv() {
        let c = CliCommandId::parse("action_catalogue").unwrap();
        assert!(c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let mut args = CliArgs {
            previous_run: Some(1),
            current_run: Some(2),
            graph_depth: Some(1),
            url: Some("https://example.com/a".into()),
            ..Default::default()
        };
        assert_eq!(
            build_argv(c, &args).unwrap(),
            vec![
                "report",
                "action-plan",
                "--previous-run",
                "1",
                "--current-run",
                "2",
                "--url",
                "https://example.com/a",
                "--depth",
                "1",
                "--page-limit",
                "30",
                "--max-actions",
                "10",
                "--strict",
                "--json"
            ]
        );
        args.allow_write = Some(true);
        assert!(build_argv(c, &args).is_err());
        args.allow_write = None;
        args.anomaly_trend = Some(true);
        assert!(build_argv(c, &args).is_err());
        args.anomaly_trend = None;
        args.current_run = Some(1);
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn evidence_graph_fixed_read_only_argv() {
        let c = CliCommandId::parse("evidence_graph").unwrap();
        assert!(c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let mut args = CliArgs {
            previous_run: Some(1),
            current_run: Some(2),
            graph_depth: Some(2),
            url: Some("https://example.com/a".into()),
            ..Default::default()
        };
        assert_eq!(
            build_argv(c, &args).unwrap(),
            vec![
                "report",
                "evidence-graph",
                "--previous-run",
                "1",
                "--current-run",
                "2",
                "--url",
                "https://example.com/a",
                "--depth",
                "2",
                "--limit",
                "30",
                "--strict",
                "--json"
            ]
        );
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        args.allow_write = Some(false);
        assert!(build_argv(c, &args).is_err());
        args.allow_write = None;
        args.graph_depth = Some(4);
        assert!(build_argv(c, &args).is_err());
        args.graph_depth = None;
        args.current_run = Some(1);
        assert!(build_argv(c, &args).is_err());
        args.current_run = Some(9_007_199_254_740_992);
        assert!(build_argv(c, &args).is_err());
        args.current_run = Some(2);
        args.url = Some("https://example.com/a#x".into());
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn adaptive_anomaly_has_only_fixed_opt_in_flag() {
        let c = CliCommandId::RobustAnomalies;
        let mut args = CliArgs {
            previous_collection: Some("a".repeat(64)),
            current_collection: Some("b".repeat(64)),
            anomaly_adaptive: Some(true),
            ..Default::default()
        };
        let argv = build_argv(c, &args).unwrap();
        assert!(argv.contains(&"--adaptive".to_owned()));
        assert!(!argv.contains(&"--trend".to_owned()));
        assert!(build_argv(CliCommandId::ContentDecay, &args).is_err());
        args.anomaly_trend = Some(true);
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn robust_anomalies_fixed_read_only_argv() {
        let c = CliCommandId::parse("robust_anomalies").unwrap();
        assert!(c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let mut args = CliArgs {
            previous_collection: Some("a".repeat(64)),
            current_collection: Some("b".repeat(64)),
            anomaly_trend: Some(true),
            ..Default::default()
        };
        let argv = build_argv(c, &args).unwrap();
        assert_eq!(
            argv,
            vec![
                "report",
                "robust-anomalies",
                "--previous",
                &"a".repeat(64),
                "--current",
                &"b".repeat(64),
                "--weekly",
                "--strict",
                "--json",
                "--trend"
            ]
        );
        assert!(build_argv(CliCommandId::ContentDecay, &args).is_err());
        args.allow_write = Some(true);
        assert!(build_argv(c, &args).is_err());
        args.allow_write = None;
        args.current_collection = args.previous_collection.clone();
        assert!(build_argv(c, &args).is_err());
        args.current_collection = Some("--allow-write".into());
        assert!(build_argv(c, &args).is_err());
    }

    #[test]
    fn version_feature_manifest_is_bounded_and_fail_closed() {
        let valid = serde_json::json!({"data": {"capabilities": {
            "schema_version": 1, "features": ["report.knowledge_index.v1", "crawl.adaptive_batches.v1"]
        }}});
        assert_eq!(
            parse_engine_features(&valid),
            Some(vec![
                "crawl.adaptive_batches.v1".into(),
                "report.knowledge_index.v1".into()
            ])
        );
        assert_eq!(
            parse_engine_features(&serde_json::json!({"data": {"version":"0.17.0"}})),
            None
        );
        for caps in [
            serde_json::json!({"schema_version": 2, "features": []}),
            serde_json::json!({"schema_version": 1, "features": ["x.y", "x.y"]}),
            serde_json::json!({"schema_version": 1, "features": ["x.y", 1]}),
            serde_json::json!({"schema_version": 1, "features": ["x..y"]}),
            serde_json::json!({"schema_version": 1, "features": ["x. --allow-write"]}),
            serde_json::json!({"schema_version": 1, "features": ["x.y"], "extra": true}),
            serde_json::json!({"schema_version": 1, "features": [format!("x.{}", "a".repeat(96))]}),
            serde_json::json!({"schema_version": 1, "features": (0..129).map(|i|format!("x.{i}")).collect::<Vec<_>>()}),
        ] {
            assert_eq!(
                parse_engine_features(&serde_json::json!({"data":{"capabilities":caps}})),
                None
            );
        }
        assert_eq!(
            parse_engine_features(&serde_json::json!({"data":{"capabilities":{
                "schema_version":1,"features":[]
            }}})),
            Some(vec![])
        );
    }

    #[test]
    fn content_decay_requires_distinct_hashes_and_config() {
        let c = CliCommandId::parse("content_decay").unwrap();
        assert!(c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        let args = CliArgs {
            previous_collection: Some("a".repeat(64)),
            current_collection: Some("b".repeat(64)),
            ..Default::default()
        };
        assert_eq!(
            build_argv(c, &args).unwrap(),
            vec![
                "report".to_owned(),
                "content-decay".into(),
                "--previous".into(),
                "a".repeat(64),
                "--current".into(),
                "b".repeat(64),
                "--strict".into(),
                "--json".into()
            ]
        );
        assert!(build_argv(
            c,
            &CliArgs {
                current_collection: args.previous_collection.clone(),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            c,
            &CliArgs {
                current_collection: Some("--help".into()),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            c,
            &CliArgs {
                current_collection: Some("A".repeat(64)),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            c,
            &CliArgs {
                allow_write: Some(true),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(CliCommandId::Version, &args).is_err());
    }

    #[test]
    fn regression_commands_only_accept_two_local_html_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base.html");
        let candidate = dir.path().join("candidate.htm");
        std::fs::write(&base, "<html></html>").unwrap();
        std::fs::write(&candidate, "<html></html>").unwrap();
        let args = CliArgs {
            baseline_file: Some(base.display().to_string()),
            candidate_file: Some(candidate.display().to_string()),
            ..Default::default()
        };
        for (c, sub) in [
            (CliCommandId::GeoRegression, "regression"),
            (CliCommandId::GeoSchemaRegression, "schema-regression"),
        ] {
            assert!(!c.requires_config());
            assert_eq!(c.write_kind(), WriteKind::None);
            assert_eq!(
                build_argv(c, &args).unwrap(),
                vec![
                    "geo".to_owned(),
                    sub.into(),
                    "--baseline".into(),
                    base.display().to_string(),
                    "--candidate".into(),
                    candidate.display().to_string(),
                    "--json".into()
                ]
            );
            assert!(build_argv(c, &CliArgs::default()).is_err());
            assert!(build_argv(
                c,
                &CliArgs {
                    allow_write: Some(true),
                    ..args.clone()
                }
            )
            .is_err());
            assert!(build_argv(
                c,
                &CliArgs {
                    candidate_file: Some("https://example.com".into()),
                    ..args.clone()
                }
            )
            .is_err());
        }
        assert!(build_argv(CliCommandId::Version, &args).is_err());
    }

    #[test]
    fn geo_topics_is_read_only_and_only_accepts_one_json_manifest() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("topics.json");
        std::fs::write(&path, "{}").unwrap();
        let c = CliCommandId::parse("geo_topics").unwrap();
        let args = CliArgs {
            file: Some(path.display().to_string()),
            ..Default::default()
        };
        assert!(!c.requires_config());
        assert_eq!(c.write_kind(), WriteKind::None);
        assert_eq!(
            build_argv(c, &args).unwrap(),
            vec![
                "geo".to_owned(),
                "topics".into(),
                "--manifest".into(),
                path.display().to_string(),
                "--strict".into(),
                "--json".into()
            ]
        );
        assert!(build_argv(c, &CliArgs::default()).is_err());
        assert!(build_argv(
            c,
            &CliArgs {
                allow_write: Some(true),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            c,
            &CliArgs {
                url: Some("https://example.com".into()),
                ..args.clone()
            }
        )
        .is_err());
        let oversized = dir.path().join("oversized.json");
        std::fs::write(&oversized, vec![b' '; 2_000_001]).unwrap();
        assert!(build_argv(
            c,
            &CliArgs {
                file: Some(oversized.display().to_string()),
                ..Default::default()
            }
        )
        .is_err());
        let wrong = dir.path().join("manifest.txt");
        std::fs::write(&wrong, "{}").unwrap();
        assert!(build_argv(
            c,
            &CliArgs {
                file: Some(wrong.display().to_string()),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn geo_policy_accepts_only_origin_and_no_write_arguments() {
        let command = CliCommandId::parse("geo_policy").unwrap();
        assert_eq!(command.write_kind(), WriteKind::None);
        assert!(!command.requires_config());
        let args = CliArgs {
            url: Some("https://example.com/".into()),
            ..Default::default()
        };
        assert_eq!(
            build_argv(command, &args).unwrap(),
            [
                "geo",
                "policy",
                "--site",
                "https://example.com/",
                "--strict",
                "--json"
            ]
        );
        for url in [
            "https://example.com/path",
            "https://example.com/?q=1",
            "file:///tmp/a",
            "https://example.com/#a",
            "https://example.com//",
        ] {
            assert!(build_argv(
                command,
                &CliArgs {
                    url: Some(url.into()),
                    ..Default::default()
                }
            )
            .is_err());
        }
        assert!(build_argv(
            command,
            &CliArgs {
                allow_write: Some(true),
                ..args
            }
        )
        .is_err());
    }

    #[test]
    fn geo_content_is_read_only_and_accepts_only_a_page_url() {
        let command = CliCommandId::parse("geo_content").unwrap();
        assert_eq!(command.write_kind(), WriteKind::None);
        assert!(!command.requires_config());
        let args = CliArgs {
            url: Some("https://example.com/a".into()),
            ..Default::default()
        };
        assert_eq!(
            build_argv(command, &args).unwrap(),
            [
                "geo",
                "content",
                "--url",
                "https://example.com/a",
                "--strict",
                "--json"
            ]
        );
        assert!(build_argv(command, &CliArgs::default()).is_err());
        assert!(build_argv(
            command,
            &CliArgs {
                allow_write: Some(true),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            command,
            &CliArgs {
                url: Some("file:///tmp/a".into()),
                ..Default::default()
            }
        )
        .is_err());
        assert!(build_argv(
            command,
            &CliArgs {
                url: Some("https://example.com/a#x".into()),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn allow_list_accepts_known_commands_and_rejects_others() {
        for id in [
            "version",
            "stats",
            "config_show",
            "doctor",
            "properties",
            "auth_status",
            "auth_login",
            "report_weekly",
            "report_diff",
            "crawl",
            "init",
            "schedule_print",
            "logs_analyze",
            "tasks_list",
            "tasks_add",
            "tasks_update",
            "backup_create",
            "backup_restore",
            "portfolio_list",
            "schedule_install",
            "sitemap_submit",
            "indexnow_submit",
            "bing_submit",
            "bing_sitemaps",
            "bing_issues",
            "bing_quota",
            "gsc_inspect",
            "gsc_sitemaps",
            "yandex_indexing",
            "yandex_sitemaps",
            "yandex_queue",
            "bing_pages",
            "bing_traffic",
            "bing_crawl",
            "bing_urlinfo",
            "bing_joins",
            "metrika_pages",
            "metrika_goals",
            "metrika_devices",
            "metrika_countries",
            "metrika_engagement",
            "metrika_bytime",
            "cwv_audits",
            "cwv_history",
            "indexing_status",
            "indexing_history",
            "indexing_write_attempts",
            "report_delivery_attempts",
            "schedule_status",
        ] {
            assert_eq!(CliCommandId::parse(id).unwrap().id(), id);
        }
        for id in ["shell", "rm", "auth_set", "report_send", "schedule", ""] {
            assert_eq!(
                CliCommandId::parse(id).unwrap_err().code(),
                "INVALID_COMMAND"
            );
        }
    }

    #[test]
    fn stats_argv_is_fixed_and_always_json() {
        let argv = build_argv(CliCommandId::Stats, &CliArgs::default()).unwrap();
        assert_eq!(
            argv,
            vec!["stats", "--days", "7", "--lag-days", "2", "--json"]
        );
        let argv = build_argv(
            CliCommandId::Stats,
            &CliArgs {
                days: Some(30),
                lag_days: Some(0),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec!["stats", "--days", "30", "--lag-days", "0", "--json"]
        );
    }

    #[test]
    fn report_diff_argv_only_carries_validated_periods() {
        let argv = build_argv(
            CliCommandId::ReportDiff,
            &CliArgs {
                base: Some("2026-10-31..2026-11-06".into()),
                head: Some("2026-11-07..2026-11-13".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "report",
                "diff",
                "--base",
                "2026-10-31..2026-11-06",
                "--head",
                "2026-11-07..2026-11-13",
                "--json"
            ]
        );
    }

    #[test]
    fn crawl_observations_are_explicit_and_exclusive() {
        let args = CliArgs {
            observations: Some(true),
            ..Default::default()
        };
        assert_eq!(
            build_argv(CliCommandId::Crawl, &args).unwrap(),
            ["crawl", "--observations", "--json"]
        );
        assert_eq!(
            build_argv(
                CliCommandId::Crawl,
                &CliArgs {
                    observations: Some(false),
                    ..Default::default()
                }
            )
            .unwrap(),
            ["crawl", "--json"]
        );
        assert!(build_argv(CliCommandId::Version, &args).is_err());
        assert!(build_argv(CliCommandId::GeoTopics, &args).is_err());
    }

    #[test]
    fn crawl_argv_validates_url_and_budget() {
        let argv = build_argv(
            CliCommandId::Crawl,
            &CliArgs {
                start: Some("https://example.com/".into()),
                max_urls: Some(250),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "crawl",
                "--start",
                "https://example.com/",
                "--max-urls",
                "250",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::Crawl,
                &CliArgs {
                    start: Some("file:///etc/passwd".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::Crawl,
                &CliArgs {
                    max_urls: Some(0),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn arguments_are_rejected_for_read_only_commands() {
        let error = build_argv(
            CliCommandId::Doctor,
            &CliArgs {
                days: Some(7),
                ..CliArgs::default()
            },
        )
        .unwrap_err();
        assert_eq!(error.code(), "INVALID_ARGUMENT");
    }

    fn write_log(dir: &Path) -> String {
        let file = dir.join("access.log");
        std::fs::write(&file, "{\"request\":\"/\"}\n").unwrap();
        file.display().to_string()
    }

    #[test]
    fn logs_analyze_argv_carries_one_file_and_an_optional_bot() {
        let dir = tempfile::tempdir().unwrap();
        let file = write_log(dir.path());
        let argv = build_argv(
            CliCommandId::LogsAnalyze,
            &CliArgs {
                file: Some(file.clone()),
                bot: Some("GoogleBot".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "logs",
                "analyze",
                "--file",
                file.as_str(),
                "--bot",
                "googlebot",
                "--json"
            ]
        );

        // Empty bot means "all bots": no flag at all.
        for bot in [None, Some(String::new())] {
            let argv = build_argv(
                CliCommandId::LogsAnalyze,
                &CliArgs {
                    file: Some(file.clone()),
                    bot,
                    ..CliArgs::default()
                },
            )
            .unwrap();
            assert_eq!(
                argv,
                vec!["logs", "analyze", "--file", file.as_str(), "--json"]
            );
        }

        assert_eq!(
            build_argv(
                CliCommandId::LogsAnalyze,
                &CliArgs {
                    file: Some(file.clone()),
                    bot: Some("ahrefsbot".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert!(!CliCommandId::LogsAnalyze.requires_config());
        assert_eq!(CliCommandId::LogsAnalyze.write_kind(), WriteKind::None);
    }

    #[test]
    fn logs_analyze_rejects_unsafe_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let nested = root.join("nested");
        std::fs::create_dir(&nested).unwrap();
        for file in [
            "access.log".to_string(),
            root.join("*.log").display().to_string(),
            root.join("missing.log").display().to_string(),
            nested.display().to_string(),
            r"\\server\share\access.log".to_string(),
            r"\\.\PhysicalDrive0".to_string(),
            r"\\?\C:\tmp\access.log".to_string(),
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::LogsAnalyze,
                    &CliArgs {
                        file: Some(file.clone()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_PATH",
                "{file:?}"
            );
        }
        assert_eq!(
            build_argv(CliCommandId::LogsAnalyze, &CliArgs::default())
                .unwrap_err()
                .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn tasks_list_argv_is_filtered_and_bounded() {
        let argv = build_argv(
            CliCommandId::TasksList,
            &CliArgs {
                property: Some("sc-domain:example.com".into()),
                kind: Some("decay".into()),
                state: Some("in_progress".into()),
                limit: Some(50),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "tasks",
                "list",
                "--property",
                "sc-domain:example.com",
                "--kind",
                "decay",
                "--state",
                "in_progress",
                "--limit",
                "50",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(CliCommandId::TasksList, &CliArgs::default()).unwrap(),
            vec!["tasks", "list", "--json"]
        );
        for (field, args) in [
            (
                "limit 0",
                CliArgs {
                    limit: Some(0),
                    ..CliArgs::default()
                },
            ),
            (
                "limit 501",
                CliArgs {
                    limit: Some(501),
                    ..CliArgs::default()
                },
            ),
            (
                "state",
                CliArgs {
                    state: Some("done".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "kind",
                CliArgs {
                    kind: Some("x".repeat(65)),
                    ..CliArgs::default()
                },
            ),
            (
                "property",
                CliArgs {
                    property: Some("a b".into()),
                    ..CliArgs::default()
                },
            ),
        ] {
            assert_eq!(
                build_argv(CliCommandId::TasksList, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT",
                "{field}"
            );
        }
        assert!(CliCommandId::TasksList.requires_config());
        assert_eq!(CliCommandId::TasksList.write_kind(), WriteKind::None);
    }

    #[test]
    fn tasks_add_argv_encodes_a_bounded_payload_object() {
        let argv = build_argv(
            CliCommandId::TasksAdd,
            &CliArgs {
                kind: Some("decay".into()),
                url: Some("https://example.com/blog/post".into()),
                rule: Some("content-decay".into()),
                property: Some("sc-domain:example.com".into()),
                payload: Some(serde_json::json!({"months_stale": 16})),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "tasks",
                "add",
                "--kind",
                "decay",
                "--url",
                "https://example.com/blog/post",
                "--rule",
                "content-decay",
                "--property",
                "sc-domain:example.com",
                "--payload",
                "{\"months_stale\":16}",
                "--json"
            ]
        );

        // Site-relative findings are accepted; optional fields are omitted.
        let argv = build_argv(
            CliCommandId::TasksAdd,
            &CliArgs {
                kind: Some("finding".into()),
                url: Some("/blog/post".into()),
                rule: Some("soft-404".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "tasks",
                "add",
                "--kind",
                "finding",
                "--url",
                "/blog/post",
                "--rule",
                "soft-404",
                "--json"
            ]
        );
        assert_eq!(CliCommandId::TasksAdd.write_kind(), WriteKind::LocalState);

        for (field, args) in [
            (
                "relative url",
                CliArgs {
                    url: Some("blog/post".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "file url",
                CliArgs {
                    url: Some("file:///etc/passwd".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "protocol-relative",
                CliArgs {
                    url: Some("//example.com/x".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "kind",
                CliArgs {
                    kind: Some("bad\tkind".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "rule",
                CliArgs {
                    rule: Some("r".repeat(257)),
                    ..CliArgs::default()
                },
            ),
            (
                "payload array",
                CliArgs {
                    payload: Some(serde_json::json!([1, 2])),
                    ..CliArgs::default()
                },
            ),
        ] {
            let mut args = args;
            args.kind = args.kind.or_else(|| Some("decay".into()));
            args.url = args.url.or_else(|| Some("https://example.com/".into()));
            args.rule = args.rule.or_else(|| Some("content-decay".into()));
            assert_eq!(
                build_argv(CliCommandId::TasksAdd, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT",
                "{field}"
            );
        }

        let oversized = serde_json::json!({ "blob": "x".repeat(17 * 1024) });
        assert_eq!(
            build_argv(
                CliCommandId::TasksAdd,
                &CliArgs {
                    kind: Some("decay".into()),
                    url: Some("/blog/post".into()),
                    rule: Some("content-decay".into()),
                    payload: Some(oversized),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn tasks_update_argv_requires_a_positive_id_and_a_known_state() {
        let argv = build_argv(
            CliCommandId::TasksUpdate,
            &CliArgs {
                id: Some("42".into()),
                state: Some("verified".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec!["tasks", "update", "42", "--state", "verified", "--json"]
        );
        assert_eq!(
            CliCommandId::TasksUpdate.write_kind(),
            WriteKind::LocalState
        );

        for (field, args) in [
            (
                "zero",
                CliArgs {
                    id: Some("0".into()),
                    state: Some("open".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "negative",
                CliArgs {
                    id: Some("-1".into()),
                    state: Some("open".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "missing id",
                CliArgs {
                    state: Some("open".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "state",
                CliArgs {
                    id: Some("1".into()),
                    state: Some("closed".into()),
                    ..CliArgs::default()
                },
            ),
            (
                "missing state",
                CliArgs {
                    id: Some("1".into()),
                    ..CliArgs::default()
                },
            ),
        ] {
            assert_eq!(
                build_argv(CliCommandId::TasksUpdate, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT",
                "{field}"
            );
        }
    }

    #[test]
    fn backup_create_argv_takes_one_existing_directory() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().display().to_string();
        assert_eq!(
            build_argv(
                CliCommandId::BackupCreate,
                &CliArgs {
                    out: Some(out.clone()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["backup", "create", "--out", out.as_str(), "--json"]
        );
        assert_eq!(
            build_argv(
                CliCommandId::BackupCreate,
                &CliArgs {
                    out: Some(out.clone()),
                    force: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "backup",
                "create",
                "--out",
                out.as_str(),
                "--force",
                "--json"
            ]
        );
        // `force: false` is the default and adds no flag.
        assert_eq!(
            build_argv(
                CliCommandId::BackupCreate,
                &CliArgs {
                    out: Some(out.clone()),
                    force: Some(false),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["backup", "create", "--out", out.as_str(), "--json"]
        );
        assert_eq!(
            CliCommandId::BackupCreate.write_kind(),
            WriteKind::LocalState
        );

        let file = dir.path().join("archive.zip");
        std::fs::write(&file, "x").unwrap();
        for (field, out) in [
            ("relative", "backups".to_string()),
            ("missing", dir.path().join("missing").display().to_string()),
            ("file", file.display().to_string()),
            ("unc", r"\\server\share\backups".to_string()),
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::BackupCreate,
                    &CliArgs {
                        out: Some(out),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_PATH",
                "{field}"
            );
        }
    }

    #[test]
    fn backup_restore_argv_plans_without_a_token_and_applies_with_both() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("lv24-seo-backup.zip");
        std::fs::write(&archive, "PK\u{3}\u{4}").unwrap();
        let config = dir.path().join("seo.toml");
        let file = archive.display().to_string();
        let config_text = config.display().to_string();

        // Plan phase: no write opt-in and no token.
        assert_eq!(
            build_argv(
                CliCommandId::BackupRestore,
                &CliArgs {
                    file: Some(file.clone()),
                    config_path: Some(config_text.clone()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "backup",
                "restore",
                "--file",
                file.as_str(),
                "--config",
                config_text.as_str(),
                "--json"
            ]
        );

        // Apply phase: the explicit opt-in plus the plan token.
        assert_eq!(
            build_argv(
                CliCommandId::BackupRestore,
                &CliArgs {
                    file: Some(file.clone()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    confirm: Some("1700000000:abcdef0123".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "backup",
                "restore",
                "--file",
                file.as_str(),
                "--config",
                config_text.as_str(),
                "--allow-write",
                "--confirm",
                "1700000000:abcdef0123",
                "--json"
            ]
        );

        // `allowWrite=false` is the plan phase and adds no flag.
        assert_eq!(
            build_argv(
                CliCommandId::BackupRestore,
                &CliArgs {
                    file: Some(file.clone()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(false),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "backup",
                "restore",
                "--file",
                file.as_str(),
                "--config",
                config_text.as_str(),
                "--json"
            ]
        );

        // A token without the opt-in would ask the engine to apply silently.
        for args in [
            CliArgs {
                file: Some(file.clone()),
                config_path: Some(config_text.clone()),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
            CliArgs {
                file: Some(file.clone()),
                config_path: Some(config_text.clone()),
                allow_write: Some(false),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::BackupRestore, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }

        // Token charset stays narrow: no whitespace, control characters or
        // option-looking values.
        for token in ["", " ", "1700 000:abc", "1:abc\n", "-confirm"] {
            assert_eq!(
                build_argv(
                    CliCommandId::BackupRestore,
                    &CliArgs {
                        file: Some(file.clone()),
                        config_path: Some(config_text.clone()),
                        allow_write: Some(true),
                        confirm: Some(token.into()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{token:?}"
            );
        }

        // One existing local .zip only.
        let directory_named_zip = dir.path().join("folder.zip");
        std::fs::create_dir(&directory_named_zip).unwrap();
        for archive in [
            "backup.zip".to_string(),
            dir.path().join("missing.zip").display().to_string(),
            dir.path().join("backup.tar").display().to_string(),
            directory_named_zip.display().to_string(),
            dir.path().join("*.zip").display().to_string(),
            r"\\server\share\backup.zip".to_string(),
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::BackupRestore,
                    &CliArgs {
                        file: Some(archive.clone()),
                        config_path: Some(config_text.clone()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_PATH",
                "{archive:?}"
            );
        }
        assert_eq!(
            build_argv(
                CliCommandId::BackupRestore,
                &CliArgs {
                    file: Some(file.clone()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );

        assert!(CliCommandId::BackupRestore.requires_config());
        assert_eq!(
            CliCommandId::BackupRestore.write_kind(),
            WriteKind::LocalState
        );
    }

    #[test]
    fn portfolio_list_argv_takes_a_picked_root_and_a_bounded_limit() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().display().to_string();

        assert_eq!(
            build_argv(
                CliCommandId::PortfolioList,
                &CliArgs {
                    root: Some(root.clone()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["portfolio", "list", "--root", root.as_str(), "--json"]
        );
        assert_eq!(
            build_argv(
                CliCommandId::PortfolioList,
                &CliArgs {
                    root: Some(root.clone()),
                    limit: Some(25),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "portfolio",
                "list",
                "--root",
                root.as_str(),
                "--limit",
                "25",
                "--json"
            ]
        );

        for limit in [0, 51] {
            assert_eq!(
                build_argv(
                    CliCommandId::PortfolioList,
                    &CliArgs {
                        root: Some(root.clone()),
                        limit: Some(limit),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{limit}"
            );
        }

        let file = dir.path().join("seo.toml");
        std::fs::write(&file, "version = 1\n").unwrap();
        for root in [
            "projects".to_string(),
            dir.path().join("missing").display().to_string(),
            file.display().to_string(),
            r"\\server\share\projects".to_string(),
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::PortfolioList,
                    &CliArgs {
                        root: Some(root.clone()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_PATH",
                "{root:?}"
            );
        }
        assert_eq!(
            build_argv(CliCommandId::PortfolioList, &CliArgs::default())
                .unwrap_err()
                .code(),
            "INVALID_ARGUMENT"
        );

        // A read-only roll-up: no config, no local write.
        assert!(!CliCommandId::PortfolioList.requires_config());
        assert_eq!(CliCommandId::PortfolioList.write_kind(), WriteKind::None);
    }

    #[test]
    fn schedule_install_argv_sends_the_confirmed_write_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();

        // The engine owns the default cron for each kind and plans by default;
        // `--allow-write` is the confirmed opt-in that writes the host job.
        assert_eq!(
            build_argv(
                CliCommandId::ScheduleInstall,
                &CliArgs {
                    kind: Some("Weekly".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "schedule",
                "install",
                "--kind",
                "weekly",
                "--config",
                config_text.as_str(),
                "--allow-write",
                "--json"
            ]
        );

        assert_eq!(
            build_argv(
                CliCommandId::ScheduleInstall,
                &CliArgs {
                    kind: Some("daily".into()),
                    cron: Some("  0   7 * * * ".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "schedule",
                "install",
                "--kind",
                "daily",
                "--cron",
                "0 7 * * *",
                "--config",
                config_text.as_str(),
                "--allow-write",
                "--json"
            ]
        );

        for (field, args) in [
            (
                "kind",
                CliArgs {
                    kind: Some("monthly".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
            ),
            (
                "missing kind",
                CliArgs {
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
            ),
            (
                "cron",
                CliArgs {
                    kind: Some("weekly".into()),
                    cron: Some("0 6 * *".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
            ),
            (
                "missing config",
                CliArgs {
                    kind: Some("weekly".into()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
            ),
            (
                "confirm token",
                CliArgs {
                    kind: Some("weekly".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    confirm: Some("1700000000:abcdef".into()),
                    ..CliArgs::default()
                },
            ),
        ] {
            assert_eq!(
                build_argv(CliCommandId::ScheduleInstall, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT",
                "{field}"
            );
        }

        // The plan-only path must never reach the host scheduler: without the
        // confirmed opt-in the shell refuses before spawning the engine.
        for allow_write in [None, Some(false)] {
            assert_eq!(
                build_argv(
                    CliCommandId::ScheduleInstall,
                    &CliArgs {
                        kind: Some("weekly".into()),
                        config_path: Some(config_text.clone()),
                        allow_write,
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "CONFIRM_REQUIRED"
            );
        }

        // The preview stays read-only and never carries the write flag.
        let preview = build_argv(
            CliCommandId::SchedulePrint,
            &CliArgs {
                cron: Some("0 6 * * 1".into()),
                target: Some("windows".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert!(!preview.iter().any(|arg| arg == "--allow-write"));
        assert_eq!(
            build_argv(
                CliCommandId::SchedulePrint,
                &CliArgs {
                    cron: Some("0 6 * * 1".into()),
                    target: Some("windows".into()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );

        assert!(CliCommandId::ScheduleInstall.requires_config());
        assert_eq!(
            CliCommandId::ScheduleInstall.write_kind(),
            WriteKind::LocalState
        );
    }

    #[test]
    fn restore_portfolio_and_install_arguments_are_rejected_by_other_commands() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = [
            CliArgs {
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
            CliArgs {
                root: Some(dir.path().display().to_string()),
                ..CliArgs::default()
            },
        ];
        for command in [
            CliCommandId::Version,
            CliCommandId::Stats,
            CliCommandId::ReportWeekly,
            CliCommandId::Crawl,
            CliCommandId::Init,
            CliCommandId::SchedulePrint,
            CliCommandId::LogsAnalyze,
            CliCommandId::TasksList,
            CliCommandId::BackupCreate,
        ] {
            for args in &foreign {
                assert_eq!(
                    build_argv(command, args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }
    }

    #[test]
    fn insight_arguments_are_rejected_by_existing_commands() {
        for command in [
            CliCommandId::Stats,
            CliCommandId::Doctor,
            CliCommandId::Init,
        ] {
            let error = build_argv(
                command,
                &CliArgs {
                    file: Some(
                        std::env::temp_dir()
                            .join("access.log")
                            .display()
                            .to_string(),
                    ),
                    ..CliArgs::default()
                },
            )
            .unwrap_err();
            assert_eq!(error.code(), "INVALID_ARGUMENT", "{}", command.id());
        }
        assert_eq!(
            build_argv(
                CliCommandId::Stats,
                &CliArgs {
                    id: Some("1".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn invalid_periods_are_rejected() {
        for period in [
            "2026-11-07",
            "2026-02-30..2026-03-01",
            "2026-11-13..2026-11-07",
            "2026-1-01..2026-01-02",
        ] {
            let error = build_argv(
                CliCommandId::ReportDiff,
                &CliArgs {
                    base: Some(period.into()),
                    ..CliArgs::default()
                },
            )
            .unwrap_err();
            assert_eq!(error.code(), "INVALID_ARGUMENT", "{period}");
        }
    }

    #[test]
    fn envelope_parser_accepts_one_object_and_rejects_noise() {
        let value = parse_envelope(
            "\u{feff}{\"ok\":true,\"data\":{\"version\":\"0.4.0\"},\"meta\":{},\"warnings\":[]}",
        )
        .unwrap();
        assert_eq!(value["data"]["version"], "0.4.0");

        assert_eq!(parse_envelope("").unwrap_err().code(), "CLI_INVALID_JSON");
        assert_eq!(
            parse_envelope("not json").unwrap_err().code(),
            "CLI_INVALID_JSON"
        );
        assert_eq!(
            parse_envelope("{\"data\":{}}").unwrap_err().code(),
            "CLI_INVALID_ENVELOPE"
        );
        assert_eq!(
            parse_envelope("[]").unwrap_err().code(),
            "CLI_INVALID_ENVELOPE"
        );
    }

    #[test]
    fn auth_envelope_reader_accepts_the_extra_confirmation_document() {
        let output = "{\"ok\":true,\"data\":{\"provider\":\"gsc\"},\"meta\":{},\"warnings\":[]}\n\
                      {\"provider\":\"gsc\",\"stored\":true,\"source\":\"file\"}\n";
        assert_eq!(
            parse_envelope(output).unwrap_err().code(),
            "CLI_INVALID_JSON"
        );
        let envelope = parse_envelope_first(output).unwrap();
        assert_eq!(envelope["data"]["provider"], "gsc");
        assert_eq!(
            parse_envelope_first("not json").unwrap_err().code(),
            "CLI_INVALID_JSON"
        );
    }

    #[test]
    fn only_expected_environment_is_inherited() {
        assert!(is_inherited_env("PATH"));
        assert!(is_inherited_env("SystemRoot"));
        assert!(is_inherited_env("USERPROFILE"));
        assert!(is_inherited_env("LV24_SEO_GSC_TOKEN"));
        assert!(!is_inherited_env("AWS_SECRET_ACCESS_KEY"));
        assert!(!is_inherited_env("GITHUB_TOKEN"));
    }

    #[test]
    fn engine_command_always_carries_the_session_write_secret() {
        let location = EngineLocation {
            path: std::env::current_exe().unwrap(),
            source: "test".into(),
        };
        let secret = "0123456789abcdef".repeat(4);
        let argv = vec!["version".to_string(), "--json".to_string()];

        let command = build_command(&location, None, &argv, &secret).unwrap();
        let mut found = None;
        for (key, value) in command.as_std().get_envs() {
            if key == std::ffi::OsStr::new("LV24_SEO_WRITE_SECRET") {
                found = value;
            }
        }
        assert_eq!(found, Some(std::ffi::OsStr::new(&secret)));
        assert!(!secret.is_empty());
        assert!(!command
            .as_std()
            .get_args()
            .any(|arg| arg == std::ffi::OsStr::new(&secret)));

        assert_eq!(
            build_command(&location, None, &argv, "")
                .unwrap_err()
                .code(),
            "WRITE_SECRET"
        );
    }

    #[tokio::test]
    async fn the_write_secret_reaches_the_child_but_not_the_run_result() {
        use std::path::PathBuf;

        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("secret-present");
        let secret = "0123456789abcdef".repeat(4);

        #[cfg(windows)]
        let (shell, argv) = {
            let script = dir.path().join("fake-engine.cmd");
            std::fs::write(
                &script,
                "@echo off\r\nif \"%LV24_SEO_WRITE_SECRET%\"==\"\" exit /b 3\r\n\
                 > \"%~1\" echo ok\r\necho {\"ok\":true,\"data\":{},\"meta\":{},\"warnings\":[]}\r\n",
            )
            .unwrap();
            let shell = std::env::var_os("COMSPEC")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows\System32\cmd.exe"));
            (
                shell,
                vec![
                    "/C".to_string(),
                    script.display().to_string(),
                    marker.display().to_string(),
                ],
            )
        };
        #[cfg(unix)]
        let (shell, argv) = {
            let script = dir.path().join("fake-engine.sh");
            std::fs::write(
                &script,
                "#!/bin/sh\n[ -n \"$LV24_SEO_WRITE_SECRET\" ] || exit 3\n\
                 printf ok > \"$1\"\n\
                 printf '{\"ok\":true,\"data\":{},\"meta\":{},\"warnings\":[]}'\n",
            )
            .unwrap();
            (
                PathBuf::from("/bin/sh"),
                vec![script.display().to_string(), marker.display().to_string()],
            )
        };

        let location = EngineLocation {
            path: shell,
            source: "test".into(),
        };
        let mut command = build_command(&location, None, &argv, &secret).unwrap();
        let child = command.spawn().unwrap();
        let result = supervise(
            child,
            CliCommandId::SitemapSubmit,
            None,
            Duration::from_secs(10),
            Instant::now(),
            None,
        )
        .await
        .unwrap();

        assert!(marker.is_file(), "the child did not see the write secret");
        assert_eq!(result.exit_code, Some(0), "{:?}", result.stderr);
        assert!(result.envelope.get("ok").and_then(Value::as_bool) == Some(true));
        let serialized = serde_json::to_string(&result).unwrap();
        assert!(!serialized.contains(&secret), "{serialized}");
        assert!(!result.stderr.contains(&secret), "{}", result.stderr);
    }

    #[test]
    fn linux_keyring_environment_survives_the_allow_list() {
        // Secret Service lives on the session bus and resolves sockets under
        // XDG_RUNTIME_DIR; TMPDIR is used by the keyring crate for its socket.
        for key in [
            "DBUS_SESSION_BUS_ADDRESS",
            "XDG_RUNTIME_DIR",
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_CACHE_HOME",
            "TMPDIR",
        ] {
            assert!(is_inherited_env(key), "{key} must reach the engine");
        }
        // The list stays minimal: unrelated credentials are still dropped.
        assert!(!is_inherited_env("SSH_AUTH_SOCK"));
        assert!(!is_inherited_env("NPM_TOKEN"));
    }

    #[test]
    fn auth_set_argv_uses_stdin_and_never_carries_the_secret() {
        let argv = build_argv(
            CliCommandId::AuthSet,
            &CliArgs {
                provider: Some("gsc".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec!["auth", "set", "--provider", "gsc", "--stdin", "--json"]
        );
        assert!(!argv.iter().any(|value| value.contains("secret")));
        assert!(!argv.iter().any(|value| value == "token"));
    }

    #[test]
    fn auth_providers_are_allow_listed() {
        for provider in AUTH_PROVIDERS {
            assert_eq!(
                normalize_auth_provider(provider).unwrap(),
                provider.to_string()
            );
        }
        assert_eq!(
            normalize_auth_provider("GitHub").unwrap_err().code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::AuthSet,
                &CliArgs {
                    provider: Some("unknown".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn auth_logout_argv_is_json_only() {
        let argv = build_argv(
            CliCommandId::AuthLogout,
            &CliArgs {
                provider: Some("telegram".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec!["auth", "logout", "--provider", "telegram", "--json"]
        );
    }

    #[test]
    fn auth_login_argv_covers_google_and_yandex_flows() {
        let google = build_argv(
            CliCommandId::AuthLogin,
            &CliArgs {
                provider: Some("gsc".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(google, vec!["auth", "login", "--provider", "gsc", "--json"]);

        let google_port = build_argv(
            CliCommandId::AuthLogin,
            &CliArgs {
                provider: Some("gsc".into()),
                no_browser: Some(true),
                port: Some(0),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            google_port,
            vec![
                "auth",
                "login",
                "--provider",
                "gsc",
                "--no-browser",
                "--port",
                "0",
                "--json"
            ]
        );

        let yandex_url = build_argv(
            CliCommandId::AuthLogin,
            &CliArgs {
                provider: Some("yandex".into()),
                url_only: Some(true),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            yandex_url,
            vec![
                "auth",
                "login",
                "--provider",
                "yandex",
                "--url-only",
                "--json"
            ]
        );

        let metrika_code = build_argv(
            CliCommandId::AuthLogin,
            &CliArgs {
                provider: Some("metrika".into()),
                code: Some("  abc123  ".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            metrika_code,
            vec![
                "auth",
                "login",
                "--provider",
                "metrika",
                "--code",
                "abc123",
                "--json"
            ]
        );

        // The connector changes provider state in the engine, not local files;
        // the shell never asks for a write opt-in and never cancels it.
        assert!(CliCommandId::AuthLogin.requires_config());
        assert_eq!(CliCommandId::AuthLogin.write_kind(), WriteKind::None);
        assert!(CliCommandId::AuthLogin.timeout() >= Duration::from_secs(180));
        assert!(!CliCommandId::AuthLogin.cancellable());
    }

    #[test]
    fn auth_login_rejects_invalid_provider_port_and_flow_combinations() {
        let args = |provider: &str| CliArgs {
            provider: Some(provider.into()),
            ..CliArgs::default()
        };
        let error = |args: &CliArgs| build_argv(CliCommandId::AuthLogin, args).unwrap_err();

        assert_eq!(error(&CliArgs::default()).code(), "INVALID_ARGUMENT");
        for provider in ["bing", "crux", "psi", "smtp", "telegram", "unknown", ""] {
            assert_eq!(
                error(&args(provider)).code(),
                "INVALID_ARGUMENT",
                "{provider}"
            );
        }

        let mut out_of_range = args("gsc");
        out_of_range.port = Some(70_000);
        assert_eq!(error(&out_of_range).code(), "INVALID_ARGUMENT");

        let mut yandex_port = args("yandex");
        yandex_port.port = Some(0);
        assert_eq!(error(&yandex_port).code(), "INVALID_ARGUMENT");

        let mut metrika_port = args("metrika");
        metrika_port.port = Some(8080);
        assert_eq!(error(&metrika_port).code(), "INVALID_ARGUMENT");

        let mut gsc_url_only = args("gsc");
        gsc_url_only.url_only = Some(true);
        assert_eq!(error(&gsc_url_only).code(), "INVALID_ARGUMENT");

        let mut url_only_with_code = args("yandex");
        url_only_with_code.url_only = Some(true);
        url_only_with_code.code = Some("abc123".into());
        assert_eq!(error(&url_only_with_code).code(), "INVALID_ARGUMENT");

        for code in ["", "   ", "abc def", "abc\n123"] {
            let mut invalid_code = args("metrika");
            invalid_code.code = Some(code.into());
            assert_eq!(error(&invalid_code).code(), "INVALID_ARGUMENT", "{code:?}");
        }

        let mut write_flag = args("gsc");
        write_flag.allow_write = Some(true);
        assert_eq!(error(&write_flag).code(), "INVALID_ARGUMENT");

        let mut confirm = args("gsc");
        confirm.confirm = Some("1700000000:deadbeef".into());
        assert_eq!(error(&confirm).code(), "INVALID_ARGUMENT");

        let mut days = args("gsc");
        days.days = Some(7);
        assert_eq!(error(&days).code(), "INVALID_ARGUMENT");

        let mut config = args("gsc");
        config.config_path = Some("C:\\ws\\seo.toml".into());
        assert_eq!(error(&config).code(), "INVALID_ARGUMENT");
    }

    #[test]
    fn oauth_login_fields_are_rejected_for_other_commands() {
        for command in [
            CliCommandId::Stats,
            CliCommandId::Doctor,
            CliCommandId::AuthStatus,
            CliCommandId::AuthSet,
            CliCommandId::Crawl,
        ] {
            for args in [
                CliArgs {
                    no_browser: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    port: Some(0),
                    ..CliArgs::default()
                },
                CliArgs {
                    code: Some("abc".into()),
                    ..CliArgs::default()
                },
                CliArgs {
                    url_only: Some(true),
                    ..CliArgs::default()
                },
            ] {
                assert_eq!(
                    build_argv(command, &args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }
    }

    #[tokio::test]
    async fn stdin_helper_writes_the_secret_to_the_child_pipe() {
        let mut command = if cfg!(windows) {
            let mut command = Command::new("cmd");
            command.args(["/C", "more"]);
            command
        } else {
            Command::new("cat")
        };
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        write_stdin(&mut child, b"dummy-secret-for-test")
            .await
            .unwrap();
        let output = child.wait_with_output().await.unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(stdout.contains("dummy-secret-for-test"));
    }

    #[test]
    fn report_weekly_argv_appends_a_validated_out_directory() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("reports");
        let argv = build_argv(
            CliCommandId::ReportWeekly,
            &CliArgs {
                out: Some(out.display().to_string()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "report".to_string(),
                "weekly".to_string(),
                "--days".to_string(),
                "7".to_string(),
                "--lag-days".to_string(),
                "2".to_string(),
                "--out".to_string(),
                out.display().to_string(),
                "--json".to_string(),
            ]
        );

        assert_eq!(
            build_argv(
                CliCommandId::ReportWeekly,
                &CliArgs {
                    out: Some("relative/reports".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_PATH"
        );
    }

    #[test]
    fn out_is_rejected_by_every_other_command() {
        for command in [
            CliCommandId::Version,
            CliCommandId::Stats,
            CliCommandId::ConfigShow,
            CliCommandId::Doctor,
            CliCommandId::Properties,
            CliCommandId::AuthStatus,
            CliCommandId::ReportDiff,
            CliCommandId::Crawl,
        ] {
            let error = build_argv(
                command,
                &CliArgs {
                    out: Some(std::env::temp_dir().join("reports").display().to_string()),
                    ..CliArgs::default()
                },
            )
            .unwrap_err();
            assert_eq!(error.code(), "INVALID_ARGUMENT", "{}", command.id());
        }
        for command in [CliCommandId::AuthSet, CliCommandId::AuthLogout] {
            let error = build_argv(
                command,
                &CliArgs {
                    provider: Some("gsc".into()),
                    out: Some(std::env::temp_dir().join("reports").display().to_string()),
                    ..CliArgs::default()
                },
            )
            .unwrap_err();
            assert_eq!(error.code(), "INVALID_ARGUMENT", "{}", command.id());
        }
    }

    fn hanging_command() -> Command {
        #[cfg(windows)]
        {
            let mut command = Command::new("ping");
            command.args(["-n", "30", "127.0.0.1"]);
            command
        }
        #[cfg(not(windows))]
        {
            let mut command = Command::new("sleep");
            command.arg("30");
            command
        }
    }

    /// A synthetic sidecar: it lives long enough to be killed on purpose.
    fn synthetic_child() -> tokio::process::Child {
        let mut command = hanging_command();
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        command.spawn().unwrap()
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn the_registry_tracks_and_forgets_engine_pids() {
        let _serial = process_test_guard();
        let registry = ChildRegistry::default();
        let first = registry.track(4242);
        let second = registry.track(4243);
        assert_eq!(registry.tracked(), vec![4242, 4243]);
        drop(first);
        assert_eq!(registry.tracked(), vec![4243]);
        drop(second);
        assert!(registry.tracked().is_empty());

        // The same guard protects the process-wide registry used by real runs.
        let mut child = synthetic_child();
        let pid = child.id().unwrap();
        {
            let tracked = track_engine_child(pid);
            assert_eq!(tracked.pid, pid);
            assert!(tracked_engine_pids().contains(&pid));
        }
        assert!(!tracked_engine_pids().contains(&pid));
        let _ = child.start_kill();
        let _ = child.wait().await;
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn a_recycled_pid_with_a_foreign_image_is_not_killed() {
        let _serial = process_test_guard();
        let registry = ChildRegistry::default();
        let mut unrelated = synthetic_child();
        let pid = unrelated.id().unwrap();
        let guard = registry.track(pid);

        let killed = stop_children(&registry, Duration::from_secs(2))
            .await
            .unwrap();

        // SEC-08: the tracked PID no longer names an engine sidecar, so it is
        // released instead of signalled.
        assert_eq!(killed, 0);
        assert!(registry.tracked().is_empty());
        assert!(
            process_alive(pid).await,
            "a foreign image must survive a stale PID entry"
        );

        let _ = unrelated.start_kill();
        let _ = unrelated.wait().await;
        drop(guard);
    }

    /// Serializes the tests that create an engine-named executable, fork it and
    /// signal it by PID. A concurrent fork can inherit a copy's write handle
    /// (ETXTBSY) and a parallel kill test can observe a recycled PID.
    static PROCESS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn process_test_guard() -> std::sync::MutexGuard<'static, ()> {
        PROCESS_TEST_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A temp dir on the same filesystem as `/bin/sleep`, so the executable can
    /// be hard-linked instead of copied.
    fn engine_test_dir() -> tempfile::TempDir {
        #[cfg(unix)]
        {
            if let Ok(dir) = tempfile::Builder::new()
                .prefix("lv24-engine-")
                .tempdir_in("/var/tmp")
            {
                return dir;
            }
        }
        tempfile::tempdir().unwrap()
    }

    /// A real executable whose image name matches the engine's, so the identity
    /// check accepts it and the kill path is exercised. `None` means the test
    /// cannot be set up on this filesystem (the caller skips instead of falling
    /// back to a copy that races with parallel forks).
    fn engine_named_child(dir: &Path) -> Option<tokio::process::Child> {
        let exe = dir.join(crate::paths::engine_exe_name());
        let mut command = {
            #[cfg(windows)]
            {
                let root =
                    std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
                std::fs::copy(Path::new(&root).join("System32").join("ping.exe"), &exe).ok()?;
                let mut command = Command::new(&exe);
                command.args(["-n", "30", "127.0.0.1"]);
                command
            }
            #[cfg(unix)]
            {
                // Hard-link, never copy: a fresh copy has an open write handle,
                // and a concurrent fork inherits it, so `exec` fails with
                // ETXTBSY ("text file busy").
                std::fs::hard_link("/bin/sleep", &exe).ok()?;
                let mut command = Command::new(&exe);
                command.arg("30");
                // Production spawns the engine as a process-group leader
                // (`build_command`), so the test child must be one too: a
                // group kill on a non-leader is a silent no-op on Linux.
                command.process_group(0);
                command
            }
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn an_engine_named_tracked_child_is_stopped() {
        let _serial = process_test_guard();
        let dir = engine_test_dir();
        let registry = ChildRegistry::default();
        let Some(mut tracked) = engine_named_child(dir.path()) else {
            eprintln!(
                "skipping an_engine_named_tracked_child_is_stopped: cannot hard-link /bin/sleep \
                 into {} (cross-device temp dir)",
                dir.path().display()
            );
            return;
        };
        let pid = tracked.id().unwrap();
        // `spawn` returns before the child has necessarily exec'd: until then
        // `/proc/<pid>/exe` (and the image name) still points at the test
        // binary. Wait for the real image, then assert the name the platform
        // actually reports.
        wait_for_engine_image(pid).await;
        let image = process_image_name(pid).await.expect("image name");
        assert_eq!(
            Path::new(&image)
                .file_name()
                .and_then(|value| value.to_str()),
            Some(crate::paths::engine_exe_name()),
            "unexpected image {image}"
        );
        let guard = registry.track(pid);

        let killed = stop_children(&registry, Duration::from_secs(5))
            .await
            .unwrap();

        assert_eq!(killed, 1, "image was {image}");
        assert!(!process_alive(pid).await);

        let _ = tracked.wait().await;
        drop(guard);
    }

    /// Polls until the child reports the engine image (exec has completed).
    async fn wait_for_engine_image(pid: u32) {
        for _ in 0..300 {
            if is_engine_sidecar(pid).await {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("child {pid} never reported the engine image");
    }

    #[cfg(unix)]
    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn a_timeout_kills_the_grandchild_too() {
        let _serial = process_test_guard();
        let mut command = Command::new("sh");
        command
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .process_group(0);
        let mut child = command.spawn().unwrap();
        let grandchild: u32 = {
            use tokio::io::AsyncBufReadExt;
            let stdout = child.stdout.take().unwrap();
            let mut lines = tokio::io::BufReader::new(stdout).lines();
            lines
                .next_line()
                .await
                .unwrap()
                .unwrap()
                .trim()
                .parse()
                .unwrap()
        };
        assert!(process_alive(grandchild).await);

        kill_child_tree(&mut child).await;

        // SIGKILL delivery is asynchronous and the grandchild may still be a
        // zombie while init reaps it: poll instead of a single check.
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if !process_alive(grandchild).await {
                return;
            }
            if Instant::now() >= deadline {
                // PID reuse guard: only fail when the live process is still the
                // `sleep` we started, not an unrelated process that took the PID.
                let image = process_image_name(grandchild).await.unwrap_or_default();
                let name = Path::new(&image)
                    .file_name()
                    .and_then(|value| value.to_str())
                    .unwrap_or("");
                assert!(
                    !name.eq_ignore_ascii_case("sleep"),
                    "the interpreter started by the bootloader must not survive a timeout \
                     (pid {grandchild}, image {image})"
                );
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    #[test]
    fn previews_never_carry_a_credential() {
        let redacted = preview(r#"auth set failed: token = "sk-live-123" at line 3"#);
        assert!(!redacted.contains("sk-live-123"), "{redacted}");
        assert!(redacted.contains("***"), "{redacted}");
    }

    #[tokio::test]
    async fn engine_stderr_is_redacted_before_it_reaches_the_webview() {
        // A real child, so the test covers the whole `supervise` path: the
        // envelope on stdout and the token the engine quoted on stderr.
        let _dir = tempfile::tempdir().unwrap();
        #[cfg(windows)]
        let mut command = {
            // `cmd` would echo the backslashes of an escaped JSON argument, so
            // the envelope is read from a file instead of `echo`.
            let envelope = _dir.path().join("envelope.json");
            std::fs::write(&envelope, r#"{"ok":true}"#).unwrap();
            let mut command = Command::new("cmd");
            command.args([
                "/C",
                &format!("type {}&echo token=sk-live-123 1>&2", envelope.display()),
            ]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("sh");
            command.args([
                "-c",
                r#"printf '{"ok":true}'; printf 'token=sk-live-123\n' >&2"#,
            ]);
            command
        };
        command
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = command.spawn().unwrap();

        let result = supervise(
            child,
            CliCommandId::Version,
            None,
            Duration::from_secs(10),
            Instant::now(),
            None,
        )
        .await
        .unwrap();

        assert!(!result.stderr.contains("sk-live-123"), "{}", result.stderr);
        assert!(result.stderr.contains("***"), "{}", result.stderr);
    }

    #[tokio::test]
    async fn an_empty_registry_stops_nothing() {
        let registry = ChildRegistry::default();
        assert_eq!(
            stop_children(&registry, Duration::from_secs(1))
                .await
                .unwrap(),
            0
        );
    }

    #[test]
    fn run_ids_are_bounded_ascii_keys_and_duplicates_are_refused() {
        let registry = RunRegistry::default();
        let guard = registry.begin("run-1").unwrap();
        let duplicate = registry
            .begin("run-1")
            .err()
            .expect("a duplicate run id must fail");
        assert_eq!(duplicate.code(), "RUN_ALREADY_ACTIVE");
        drop(guard);
        // The guard removed the entry: the same id can be used again.
        let guard = registry.begin("run-1").unwrap();
        drop(guard);

        let long = "x".repeat(MAX_RUN_ID_LEN + 1);
        for bad in ["", " ", "has space", "a/b", "a.b", long.as_str()] {
            let error = registry
                .begin(bad)
                .err()
                .unwrap_or_else(|| panic!("run id {bad:?} must be rejected"));
            assert_eq!(error.code(), "INVALID_ARGUMENT", "{bad:?}");
        }
        for good in ["run-1", "run_2", "0f3a9c1e-6a4b-4c1e-9f2d-7b8c9d0e1f2a"] {
            let guard = registry.begin(good).unwrap();
            drop(guard);
        }
    }

    #[test]
    fn a_finished_run_cannot_be_cancelled_and_double_cancel_is_false() {
        let registry = RunRegistry::default();

        // Finished before any cancel: refused, so the webview must not claim a
        // cancellation for a run that already produced its result.
        let finished = registry.begin("run-finished").unwrap();
        finished.mark_finished();
        assert!(matches!(
            registry.request_cancel("run-finished"),
            CancelRequest::Refused
        ));
        drop(finished);

        // Unknown or removed id: refused.
        assert!(matches!(
            registry.request_cancel("run-missing"),
            CancelRequest::Refused
        ));

        // First cancel wins, the second is refused.
        let active = registry.begin("run-active").unwrap();
        assert!(matches!(
            registry.request_cancel("run-active"),
            CancelRequest::Accepted { pid: None }
        ));
        assert!(matches!(
            registry.request_cancel("run-active"),
            CancelRequest::Refused
        ));
        // A cancel that arrived before the spawn is remembered.
        assert!(active.attach(4242));
        drop(active);
    }

    #[tokio::test]
    async fn cancel_run_rejects_invalid_ids_and_reports_an_unknown_run_as_false() {
        assert_eq!(
            cancel_run("bad id").await.unwrap_err().code(),
            "INVALID_ARGUMENT"
        );
        assert!(!cancel_run("run-that-does-not-exist").await.unwrap());
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn a_cancelled_run_never_kills_an_unrelated_pid() {
        let _serial = process_test_guard();
        let registry = RunRegistry::default();
        let mut unrelated = synthetic_child();
        let pid = unrelated.id().unwrap();
        let guard = registry.begin("run-foreign").unwrap();
        guard.attach(pid);

        let CancelRequest::Accepted { pid: Some(tracked) } = registry.request_cancel("run-foreign")
        else {
            panic!("an active run must accept the first cancel");
        };
        assert_eq!(tracked, pid);
        assert!(
            !cancel_engine_process(tracked).await,
            "a foreign image is not an engine kill"
        );

        // SEC-08: the PID no longer names an engine sidecar, so it survives.
        assert!(
            process_alive(pid).await,
            "a foreign image must survive a run cancel"
        );

        guard.mark_finished();
        drop(guard);
        let _ = unrelated.start_kill();
        let _ = unrelated.wait().await;
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn a_tracked_dev_engine_child_is_cancelled_with_a_non_engine_image() {
        let _serial = process_test_guard();
        let mut child = synthetic_child();
        let pid = child.id().unwrap();
        // A development engine (`LV24_SEO_BIN`) may be a Python interpreter,
        // not `lv24-seo`; the exact child registration is what makes it ours.
        let tracked = track_engine_child(pid);
        assert!(cancel_engine_process(pid).await);
        assert!(!process_alive(pid).await);
        let _ = child.wait().await;
        drop(tracked);
    }

    #[tokio::test]
    #[allow(clippy::await_holding_lock)] // the guard is the point: one forking test at a time
    async fn a_cancelled_run_kills_its_exact_engine_child() {
        let _serial = process_test_guard();
        let dir = engine_test_dir();
        let Some(mut child) = engine_named_child(dir.path()) else {
            eprintln!(
                "skipping a_cancelled_run_kills_its_exact_engine_child: cannot hard-link /bin/sleep \
                 into {} (cross-device temp dir)",
                dir.path().display()
            );
            return;
        };
        let pid = child.id().unwrap();
        wait_for_engine_image(pid).await;

        let registry = RunRegistry::default();
        let guard = registry.begin("run-engine").unwrap();
        guard.attach(pid);
        let CancelRequest::Accepted { pid: Some(tracked) } = registry.request_cancel("run-engine")
        else {
            panic!("an active run must accept the first cancel");
        };
        assert_eq!(tracked, pid);
        assert!(
            cancel_engine_process(tracked).await,
            "the exact engine child must be killed"
        );

        assert!(!process_alive(pid).await);
        let _ = child.wait().await;
        drop(guard);
    }

    #[tokio::test]
    async fn the_timeout_covers_the_stdin_write_and_the_process_wait() {
        let started = Instant::now();
        let mut command = hanging_command();
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let child = command.spawn().unwrap();
        let error = supervise(
            child,
            CliCommandId::AuthSet,
            Some(b"dummy-secret"),
            Duration::from_millis(200),
            started,
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code(), "CLI_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn timeouts_match_the_contract() {
        assert_eq!(CliCommandId::Stats.timeout(), Duration::from_secs(120));
        assert_eq!(
            CliCommandId::ReportWeekly.timeout(),
            Duration::from_secs(120)
        );
        assert_eq!(CliCommandId::Crawl.timeout(), Duration::from_secs(600));
        assert_eq!(CliCommandId::Doctor.timeout(), Duration::from_secs(30));
        assert_eq!(CliCommandId::Version.timeout(), Duration::from_secs(30));
        assert_eq!(CliCommandId::Init.timeout(), Duration::from_secs(60));
        assert_eq!(
            CliCommandId::SchedulePrint.timeout(),
            Duration::from_secs(30)
        );
        assert_eq!(CliCommandId::LogsAnalyze.timeout(), Duration::from_secs(60));
        assert_eq!(CliCommandId::TasksList.timeout(), Duration::from_secs(60));
        assert_eq!(CliCommandId::TasksAdd.timeout(), Duration::from_secs(60));
        assert_eq!(CliCommandId::TasksUpdate.timeout(), Duration::from_secs(60));
        assert_eq!(
            CliCommandId::BackupCreate.timeout(),
            Duration::from_secs(120)
        );
        assert_eq!(
            CliCommandId::BackupRestore.timeout(),
            Duration::from_secs(300)
        );
        assert_eq!(
            CliCommandId::PortfolioList.timeout(),
            Duration::from_secs(60)
        );
        assert_eq!(
            CliCommandId::ScheduleInstall.timeout(),
            Duration::from_secs(60)
        );
        assert_eq!(
            CliCommandId::SitemapSubmit.timeout(),
            Duration::from_secs(120)
        );
        assert_eq!(
            CliCommandId::IndexNowSubmit.timeout(),
            Duration::from_secs(120)
        );
        assert_eq!(CliCommandId::BingSubmit.timeout(), Duration::from_secs(120));
        for id in [
            CliCommandId::BingSitemaps,
            CliCommandId::BingIssues,
            CliCommandId::BingQuota,
        ] {
            assert_eq!(id.timeout(), Duration::from_secs(60), "{}", id.id());
        }
    }

    #[test]
    fn only_long_local_jobs_are_cancellable() {
        for id in [
            CliCommandId::Crawl,
            CliCommandId::ReportWeekly,
            CliCommandId::LogsAnalyze,
            CliCommandId::BackupCreate,
            CliCommandId::BackupRestore,
            CliCommandId::ScheduleInstall,
        ] {
            assert!(id.cancellable(), "{}", id.id());
        }
        for id in [
            CliCommandId::Version,
            CliCommandId::Stats,
            CliCommandId::ConfigShow,
            CliCommandId::Doctor,
            CliCommandId::Properties,
            CliCommandId::AuthStatus,
            CliCommandId::ReportDiff,
            CliCommandId::Init,
            CliCommandId::SchedulePrint,
            CliCommandId::TasksList,
            CliCommandId::TasksAdd,
            CliCommandId::TasksUpdate,
            CliCommandId::PortfolioList,
            CliCommandId::AuthSet,
            CliCommandId::AuthLogout,
            CliCommandId::SitemapSubmit,
            CliCommandId::IndexNowSubmit,
            CliCommandId::BingSubmit,
            CliCommandId::BingSitemaps,
            CliCommandId::BingIssues,
            CliCommandId::BingQuota,
        ] {
            assert!(!id.cancellable(), "{}", id.id());
        }
    }

    fn init_args(dir: &Path) -> CliArgs {
        CliArgs {
            property: Some("https://example.com".into()),
            config_path: Some(dir.join("seo.toml").display().to_string()),
            data_dir: Some(dir.join("data").display().to_string()),
            ..CliArgs::default()
        }
    }

    #[test]
    fn init_argv_is_fixed_and_always_json() {
        let dir = tempfile::tempdir().unwrap();
        let args = init_args(dir.path());
        let config = args.config_path.clone().unwrap();
        let data_dir = args.data_dir.clone().unwrap();
        let argv = build_argv(CliCommandId::Init, &args).unwrap();
        assert_eq!(
            argv.iter().map(String::as_str).collect::<Vec<_>>(),
            vec![
                "init",
                "--property",
                "https://example.com",
                "--config",
                config.as_str(),
                "--data-dir",
                data_dir.as_str(),
                "--json",
            ]
        );
        assert_eq!(CliCommandId::Init.write_kind(), WriteKind::LocalState);
    }

    #[test]
    fn init_property_accepts_urls_properties_and_bare_hosts() {
        let dir = tempfile::tempdir().unwrap();
        for (raw, expected) in [
            ("https://example.com/", "https://example.com/"),
            ("sc-domain:Example.COM", "sc-domain:example.com"),
            ("example.com/", "https://example.com"),
        ] {
            let mut args = init_args(dir.path());
            args.property = Some(raw.into());
            let argv = build_argv(CliCommandId::Init, &args).unwrap();
            assert_eq!(argv[2], expected, "{raw}");
        }
        for raw in [
            "",
            "not a host",
            "https://",
            "sc-domain:",
            "ftp://example.com",
            "example.com/path",
        ] {
            let mut args = init_args(dir.path());
            args.property = Some(raw.into());
            assert_eq!(
                build_argv(CliCommandId::Init, &args).unwrap_err().code(),
                "INVALID_ARGUMENT",
                "{raw:?}"
            );
        }
    }

    #[test]
    fn init_requires_every_argument() {
        let dir = tempfile::tempdir().unwrap();
        let base = init_args(dir.path());
        for args in [
            CliArgs {
                property: None,
                ..base.clone()
            },
            CliArgs {
                config_path: None,
                ..base.clone()
            },
            CliArgs {
                data_dir: None,
                ..base.clone()
            },
            CliArgs {
                cron: Some("0 6 * * 1".into()),
                ..base.clone()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::Init, &args).unwrap_err().code(),
                "INVALID_ARGUMENT"
            );
        }
    }

    #[test]
    fn init_rejects_relative_network_device_and_non_toml_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();

        for config in [
            "relative/seo.toml".to_string(),
            root.join("seo.json").display().to_string(),
            root.join("missing").join("seo.toml").display().to_string(),
            root.join("..").join("seo.toml").display().to_string(),
            r"\\server\share\seo.toml".to_string(),
            r"\\.\PhysicalDrive0\seo.toml".to_string(),
            r"\\?\C:\tmp\seo.toml".to_string(),
        ] {
            let mut args = init_args(root);
            args.config_path = Some(config.clone());
            assert_eq!(
                build_argv(CliCommandId::Init, &args).unwrap_err().code(),
                "INVALID_PATH",
                "{config:?}"
            );
        }

        for data_dir in [
            "data".to_string(),
            root.join("missing").join("data").display().to_string(),
            r"\\server\share\data".to_string(),
        ] {
            let mut args = init_args(root);
            args.data_dir = Some(data_dir.clone());
            assert_eq!(
                build_argv(CliCommandId::Init, &args).unwrap_err().code(),
                "INVALID_PATH",
                "{data_dir:?}"
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn init_rejects_reserved_windows_names() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["CON.toml", "NUL.toml", "COM1.toml", "LPT9.toml"] {
            let mut args = init_args(dir.path());
            args.config_path = Some(dir.path().join(name).display().to_string());
            assert_eq!(
                build_argv(CliCommandId::Init, &args).unwrap_err().code(),
                "INVALID_PATH",
                "{name}"
            );
        }
        let mut args = init_args(dir.path());
        args.data_dir = Some(dir.path().join("NUL").display().to_string());
        assert_eq!(
            build_argv(CliCommandId::Init, &args).unwrap_err().code(),
            "INVALID_PATH"
        );
    }

    #[test]
    fn schedule_print_argv_normalizes_cron_and_target() {
        let argv = build_argv(
            CliCommandId::SchedulePrint,
            &CliArgs {
                cron: Some("  0   6 * * 1 ".into()),
                target: Some("Windows".into()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv,
            vec![
                "schedule",
                "print",
                "--cron",
                "0 6 * * 1",
                "--target",
                "windows",
                "--json"
            ]
        );

        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();
        let argv = build_argv(
            CliCommandId::SchedulePrint,
            &CliArgs {
                cron: Some("0 6 * * 1".into()),
                target: Some("systemd".into()),
                config_path: Some(config_text.clone()),
                ..CliArgs::default()
            },
        )
        .unwrap();
        assert_eq!(
            argv.iter().map(String::as_str).collect::<Vec<_>>(),
            vec![
                "schedule",
                "print",
                "--cron",
                "0 6 * * 1",
                "--target",
                "systemd",
                "--config",
                config_text.as_str(),
                "--json",
            ]
        );
    }

    #[test]
    fn schedule_print_rejects_bad_cron_and_target() {
        let long = "*".repeat(129);
        for cron in [
            "",
            "0 6 * *",
            "0 6 * * 1 2",
            "0 6 * * 1; rm -rf /",
            "0 6 * * $(id)",
            "0 6 * * 1\0",
            long.as_str(),
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::SchedulePrint,
                    &CliArgs {
                        cron: Some(cron.into()),
                        target: Some("cron".into()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{cron:?}"
            );
        }
        for target in ["", "launchd", "cron;rm", "task scheduler"] {
            assert_eq!(
                build_argv(
                    CliCommandId::SchedulePrint,
                    &CliArgs {
                        cron: Some("0 6 * * 1".into()),
                        target: Some(target.into()),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{target:?}"
            );
        }
        for args in [
            CliArgs {
                target: Some("cron".into()),
                ..CliArgs::default()
            },
            CliArgs {
                cron: Some("0 6 * * 1".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::SchedulePrint, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }
    }

    #[test]
    fn init_and_schedule_arguments_are_rejected_by_other_commands() {
        let config = std::env::temp_dir().join("seo.toml").display().to_string();
        let data_dir = std::env::temp_dir().join("data").display().to_string();
        let foreign = [
            CliArgs {
                property: Some("https://example.com".into()),
                ..CliArgs::default()
            },
            CliArgs {
                cron: Some("0 6 * * 1".into()),
                target: Some("cron".into()),
                ..CliArgs::default()
            },
            CliArgs {
                config_path: Some(config),
                ..CliArgs::default()
            },
            CliArgs {
                data_dir: Some(data_dir),
                ..CliArgs::default()
            },
        ];
        for command in [
            CliCommandId::Version,
            CliCommandId::Stats,
            CliCommandId::ConfigShow,
            CliCommandId::Doctor,
            CliCommandId::Properties,
            CliCommandId::AuthStatus,
            CliCommandId::ReportWeekly,
            CliCommandId::ReportDiff,
            CliCommandId::Crawl,
        ] {
            for args in &foreign {
                assert_eq!(
                    build_argv(command, args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }
    }

    #[test]
    fn sitemap_submit_argv_plans_then_applies_for_bing() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();
        let plan = |url: Option<&str>| CliArgs {
            provider: Some("bing".into()),
            url: url.map(str::to_string),
            config_path: Some(config_text.clone()),
            // The engine requires the explicit opt-in to mint the plan token.
            allow_write: Some(true),
            ..CliArgs::default()
        };

        // Default sitemap URL: the engine resolves {project.base_url}/sitemap.xml.
        assert_eq!(
            build_argv(CliCommandId::SitemapSubmit, &plan(None)).unwrap(),
            vec![
                "sitemap",
                "submit",
                "--provider",
                "bing",
                "--config",
                config_text.as_str(),
                "--allow-write",
                "--json"
            ]
        );

        // Explicit sitemap URL and a case-insensitive provider.
        let explicit = CliArgs {
            provider: Some("Bing".into()),
            url: Some("https://example.com/sitemap.xml".into()),
            config_path: Some(config_text.clone()),
            allow_write: Some(true),
            ..CliArgs::default()
        };
        assert_eq!(
            build_argv(CliCommandId::SitemapSubmit, &explicit).unwrap(),
            vec![
                "sitemap",
                "submit",
                "--provider",
                "bing",
                "--config",
                config_text.as_str(),
                "--url",
                "https://example.com/sitemap.xml",
                "--allow-write",
                "--json"
            ]
        );

        // Apply: both the opt-in and the reviewed plan token.
        let apply = CliArgs {
            provider: Some("bing".into()),
            url: Some("https://example.com/sitemap.xml".into()),
            config_path: Some(config_text.clone()),
            allow_write: Some(true),
            confirm: Some("1700000000:abcdef0123".into()),
            ..CliArgs::default()
        };
        assert_eq!(
            build_argv(CliCommandId::SitemapSubmit, &apply).unwrap(),
            vec![
                "sitemap",
                "submit",
                "--provider",
                "bing",
                "--config",
                config_text.as_str(),
                "--url",
                "https://example.com/sitemap.xml",
                "--allow-write",
                "--confirm",
                "1700000000:abcdef0123",
                "--json"
            ]
        );

        // A plan without the opt-in is refused; a token alone is refused too.
        for args in [
            CliArgs {
                provider: Some("bing".into()),
                config_path: Some(config_text.clone()),
                allow_write: Some(false),
                ..CliArgs::default()
            },
            CliArgs {
                provider: Some("bing".into()),
                config_path: Some(config_text.clone()),
                ..CliArgs::default()
            },
            CliArgs {
                provider: Some("bing".into()),
                config_path: Some(config_text.clone()),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::SitemapSubmit, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }

        // Only Bing is accepted; the token and sitemap URL stay narrow.
        for provider in ["", "gsc", "yandex"] {
            assert_eq!(
                build_argv(
                    CliCommandId::SitemapSubmit,
                    &CliArgs {
                        provider: Some(provider.into()),
                        config_path: Some(config_text.clone()),
                        allow_write: Some(true),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{provider:?}"
            );
        }
        for url in [
            "sitemap.xml",
            "ftp://example.com/sitemap.xml",
            "https:///sitemap.xml",
            "https://user@example.com/sitemap.xml",
            "https://example.com/a b.xml",
        ] {
            assert_eq!(
                build_argv(
                    CliCommandId::SitemapSubmit,
                    &CliArgs {
                        provider: Some("bing".into()),
                        url: Some(url.into()),
                        config_path: Some(config_text.clone()),
                        allow_write: Some(true),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{url:?}"
            );
        }
        // `--sitemap-url` belongs to IndexNow and is rejected here, as is any
        // unrelated report argument.
        assert_eq!(
            build_argv(
                CliCommandId::SitemapSubmit,
                &CliArgs {
                    provider: Some("bing".into()),
                    sitemap_url: Some("https://example.com/sitemap.xml".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::SitemapSubmit,
                &CliArgs {
                    provider: Some("bing".into()),
                    days: Some(7),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert!(CliCommandId::SitemapSubmit.requires_config());
        assert_eq!(
            CliCommandId::SitemapSubmit.write_kind(),
            WriteKind::ProviderState
        );
    }

    #[test]
    fn indexnow_submit_argv_reads_the_sitemap_then_applies() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();
        let plan = |sitemap_url: Option<&str>| CliArgs {
            sitemap_url: sitemap_url.map(str::to_string),
            config_path: Some(config_text.clone()),
            allow_write: Some(true),
            ..CliArgs::default()
        };

        assert_eq!(
            build_argv(CliCommandId::IndexNowSubmit, &plan(None)).unwrap(),
            vec![
                "indexnow",
                "submit",
                "--from-sitemap",
                "--config",
                config_text.as_str(),
                "--allow-write",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::IndexNowSubmit,
                &plan(Some("https://example.com/sitemap.xml"))
            )
            .unwrap(),
            vec![
                "indexnow",
                "submit",
                "--from-sitemap",
                "--config",
                config_text.as_str(),
                "--sitemap-url",
                "https://example.com/sitemap.xml",
                "--allow-write",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::IndexNowSubmit,
                &CliArgs {
                    sitemap_url: Some("https://example.com/sitemap.xml".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    confirm: Some("1700000000:abcdef0123".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "indexnow",
                "submit",
                "--from-sitemap",
                "--config",
                config_text.as_str(),
                "--sitemap-url",
                "https://example.com/sitemap.xml",
                "--allow-write",
                "--confirm",
                "1700000000:abcdef0123",
                "--json"
            ]
        );

        // IndexNow derives its host from the sitemap and takes no provider or
        // per-URL list; both are rejected instead of ignored. A plan without
        // the opt-in and a token without the opt-in are refused.
        for args in [
            CliArgs {
                provider: Some("bing".into()),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                url: Some("https://example.com/".into()),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                sitemap_url: Some("https://example.com/sitemap.xml".into()),
                config_path: Some(config_text.clone()),
                ..CliArgs::default()
            },
            CliArgs {
                sitemap_url: Some("https://example.com/sitemap.xml".into()),
                config_path: Some(config_text.clone()),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::IndexNowSubmit, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }
        for url in ["sitemap.xml", "ftp://example.com/sitemap.xml", "https://"] {
            assert_eq!(
                build_argv(
                    CliCommandId::IndexNowSubmit,
                    &CliArgs {
                        sitemap_url: Some(url.into()),
                        config_path: Some(config_text.clone()),
                        allow_write: Some(true),
                        ..CliArgs::default()
                    }
                )
                .unwrap_err()
                .code(),
                "INVALID_ARGUMENT",
                "{url:?}"
            );
        }
        // A sitemap URL must not silently appear on commands that cannot use it.
        assert_eq!(
            build_argv(
                CliCommandId::Stats,
                &CliArgs {
                    sitemap_url: Some("https://example.com/sitemap.xml".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert!(CliCommandId::IndexNowSubmit.requires_config());
        assert_eq!(
            CliCommandId::IndexNowSubmit.write_kind(),
            WriteKind::ProviderState
        );
    }

    #[test]
    fn bing_submit_argv_plans_urls_then_applies() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();
        let urls = vec![
            "https://example.com/a".to_string(),
            "https://example.com/b".to_string(),
        ];

        // Plan with repeated --url entries. The engine requires the write
        // opt-in even to mint the reviewed token.
        assert_eq!(
            build_argv(
                CliCommandId::BingSubmit,
                &CliArgs {
                    urls: Some(urls.clone()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "bing",
                "submit",
                "--config",
                config_text.as_str(),
                "--url",
                "https://example.com/a",
                "--url",
                "https://example.com/b",
                "--allow-write",
                "--json"
            ]
        );

        // Plan from the shared sitemap. `provider` is accepted for UI symmetry
        // and must be Bing, but the command group never emits `--provider`.
        assert_eq!(
            build_argv(
                CliCommandId::BingSubmit,
                &CliArgs {
                    provider: Some("Bing".into()),
                    from_sitemap: Some(true),
                    sitemap_url: Some("https://example.com/sitemap.xml".into()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "bing",
                "submit",
                "--config",
                config_text.as_str(),
                "--from-sitemap",
                "--sitemap-url",
                "https://example.com/sitemap.xml",
                "--allow-write",
                "--json"
            ]
        );

        // Apply: the reviewed token is appended after the opt-in.
        assert_eq!(
            build_argv(
                CliCommandId::BingSubmit,
                &CliArgs {
                    urls: Some(urls.clone()),
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    confirm: Some("1700000000:abcdef0123".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "bing",
                "submit",
                "--config",
                config_text.as_str(),
                "--url",
                "https://example.com/a",
                "--url",
                "https://example.com/b",
                "--allow-write",
                "--confirm",
                "1700000000:abcdef0123",
                "--json"
            ]
        );

        // A plan without a source, a relative URL, a single `url` field, a
        // sitemap URL without fromSitemap, a non-Bing provider, a missing
        // opt-in and a token without the opt-in are all refused.
        for args in [
            CliArgs {
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                urls: Some(vec!["sitemap.xml".into()]),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                url: Some("https://example.com/a".into()),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                sitemap_url: Some("https://example.com/sitemap.xml".into()),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                provider: Some("gsc".into()),
                urls: Some(urls.clone()),
                config_path: Some(config_text.clone()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                urls: Some(urls.clone()),
                config_path: Some(config_text.clone()),
                ..CliArgs::default()
            },
            CliArgs {
                urls: Some(urls.clone()),
                config_path: Some(config_text.clone()),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::BingSubmit, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }

        // The per-URL list must not be silently ignored by another command.
        assert_eq!(
            build_argv(
                CliCommandId::Stats,
                &CliArgs {
                    urls: Some(urls),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert!(CliCommandId::BingSubmit.requires_config());
        assert_eq!(
            CliCommandId::BingSubmit.write_kind(),
            WriteKind::ProviderState
        );
    }

    #[test]
    fn bing_read_only_commands_are_config_only() {
        let dir = tempfile::tempdir().unwrap();
        let config = dir.path().join("seo.toml");
        let config_text = config.display().to_string();

        for (command, subcommand) in [
            (CliCommandId::BingSitemaps, "sitemaps"),
            (CliCommandId::BingIssues, "issues"),
            (CliCommandId::BingQuota, "quota"),
        ] {
            assert_eq!(
                build_argv(
                    command,
                    &CliArgs {
                        config_path: Some(config_text.clone()),
                        ..CliArgs::default()
                    }
                )
                .unwrap(),
                vec![
                    "bing",
                    subcommand,
                    "--config",
                    config_text.as_str(),
                    "--json"
                ],
                "{}",
                command.id()
            );
            assert!(command.requires_config(), "{}", command.id());
            assert_eq!(command.write_kind(), WriteKind::None, "{}", command.id());

            // Read-only views reject write flags and indexing arguments.
            for args in [
                CliArgs {
                    config_path: Some(config_text.clone()),
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    config_path: Some(config_text.clone()),
                    sitemap_url: Some("https://example.com/sitemap.xml".into()),
                    ..CliArgs::default()
                },
                CliArgs {
                    config_path: Some(config_text.clone()),
                    urls: Some(vec!["https://example.com/a".into()]),
                    ..CliArgs::default()
                },
            ] {
                assert_eq!(
                    build_argv(command, &args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }
    }

    #[test]
    fn recovery_reads_are_strictly_allow_listed() {
        let command = CliCommandId::IndexingWriteAttempts;
        assert_eq!(
            build_argv(
                command,
                &CliArgs {
                    id: Some("42".into()),
                    limit: Some(50),
                    offset: Some(100),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "indexing",
                "write-attempts",
                "--attempt-id",
                "42",
                "--limit",
                "50",
                "--offset",
                "100",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(CliCommandId::ReportDeliveryAttempts, &CliArgs::default()).unwrap(),
            vec![
                "report",
                "delivery-attempts",
                "--include-resolved",
                "--json"
            ]
        );
        for cmd in [command, CliCommandId::ReportDeliveryAttempts] {
            assert!(cmd.requires_config());
            assert_eq!(cmd.write_kind(), WriteKind::None);
            for args in [
                CliArgs {
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    confirm: Some("token".into()),
                    ..CliArgs::default()
                },
                CliArgs {
                    limit: Some(501),
                    ..CliArgs::default()
                },
                CliArgs {
                    offset: Some(1_000_001),
                    ..CliArgs::default()
                },
                CliArgs {
                    live: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    query: Some("unexpected".into()),
                    ..CliArgs::default()
                },
            ] {
                assert_eq!(
                    build_argv(cmd, &args).unwrap_err().code(),
                    "INVALID_ARGUMENT"
                );
            }
        }
        for id in ["0", "-1", "--allow-write", "1.2", "9223372036854775808"] {
            assert!(build_argv(
                command,
                &CliArgs {
                    id: Some(id.into()),
                    ..CliArgs::default()
                }
            )
            .is_err());
        }
        assert!(build_argv(
            CliCommandId::ReportDeliveryAttempts,
            &CliArgs {
                id: Some("1".into()),
                ..CliArgs::default()
            }
        )
        .is_err());
        for id in [
            "indexing_resume_attempt",
            "indexing_reconcile_item",
            "report_reconcile_delivery",
        ] {
            assert!(CliCommandId::parse(id).is_err());
        }
    }

    #[test]
    fn indexing_status_and_history_are_read_only() {
        assert_eq!(
            build_argv(CliCommandId::IndexingStatus, &CliArgs::default()).unwrap(),
            vec!["indexing", "status", "--provider", "all", "--json"]
        );
        assert_eq!(
            build_argv(
                CliCommandId::IndexingStatus,
                &CliArgs {
                    provider: Some("GSC".into()),
                    limit: Some(50),
                    live: Some(true),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "indexing",
                "status",
                "--provider",
                "gsc",
                "--limit",
                "50",
                "--live",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::IndexingHistory,
                &CliArgs {
                    limit: Some(30),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["indexing", "history", "--limit", "30", "--json"]
        );
        assert_eq!(
            build_argv(CliCommandId::IndexingHistory, &CliArgs::default()).unwrap(),
            vec!["indexing", "history", "--json"]
        );

        for command in [CliCommandId::IndexingStatus, CliCommandId::IndexingHistory] {
            assert!(command.requires_config(), "{}", command.id());
            assert_eq!(command.write_kind(), WriteKind::None, "{}", command.id());
            assert!(!command.cancellable(), "{}", command.id());
            // The card is read-only: a write opt-in or token never reaches it.
            for args in [
                CliArgs {
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    confirm: Some("1700000000:abcdef".into()),
                    ..CliArgs::default()
                },
            ] {
                assert_eq!(
                    build_argv(command, &args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }

        // Unknown providers, out-of-range limits and cross-command fields are
        // refused before the engine is spawned.
        for args in [
            CliArgs {
                provider: Some("metrika".into()),
                ..CliArgs::default()
            },
            CliArgs {
                limit: Some(0),
                ..CliArgs::default()
            },
            CliArgs {
                limit: Some(1_001),
                ..CliArgs::default()
            },
            CliArgs {
                kind: Some("indexing".into()),
                ..CliArgs::default()
            },
            CliArgs {
                target: Some("windows".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::IndexingStatus, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }
        assert_eq!(
            build_argv(
                CliCommandId::IndexingHistory,
                &CliArgs {
                    provider: Some("bing".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::IndexingHistory,
                &CliArgs {
                    limit: Some(0),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }

    #[test]
    fn schedule_status_is_read_only_and_kind_aware() {
        assert_eq!(
            build_argv(
                CliCommandId::ScheduleStatus,
                &CliArgs {
                    kind: Some("indexing".into()),
                    target: Some("windows".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["schedule", "status", "--kind", "indexing", "--target", "windows", "--json"]
        );
        // The target is optional; the engine picks the host default.
        assert_eq!(
            build_argv(
                CliCommandId::ScheduleStatus,
                &CliArgs {
                    kind: Some("Indexing".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["schedule", "status", "--kind", "indexing", "--json"]
        );
        assert!(CliCommandId::ScheduleStatus.requires_config());
        assert_eq!(CliCommandId::ScheduleStatus.write_kind(), WriteKind::None);
        assert!(!CliCommandId::ScheduleStatus.cancellable());

        // Kind is required; unknown kinds/targets and every write or foreign
        // field are refused.
        for args in [
            CliArgs::default(),
            CliArgs {
                kind: Some("hourly".into()),
                ..CliArgs::default()
            },
            CliArgs {
                kind: Some("indexing".into()),
                target: Some("launchd".into()),
                ..CliArgs::default()
            },
            CliArgs {
                kind: Some("indexing".into()),
                limit: Some(30),
                ..CliArgs::default()
            },
            CliArgs {
                kind: Some("indexing".into()),
                allow_write: Some(true),
                ..CliArgs::default()
            },
            CliArgs {
                kind: Some("indexing".into()),
                confirm: Some("1700000000:abcdef".into()),
                ..CliArgs::default()
            },
        ] {
            assert_eq!(
                build_argv(CliCommandId::ScheduleStatus, &args)
                    .unwrap_err()
                    .code(),
                "INVALID_ARGUMENT"
            );
        }
    }

    #[test]
    fn guarded_recovery_is_local_and_exact() {
        let args = CliArgs {
            job_id: Some(7),
            job_request_sha256: Some("a".repeat(64)),
            ..Default::default()
        };
        let cmd = CliCommandId::JobRecoverFailed;
        assert_eq!(
            build_argv(cmd, &args).unwrap(),
            vec![
                "job".to_string(),
                "recover-failed".into(),
                "7".into(),
                "--request-sha256".into(),
                "a".repeat(64),
                "--confirm-local-interrupted".into(),
                "--json".into()
            ]
        );
        assert_eq!(cmd.write_kind(), WriteKind::LocalState);
        assert!(cmd.requires_config());
        assert!(!cmd.cancellable());
        assert!(build_argv(CliCommandId::JobRecoverInspect, &args).is_err());
        assert!(build_argv(
            cmd,
            &CliArgs {
                job_request_sha256: Some("A".repeat(64)),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            cmd,
            &CliArgs {
                job_request_sha256: None,
                ..args
            }
        )
        .is_err());
    }

    #[test]
    fn recovery_inspection_is_read_only_and_bounded() {
        let args = CliArgs {
            job_id: Some(7),
            ..Default::default()
        };
        let cmd = CliCommandId::JobRecoverInspect;
        assert_eq!(
            build_argv(cmd, &args).unwrap(),
            ["job", "recover-inspect", "7", "--json"]
        );
        assert!(cmd.requires_config());
        assert_eq!(cmd.write_kind(), CliCommandId::JobStatus.write_kind());
        assert!(build_argv(
            cmd,
            &CliArgs {
                allow_write: Some(true),
                ..args.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            cmd,
            &CliArgs {
                job_id: Some(0),
                ..Default::default()
            }
        )
        .is_err());
    }

    #[test]
    fn managed_job_argv_is_exact_and_bounded() {
        let a = CliArgs {
            job_id: Some(7),
            job_start_url: Some("https://example.com/".into()),
            job_max_urls: Some(20),
            ..Default::default()
        };
        assert_eq!(
            build_argv(CliCommandId::JobRun, &a).unwrap(),
            [
                "job",
                "run",
                "7",
                "--start",
                "https://example.com/",
                "--max-urls",
                "20",
                "--allow-network",
                "--json"
            ]
        );
        assert!(!CliCommandId::JobRun.cancellable());
        for c in [
            CliCommandId::JobStart,
            CliCommandId::JobRun,
            CliCommandId::JobCancel,
        ] {
            assert_eq!(c.write_kind(), WriteKind::LocalState);
            assert!(c.requires_config());
        }
        assert!(build_argv(CliCommandId::JobStart, &a).is_err());
        assert!(build_argv(CliCommandId::Crawl, &a).is_err());
        assert!(build_argv(
            CliCommandId::JobRun,
            &CliArgs {
                job_max_urls: Some(1001),
                ..a.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            CliCommandId::JobRun,
            &CliArgs {
                job_start_url: Some("https://user@example.com/".into()),
                ..a.clone()
            }
        )
        .is_err());
        assert!(build_argv(
            CliCommandId::JobRun,
            &CliArgs {
                allow_write: Some(true),
                ..a
            }
        )
        .is_err());
        let list = CliArgs {
            job_limit: Some(25),
            job_before_id: Some(8),
            ..Default::default()
        };
        assert_eq!(
            build_argv(CliCommandId::JobList, &list).unwrap(),
            ["job", "list", "--limit", "25", "--before-id", "8", "--json"]
        );
        assert!(build_argv(
            CliCommandId::JobList,
            &CliArgs {
                job_limit: Some(201),
                ..list
            }
        )
        .is_err());
        for c in [CliCommandId::JobStatus, CliCommandId::JobCancel] {
            assert!(build_argv(
                c,
                &CliArgs {
                    job_id: Some(0),
                    ..Default::default()
                }
            )
            .is_err());
            assert!(build_argv(
                c,
                &CliArgs {
                    job_id: Some(9_007_199_254_740_992),
                    ..Default::default()
                }
            )
            .is_err());
        }
    }

    #[test]
    fn only_local_state_commands_write() {
        for command in [
            CliCommandId::Init,
            CliCommandId::TasksAdd,
            CliCommandId::TasksUpdate,
            CliCommandId::BackupCreate,
            CliCommandId::BackupRestore,
            CliCommandId::ScheduleInstall,
        ] {
            assert_eq!(
                command.write_kind(),
                WriteKind::LocalState,
                "{}",
                command.id()
            );
        }
        for command in [
            CliCommandId::SitemapSubmit,
            CliCommandId::IndexNowSubmit,
            CliCommandId::BingSubmit,
        ] {
            assert_eq!(
                command.write_kind(),
                WriteKind::ProviderState,
                "{}",
                command.id()
            );
        }
        for command in [
            CliCommandId::Version,
            CliCommandId::Stats,
            CliCommandId::ConfigShow,
            CliCommandId::Doctor,
            CliCommandId::Properties,
            CliCommandId::AuthStatus,
            CliCommandId::ReportWeekly,
            CliCommandId::ReportDiff,
            CliCommandId::Crawl,
            CliCommandId::SchedulePrint,
            CliCommandId::LogsAnalyze,
            CliCommandId::TasksList,
            CliCommandId::PortfolioList,
            CliCommandId::AuthSet,
            CliCommandId::AuthLogout,
            CliCommandId::BingSitemaps,
            CliCommandId::BingIssues,
            CliCommandId::BingQuota,
            CliCommandId::IndexingStatus,
            CliCommandId::IndexingHistory,
            CliCommandId::IndexingWriteAttempts,
            CliCommandId::ReportDeliveryAttempts,
            CliCommandId::ScheduleStatus,
        ] {
            assert_eq!(command.write_kind(), WriteKind::None, "{}", command.id());
        }
    }

    #[test]
    fn diagnostics_argv_is_allow_listed_and_read_only() {
        // Google: one URL inspection and the sitemap list.
        assert_eq!(
            build_argv(
                CliCommandId::GscInspect,
                &CliArgs {
                    url: Some("https://example.com/page".into()),
                    language: Some("en-US".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "gsc",
                "inspect",
                "--url",
                "https://example.com/page",
                "--language",
                "en-US",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::GscSitemaps,
                &CliArgs {
                    sitemap_index: Some("https://example.com/sitemap.xml".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "gsc",
                "sitemaps",
                "--sitemap-index",
                "https://example.com/sitemap.xml",
                "--json"
            ]
        );

        // Yandex: date window, sitemap paging and recrawl queue.
        assert_eq!(
            build_argv(
                CliCommandId::YandexIndexing,
                &CliArgs {
                    date_from: Some("2026-11-01".into()),
                    date_to: Some("2026-11-15".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "yandex",
                "indexing",
                "--date-from",
                "2026-11-01",
                "--date-to",
                "2026-11-15",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::YandexSitemaps,
                &CliArgs {
                    parent_id: Some("123".into()),
                    limit: Some(50),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "yandex",
                "sitemaps",
                "--parent-id",
                "123",
                "--limit",
                "50",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::YandexQueue,
                &CliArgs {
                    limit: Some(10),
                    offset: Some(20),
                    date_from: Some("2026-11-01".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "yandex",
                "queue",
                "--limit",
                "10",
                "--offset",
                "20",
                "--date-from",
                "2026-11-01",
                "--json"
            ]
        );

        // Bing: fixed stats reads, one URL/domain target and one join.
        for (command, subcommand) in [
            (CliCommandId::BingPages, "pages"),
            (CliCommandId::BingTraffic, "traffic"),
            (CliCommandId::BingCrawl, "crawl"),
        ] {
            assert_eq!(
                build_argv(command, &CliArgs::default()).unwrap(),
                vec!["bing", subcommand, "--json"]
            );
        }
        assert_eq!(
            build_argv(
                CliCommandId::BingUrlinfo,
                &CliArgs {
                    url: Some("domain:Example.com".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec!["bing", "urlinfo", "--url", "domain:example.com", "--json"]
        );
        assert_eq!(
            build_argv(
                CliCommandId::BingJoins,
                &CliArgs {
                    query: Some("seo tools".into()),
                    page: Some("https://example.com/page".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "bing",
                "joins",
                "--query",
                "seo tools",
                "--page",
                "https://example.com/page",
                "--json"
            ]
        );

        // Metrika: shared window, optional limit and bytime grouping.
        assert_eq!(
            build_argv(
                CliCommandId::MetrikaPages,
                &CliArgs {
                    days: Some(28),
                    lag_days: Some(3),
                    limit: Some(50),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "metrika",
                "pages",
                "--days",
                "28",
                "--lag-days",
                "3",
                "--limit",
                "50",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::MetrikaBytime,
                &CliArgs {
                    group: Some("Week".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "metrika",
                "bytime",
                "--days",
                "7",
                "--lag-days",
                "2",
                "--group",
                "week",
                "--json"
            ]
        );

        // CWV: lab audits with repeated categories and one history target.
        assert_eq!(
            build_argv(
                CliCommandId::CwvAudits,
                &CliArgs {
                    url: Some("https://example.com/".into()),
                    strategy: Some("desktop".into()),
                    category: Some(vec!["seo".into(), "performance".into(), "seo".into()]),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "cwv",
                "audits",
                "--url",
                "https://example.com/",
                "--strategy",
                "desktop",
                "--category",
                "seo",
                "--category",
                "performance",
                "--json"
            ]
        );
        assert_eq!(
            build_argv(
                CliCommandId::CwvHistory,
                &CliArgs {
                    origin: Some("https://example.com".into()),
                    device: Some("phone".into()),
                    weeks: Some(12),
                    ..CliArgs::default()
                }
            )
            .unwrap(),
            vec![
                "cwv",
                "history",
                "--origin",
                "https://example.com",
                "--device",
                "phone",
                "--weeks",
                "12",
                "--json"
            ]
        );
    }

    #[test]
    fn diagnostics_reject_unknown_values_cross_command_args_and_writes() {
        for command in [
            CliCommandId::GscInspect,
            CliCommandId::GscSitemaps,
            CliCommandId::YandexIndexing,
            CliCommandId::YandexSitemaps,
            CliCommandId::YandexQueue,
            CliCommandId::BingPages,
            CliCommandId::BingTraffic,
            CliCommandId::BingCrawl,
            CliCommandId::BingUrlinfo,
            CliCommandId::BingJoins,
            CliCommandId::MetrikaPages,
            CliCommandId::MetrikaGoals,
            CliCommandId::MetrikaDevices,
            CliCommandId::MetrikaCountries,
            CliCommandId::MetrikaEngagement,
            CliCommandId::MetrikaBytime,
            CliCommandId::CwvAudits,
            CliCommandId::CwvHistory,
        ] {
            assert!(command.is_diagnostics(), "{}", command.id());
            assert!(command.requires_config(), "{}", command.id());
            assert_eq!(command.write_kind(), WriteKind::None, "{}", command.id());
            assert!(!command.cancellable(), "{}", command.id());
            // A write flag or token never reaches a diagnostics command.
            for args in [
                CliArgs {
                    allow_write: Some(true),
                    ..CliArgs::default()
                },
                CliArgs {
                    confirm: Some("1700000000:abcdef".into()),
                    ..CliArgs::default()
                },
            ] {
                assert_eq!(
                    build_argv(command, &args).unwrap_err().code(),
                    "INVALID_ARGUMENT",
                    "{}",
                    command.id()
                );
            }
        }

        // Unknown enum values are refused before the engine is spawned.
        assert_eq!(
            build_argv(
                CliCommandId::MetrikaBytime,
                &CliArgs {
                    group: Some("quarter".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::CwvAudits,
                &CliArgs {
                    url: Some("https://example.com/".into()),
                    strategy: Some("tablet".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::CwvHistory,
                &CliArgs {
                    origin: Some("https://example.com".into()),
                    device: Some("mobile".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
        assert_eq!(
            build_argv(
                CliCommandId::CwvAudits,
                &CliArgs {
                    url: Some("https://example.com/".into()),
                    category: Some(vec!["pwa".into()]),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );

        // Cross-command fields are rejected, not silently ignored.
        for (command, args) in [
            (
                CliCommandId::BingPages,
                CliArgs {
                    days: Some(7),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::MetrikaEngagement,
                CliArgs {
                    limit: Some(10),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::MetrikaPages,
                CliArgs {
                    limit: Some(501),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::CwvAudits,
                CliArgs {
                    url: Some("https://example.com/".into()),
                    weeks: Some(4),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::YandexSitemaps,
                CliArgs {
                    id: Some("1".into()),
                    parent_id: Some("2".into()),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::YandexQueue,
                CliArgs {
                    id: Some("1".into()),
                    limit: Some(10),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::CwvHistory,
                CliArgs {
                    url: Some("https://example.com/".into()),
                    origin: Some("https://example.com".into()),
                    ..CliArgs::default()
                },
            ),
            (CliCommandId::BingJoins, CliArgs::default()),
            (
                CliCommandId::GscInspect,
                CliArgs {
                    url: Some("file:///etc/passwd".into()),
                    ..CliArgs::default()
                },
            ),
            (
                CliCommandId::CwvHistory,
                CliArgs {
                    origin: Some("https://example.com".into()),
                    weeks: Some(41),
                    ..CliArgs::default()
                },
            ),
        ] {
            assert_eq!(
                build_argv(command, &args).unwrap_err().code(),
                "INVALID_ARGUMENT",
                "{}",
                command.id()
            );
        }

        // An older command cannot smuggle a diagnostics field through.
        assert_eq!(
            build_argv(
                CliCommandId::Stats,
                &CliArgs {
                    language: Some("en-US".into()),
                    ..CliArgs::default()
                }
            )
            .unwrap_err()
            .code(),
            "INVALID_ARGUMENT"
        );
    }
}
