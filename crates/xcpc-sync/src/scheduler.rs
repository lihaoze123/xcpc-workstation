use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use xcpc_plugin::{
    CredentialStore, HostContext, HttpClient, OjAccountSync, OjContest, OjContext, OjPluginClient,
    OjSample, OjSubmissionsBatch, OjSummarySync, PluginCapability, PluginManager, SandboxLimits,
    SystemKeyringStore, UreqHttpClient,
};

use crate::config::SyncConfig;
use crate::db::{CachedProblemMeta, SyncDb};
use crate::error::Result;
use crate::now_rfc3339_utc;

const CURSOR_KV_KEY: &str = "sync_cursor";
const MAX_SYNC_CONCURRENCY: usize = 4;

/// Options controlling a sync run.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOptions {
    /// Sync only a single platform ID when `Some`; otherwise sync all enabled configured `oj_source` plugins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    /// When `true`, ignore any stored incremental cursor and perform a full sync.
    #[serde(default)]
    pub full: bool,
}

fn default_sync_status() -> String {
    "ok".to_owned()
}

/// Per-platform outcome in a [`SyncReport`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlatformSyncReport {
    pub platform: String,
    pub handle: String,
    pub ok: bool,
    /// Structured per-platform status: `"ok" | "partial_needs_login" | "error"`.
    #[serde(default = "default_sync_status")]
    pub status: String,
    /// `true` when the platform requires web/cookie login to sync full submission records.
    #[serde(default)]
    pub needs_login: bool,
    /// Optional structured reason explaining a degraded/partial sync (e.g. `"login_required"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub account_synced: bool,
    pub summary_synced: bool,
    pub submissions_synced: usize,
    pub rating_history_synced: usize,
    pub contests_synced: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Aggregated result of a [`SyncEngine::sync`] invocation (serializable for CLI `--json` and GUI Toast).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncReport {
    pub synced_at: String,
    pub platforms: Vec<PlatformSyncReport>,
}

/// Result of resolving an external OJ problem URL via enabled `oj_source` plugins and `oj_sync.db`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedProblemUrl {
    pub platform: String,
    pub problem_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contest_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem_index: Option<String>,
    pub url: String,
    pub suggested_slug: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_rating: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normalized_rating: Option<i64>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub statement_md: Option<String>,
    #[serde(default)]
    pub samples: Vec<OjSample>,
}

/// Schedules enabled `oj_source` plugins and persists their output into `<dataDir>/oj_sync.db`.
pub struct SyncEngine {
    data_dir: PathBuf,
    http_client: Arc<dyn HttpClient>,
    credentials: Arc<dyn CredentialStore>,
}

struct FetchedPlatformData {
    handle_switched: bool,
    supports_web_login: bool,
    has_login_auth: bool,
    account: Option<OjAccountSync>,
    summary: Option<OjSummarySync>,
    submissions_batch: Option<OjSubmissionsBatch>,
    contests: Option<Vec<OjContest>>,
}

enum FetchedPlatform {
    VerifyFailed { message: String },
    Synced(Box<FetchedPlatformData>),
}

struct ContestFetchOutcome {
    platform_id: String,
    handle: String,
    result: Result<Option<Vec<OjContest>>>,
}

impl SyncEngine {
    pub fn new(
        data_dir: impl Into<PathBuf>,
        http_client: Arc<dyn HttpClient>,
        credentials: Arc<dyn CredentialStore>,
    ) -> Self {
        Self {
            data_dir: data_dir.into(),
            http_client,
            credentials,
        }
    }

    pub fn default_for_data_dir(data_dir: impl Into<PathBuf>) -> Self {
        Self::new(
            data_dir,
            Arc::new(UreqHttpClient::new()),
            Arc::new(SystemKeyringStore::new()),
        )
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn plugin_manager(&self) -> PluginManager {
        PluginManager::new(&self.data_dir)
    }

    pub fn open_db(&self) -> Result<SyncDb> {
        SyncDb::open(&self.data_dir)
    }

    pub fn load_config(&self) -> Result<SyncConfig> {
        SyncConfig::load(&self.data_dir)
    }

    pub fn save_config(&self, config: &SyncConfig) -> Result<()> {
        config.save(&self.data_dir)
    }

    /// Updates or clears the configured handle for `platform`.
    ///
    /// Whenever the handle changes to a different user or is cleared to empty, purges all
    /// user-specific rows for `platform` from `oj_sync.db` (keeping shared `oj_contests` and
    /// `oj_problem_meta`), clears the plugin's incremental `sync_cursor` in `KvStore`, and clears
    /// any stale plugin error.
    pub fn set_handle(&self, platform: &str, handle: &str) -> Result<()> {
        let platform_key = platform.trim().to_ascii_lowercase();
        if platform_key.is_empty() {
            return Ok(());
        }
        let mut config = SyncConfig::load(&self.data_dir)?;
        let prev_handle = config.handle_for(&platform_key).map(str::to_owned);
        let next_trimmed = handle.trim();
        let next_handle = (!next_trimmed.is_empty()).then(|| next_trimmed.to_owned());

        config.set_handle(&platform_key, handle);
        config.save(&self.data_dir)?;

        if prev_handle.as_deref() != next_handle.as_deref() {
            if SyncDb::db_path(&self.data_dir).exists() {
                let db = SyncDb::open(&self.data_dir)?;
                db.purge_platform_user_data(&platform_key)?;
            }
            let pm = self.plugin_manager();
            if let Ok(kv) = pm.kv_store(&platform_key) {
                let _ = kv.delete(CURSOR_KV_KEY);
            }
            let _ = pm.clear_error(&platform_key);
        }

        Ok(())
    }

    /// Runs incremental (or full) sync across enabled `oj_source` plugins with configured handles,
    /// and aggregates upcoming contests from all enabled `oj_source` plugins (even those without a
    /// configured handle).
    ///
    /// Plugin errors are isolated per platform: a failing plugin records its error via
    /// [`PluginManager::record_error`] and is reported in [`SyncReport::platforms`] without
    /// aborting other platforms.
    ///
    /// `config.last_synced_at` is only updated when at least one configured account actually
    /// completes a sync, so syncing with no configured accounts never writes a misleading
    /// timestamp.
    pub fn sync(&self, options: &SyncOptions) -> Result<SyncReport> {
        let pm = self.plugin_manager();
        let mut config = SyncConfig::load(&self.data_dir)?;
        let mut db = SyncDb::open(&self.data_dir)?;
        let synced_at = now_rfc3339_utc();

        let plugins = pm.list_plugins()?;

        // Snapshot existing cached handles once on the coordinator thread so handle switches
        // can be detected before launching concurrent platform fetches.
        let cached_accounts = db.list_accounts()?;
        let cached_summaries = db.list_summaries().unwrap_or_default();

        enum SyncJob {
            ImmediateError(PlatformSyncReport),
            ContestsOnly {
                platform_id: String,
            },
            Account {
                platform_id: String,
                handle: String,
                handle_switched: bool,
                full: bool,
            },
        }

        let mut jobs = Vec::new();
        for plugin in plugins {
            if !plugin.enabled
                || !plugin
                    .manifest
                    .capabilities
                    .contains(&PluginCapability::OjSource)
            {
                continue;
            }
            if options.platform.is_none() && plugin.pending_trust {
                continue;
            }
            let platform_id = plugin.manifest.id.clone();
            if let Some(ref target) = options.platform
                && !platform_id.eq_ignore_ascii_case(target.trim())
            {
                continue;
            }

            let Some(handle) = config.handle_for(&platform_id).map(str::to_owned) else {
                if options.platform.is_some() {
                    let msg = format!("no handle configured for platform '{platform_id}'");
                    jobs.push(SyncJob::ImmediateError(PlatformSyncReport {
                        platform: platform_id,
                        handle: String::new(),
                        ok: false,
                        status: "error".to_owned(),
                        needs_login: false,
                        reason: None,
                        account_synced: false,
                        summary_synced: false,
                        submissions_synced: 0,
                        rating_history_synced: 0,
                        contests_synced: 0,
                        error: Some(msg),
                    }));
                } else {
                    // Upcoming contests do not require an account handle; aggregate them from
                    // every enabled `oj_source` plugin (best-effort, isolated).
                    jobs.push(SyncJob::ContestsOnly { platform_id });
                }
                continue;
            };

            let cached_handle = cached_accounts
                .iter()
                .find(|a| a.platform.eq_ignore_ascii_case(&platform_id))
                .map(|a| a.handle.as_str())
                .or_else(|| {
                    cached_summaries
                        .iter()
                        .find(|s| s.platform.eq_ignore_ascii_case(&platform_id))
                        .map(|s| s.handle.as_str())
                });
            let handle_switched =
                cached_handle.is_some_and(|prev| !prev.eq_ignore_ascii_case(&handle));

            jobs.push(SyncJob::Account {
                platform_id,
                handle,
                handle_switched,
                full: options.full,
            });
        }

        enum SyncFetchOutcome {
            ImmediateError(PlatformSyncReport),
            ContestsOnly {
                platform_id: String,
                contests: Result<Option<Vec<OjContest>>>,
            },
            Account {
                platform_id: String,
                handle: String,
                outcome: Result<FetchedPlatform>,
            },
        }

        let mut reports = Vec::new();
        for chunk in jobs.chunks(MAX_SYNC_CONCURRENCY) {
            let outcomes: Vec<SyncFetchOutcome> = std::thread::scope(|s| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|job| {
                        let pm_ref = &pm;
                        s.spawn(move || match job {
                            SyncJob::ImmediateError(rep) => {
                                SyncFetchOutcome::ImmediateError(rep.clone())
                            }
                            SyncJob::ContestsOnly { platform_id } => {
                                let contests = self.fetch_platform_contests(pm_ref, platform_id);
                                SyncFetchOutcome::ContestsOnly {
                                    platform_id: platform_id.clone(),
                                    contests,
                                }
                            }
                            SyncJob::Account {
                                platform_id,
                                handle,
                                handle_switched,
                                full,
                            } => {
                                let outcome = self.fetch_platform(
                                    pm_ref,
                                    platform_id,
                                    handle,
                                    *handle_switched,
                                    *full,
                                );
                                SyncFetchOutcome::Account {
                                    platform_id: platform_id.clone(),
                                    handle: handle.clone(),
                                    outcome,
                                }
                            }
                        })
                    })
                    .collect();

                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| panic!("platform sync worker panicked"))
                    })
                    .collect()
            });

            // Apply all SyncDb, KvStore, and PluginManager mutations sequentially on the
            // coordinator thread in original plugin order.
            for item in outcomes {
                match item {
                    SyncFetchOutcome::ImmediateError(rep) => reports.push(rep),
                    SyncFetchOutcome::ContestsOnly {
                        platform_id,
                        contests,
                    } => {
                        if let Ok(Some(contests)) = contests {
                            let _ = db.upsert_contests(&platform_id, &contests, &synced_at);
                        }
                    }
                    SyncFetchOutcome::Account {
                        platform_id,
                        handle,
                        outcome,
                    } => {
                        let applied = outcome.and_then(|fetched| {
                            self.apply_fetched_platform(
                                &pm,
                                &mut db,
                                &platform_id,
                                &handle,
                                fetched,
                                &synced_at,
                            )
                        });
                        match applied {
                            Ok(report) => {
                                if report.ok {
                                    let _ = pm.clear_error(&platform_id);
                                } else if let Some(ref msg) = report.error {
                                    let _ = pm.record_error(&platform_id, msg);
                                }
                                reports.push(report);
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                let _ = pm.record_error(&platform_id, &msg);
                                reports.push(PlatformSyncReport {
                                    platform: platform_id,
                                    handle,
                                    ok: false,
                                    status: "error".to_owned(),
                                    needs_login: false,
                                    reason: None,
                                    account_synced: false,
                                    summary_synced: false,
                                    submissions_synced: 0,
                                    rating_history_synced: 0,
                                    contests_synced: 0,
                                    error: Some(msg),
                                });
                            }
                        }
                    }
                }
            }
        }

        if reports.iter().any(|r| r.ok) {
            config.last_synced_at = Some(synced_at.clone());
            config.save(&self.data_dir)?;
        }

        Ok(SyncReport {
            synced_at,
            platforms: reports,
        })
    }

    /// Fetches upcoming contests from all enabled `oj_source` plugins (matching `platform` when
    /// `Some`), even when no handle is configured, and persists them into `oj_sync.db`.
    pub fn sync_contests(&self, platform: Option<&str>) -> Result<Vec<PlatformSyncReport>> {
        let pm = self.plugin_manager();
        let config = SyncConfig::load(&self.data_dir)?;
        let mut db = SyncDb::open(&self.data_dir)?;
        let synced_at = now_rfc3339_utc();

        let plugins = pm.list_plugins()?;
        let mut jobs: Vec<(String, String)> = Vec::new();

        for plugin in plugins {
            if !plugin.enabled
                || !plugin
                    .manifest
                    .capabilities
                    .contains(&PluginCapability::OjSource)
            {
                continue;
            }
            if platform.is_none() && plugin.pending_trust {
                continue;
            }
            let platform_id = plugin.manifest.id.clone();
            if let Some(target) = platform
                && !platform_id.eq_ignore_ascii_case(target.trim())
            {
                continue;
            }
            let handle = config.handle_for(&platform_id).unwrap_or("").to_string();
            jobs.push((platform_id, handle));
        }

        let mut reports = Vec::with_capacity(jobs.len());
        for chunk in jobs.chunks(MAX_SYNC_CONCURRENCY) {
            let outcomes: Vec<ContestFetchOutcome> = std::thread::scope(|s| {
                let handles: Vec<_> = chunk
                    .iter()
                    .map(|(platform_id, handle)| {
                        let pm_ref = &pm;
                        s.spawn(move || ContestFetchOutcome {
                            platform_id: platform_id.clone(),
                            handle: handle.clone(),
                            result: self.fetch_platform_contests(pm_ref, platform_id),
                        })
                    })
                    .collect();

                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| panic!("contest sync worker panicked"))
                    })
                    .collect()
            });

            for ContestFetchOutcome {
                platform_id,
                handle,
                result,
            } in outcomes
            {
                let applied = result.and_then(|maybe_contests| match maybe_contests {
                    Some(contests) => db.upsert_contests(&platform_id, &contests, &synced_at),
                    None => Ok(0),
                });
                match applied {
                    Ok(contests_synced) => {
                        reports.push(PlatformSyncReport {
                            platform: platform_id,
                            handle,
                            ok: true,
                            status: "ok".to_owned(),
                            needs_login: false,
                            reason: None,
                            account_synced: false,
                            summary_synced: false,
                            submissions_synced: 0,
                            rating_history_synced: 0,
                            contests_synced,
                            error: None,
                        });
                    }
                    Err(err) => {
                        reports.push(PlatformSyncReport {
                            platform: platform_id,
                            handle,
                            ok: false,
                            status: "error".to_owned(),
                            needs_login: false,
                            reason: None,
                            account_synced: false,
                            summary_synced: false,
                            submissions_synced: 0,
                            rating_history_synced: 0,
                            contests_synced: 0,
                            error: Some(err.to_string()),
                        });
                    }
                }
            }
        }

        Ok(reports)
    }

    fn fetch_platform_contests(
        &self,
        pm: &PluginManager,
        platform_id: &str,
    ) -> Result<Option<Vec<OjContest>>> {
        let loaded = pm.load_plugin(platform_id)?;
        let kv = Arc::new(pm.kv_store(platform_id)?);
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::clone(&self.http_client),
            credentials: Arc::clone(&self.credentials),
            kv,
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };
        let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
        if !client.supports("fetchContests")? {
            return Ok(None);
        }
        let oj_ctx = OjContext {
            handle: String::new(),
        };
        Ok(Some(client.fetch_contests(&oj_ctx)?))
    }

    fn fetch_platform(
        &self,
        pm: &PluginManager,
        platform_id: &str,
        handle: &str,
        handle_switched: bool,
        full: bool,
    ) -> Result<FetchedPlatform> {
        let loaded = pm.load_plugin(platform_id)?;
        let kv = Arc::new(pm.kv_store(platform_id)?);
        let default_limits = SandboxLimits::default();
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::clone(&self.http_client),
            credentials: Arc::clone(&self.credentials),
            kv: Arc::clone(&kv),
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits {
                timeout: Duration::from_secs(120),
                ..default_limits
            },
        };
        let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
        let oj_ctx = OjContext {
            handle: handle.to_string(),
        };

        if client.supports("verify")? {
            let verified = client.verify(&oj_ctx)?;
            if !verified.ok {
                let msg = verified
                    .message
                    .filter(|m| !m.trim().is_empty())
                    .unwrap_or_else(|| format!("account verification failed for '{handle}'"));
                return Ok(FetchedPlatform::VerifyFailed { message: msg });
            }
        }

        let cursor = if full || handle_switched {
            None
        } else {
            kv.get(CURSOR_KV_KEY)?
                .and_then(|v| v.as_str().map(str::to_owned))
                .filter(|s| !s.is_empty())
        };

        let supports_web_login = loaded
            .info
            .manifest
            .oj
            .as_ref()
            .and_then(|oj| oj.web_login.as_ref())
            .is_some();
        let has_login_auth = loaded.info.web_logged_in
            || self
                .credentials
                .get(platform_id, "cookie")
                .ok()
                .flatten()
                .is_some_and(|c| !c.trim().is_empty());

        let account = if client.supports("syncAccount")? {
            Some(client.sync_account(&oj_ctx)?)
        } else {
            None
        };

        let summary = if client.supports("syncSummary")? {
            Some(client.sync_summary(&oj_ctx)?)
        } else {
            None
        };

        let submissions_batch = if client.supports("syncSubmissions")? {
            Some(client.sync_submissions(&oj_ctx, cursor.as_deref())?)
        } else {
            None
        };

        let contests = if client.supports("fetchContests")? {
            Some(client.fetch_contests(&oj_ctx)?)
        } else {
            None
        };

        Ok(FetchedPlatform::Synced(Box::new(FetchedPlatformData {
            handle_switched,
            supports_web_login,
            has_login_auth,
            account,
            summary,
            submissions_batch,
            contests,
        })))
    }

    fn apply_fetched_platform(
        &self,
        pm: &PluginManager,
        db: &mut SyncDb,
        platform_id: &str,
        handle: &str,
        fetched: FetchedPlatform,
        synced_at: &str,
    ) -> Result<PlatformSyncReport> {
        let FetchedPlatform::Synced(data) = fetched else {
            let FetchedPlatform::VerifyFailed { message } = fetched else {
                unreachable!()
            };
            return Ok(PlatformSyncReport {
                platform: platform_id.to_string(),
                handle: handle.to_string(),
                ok: false,
                status: "error".to_owned(),
                needs_login: false,
                reason: None,
                account_synced: false,
                summary_synced: false,
                submissions_synced: 0,
                rating_history_synced: 0,
                contests_synced: 0,
                error: Some(message),
            });
        };
        let FetchedPlatformData {
            handle_switched,
            supports_web_login,
            has_login_auth,
            account,
            summary,
            submissions_batch,
            contests,
        } = *data;

        let kv = pm.kv_store(platform_id)?;
        if handle_switched {
            db.purge_platform_user_data(platform_id)?;
            let _ = kv.delete(CURSOR_KV_KEY);
        }

        let mut account_synced = false;
        let mut rating_history_synced = 0;
        let mut summary_synced = false;
        let mut submissions_synced = 0;
        let mut contests_synced = 0;
        let mut needs_login = false;
        let mut reason: Option<String> = None;

        if let Some(account) = account {
            rating_history_synced = db.upsert_account(platform_id, &account, synced_at)?;
            account_synced = true;
        }

        if let Some(summary) = summary {
            db.upsert_summary(platform_id, &summary, synced_at)?;
            summary_synced = true;
        }

        if let Some(batch) = submissions_batch {
            submissions_synced =
                db.upsert_submissions(platform_id, &batch.submissions, synced_at)?;
            if let Some(next_cursor) = batch.next_cursor.filter(|c| !c.trim().is_empty()) {
                kv.set(CURSOR_KV_KEY, serde_json::Value::String(next_cursor))?;
            }
            if batch.needs_login || (supports_web_login && !has_login_auth) {
                needs_login = true;
                reason = batch
                    .status_reason
                    .filter(|s| !s.trim().is_empty())
                    .or_else(|| Some("login_required".to_owned()));
            } else if let Some(r) = batch.status_reason.filter(|s| !s.trim().is_empty()) {
                reason = Some(r);
            }
        }

        if let Some(contests) = contests {
            contests_synced = db.upsert_contests(platform_id, &contests, synced_at)?;
        }

        let status = if needs_login {
            "partial_needs_login".to_owned()
        } else {
            "ok".to_owned()
        };

        Ok(PlatformSyncReport {
            platform: platform_id.to_string(),
            handle: handle.to_string(),
            ok: true,
            status,
            needs_login,
            reason,
            account_synced,
            summary_synced,
            submissions_synced,
            rating_history_synced,
            contests_synced,
            error: None,
        })
    }

    /// Parses an external OJ problem URL using enabled `oj_source` plugins, enriches it with
    /// cached metadata from `oj_sync.db` (and optionally `fetchProblem` if title is missing),
    /// and suggests a clean valid problem slug.
    pub fn resolve_problem_url(&self, url: &str) -> Result<Option<ResolvedProblemUrl>> {
        let pm = self.plugin_manager();
        resolve_problem_url_with_manager(
            &pm,
            &self.data_dir,
            &self.http_client,
            &self.credentials,
            url,
            false,
        )
    }

    /// Resolves `url` and always calls `fetchProblem` (even when title is already cached)
    /// so full `statement_md` and `samples` are available for workspace persistence.
    pub fn resolve_problem_url_with_statement(
        &self,
        url: &str,
    ) -> Result<Option<ResolvedProblemUrl>> {
        let pm = self.plugin_manager();
        resolve_problem_url_with_manager(
            &pm,
            &self.data_dir,
            &self.http_client,
            &self.credentials,
            url,
            true,
        )
    }
}

pub(crate) fn resolve_problem_url_with_manager(
    pm: &PluginManager,
    data_dir: &Path,
    http_client: &Arc<dyn HttpClient>,
    credentials: &Arc<dyn CredentialStore>,
    url: &str,
    include_statement: bool,
) -> Result<Option<ResolvedProblemUrl>> {
    resolve_problem_url_inner(
        pm,
        data_dir,
        http_client,
        credentials,
        url,
        true,
        include_statement,
    )
}

/// Offline-safe URL resolver: parses known OJ URLs via enabled `oj_source` plugins and
/// enriches from `<data_dir>/oj_sync.db` cache only, never issuing network requests.
pub fn resolve_problem_url_offline(
    pm: &PluginManager,
    data_dir: &Path,
    url: &str,
) -> Result<Option<ResolvedProblemUrl>> {
    struct OfflineHttpClient;
    impl HttpClient for OfflineHttpClient {
        fn send(
            &self,
            _req: &xcpc_plugin::HttpRequest,
        ) -> std::result::Result<xcpc_plugin::HttpResponse, xcpc_plugin::PluginError> {
            Err(xcpc_plugin::PluginError::PermissionDenied {
                plugin_id: "offline".into(),
                permission: "network".into(),
            })
        }
    }
    let http: Arc<dyn HttpClient> = Arc::new(OfflineHttpClient);
    let creds: Arc<dyn CredentialStore> = Arc::new(SystemKeyringStore::new());
    resolve_problem_url_inner(pm, data_dir, &http, &creds, url, false, false)
}

/// Offline-safe contest problem URL builder (Phase 10.5 §1.4): queries enabled `oj_source`
/// plugins' optional `buildContestProblemUrl(contestUrl, label)` hook without network access.
/// Returns `Ok(None)` if no plugin claims the contest URL (caller may fall back to
/// `{contest_url}/problem/{label}`).
pub fn build_contest_problem_url_offline(
    pm: &PluginManager,
    contest_url: &str,
    label: &str,
) -> Result<Option<String>> {
    let trimmed_url = contest_url.trim();
    let trimmed_label = label.trim();
    if trimmed_url.is_empty() || trimmed_label.is_empty() {
        return Ok(None);
    }

    struct OfflineHttpClient;
    impl HttpClient for OfflineHttpClient {
        fn send(
            &self,
            _req: &xcpc_plugin::HttpRequest,
        ) -> std::result::Result<xcpc_plugin::HttpResponse, xcpc_plugin::PluginError> {
            Err(xcpc_plugin::PluginError::PermissionDenied {
                plugin_id: "offline".into(),
                permission: "network".into(),
            })
        }
    }
    let http: Arc<dyn HttpClient> = Arc::new(OfflineHttpClient);
    let creds: Arc<dyn CredentialStore> = Arc::new(SystemKeyringStore::new());

    for plugin in pm.list_plugins()? {
        if !plugin.enabled
            || plugin.pending_trust
            || !plugin
                .manifest
                .capabilities
                .contains(&PluginCapability::OjSource)
        {
            continue;
        }
        let platform_id = plugin.manifest.id.clone();
        let loaded = pm.load_plugin(&platform_id)?;
        let kv = Arc::new(pm.kv_store(&platform_id)?);
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::clone(&http),
            credentials: Arc::clone(&creds),
            kv,
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };
        let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
        if !client.supports("buildContestProblemUrl")? {
            continue;
        }
        if let Some(built) = client.build_contest_problem_url(trimmed_url, trimmed_label)? {
            return Ok(Some(built));
        }
    }
    Ok(None)
}

fn resolve_problem_url_inner(
    pm: &PluginManager,
    data_dir: &Path,
    http_client: &Arc<dyn HttpClient>,
    credentials: &Arc<dyn CredentialStore>,
    url: &str,
    fetch_remote: bool,
    include_statement: bool,
) -> Result<Option<ResolvedProblemUrl>> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }

    let config = SyncConfig::load(data_dir)?;
    let plugins = pm.list_plugins()?;

    for plugin in plugins {
        if !plugin.enabled
            || plugin.pending_trust
            || !plugin
                .manifest
                .capabilities
                .contains(&PluginCapability::OjSource)
        {
            continue;
        }
        let platform_id = plugin.manifest.id.clone();
        let loaded = pm.load_plugin(&platform_id)?;
        let kv = Arc::new(pm.kv_store(&platform_id)?);
        let host_ctx = HostContext {
            manifest: loaded.info.manifest.clone(),
            http_client: Arc::clone(http_client),
            credentials: Arc::clone(credentials),
            kv,
            workspace: None,
            workspace_writer: None,
            limits: SandboxLimits::default(),
        };
        let client = OjPluginClient::new(&loaded.entry_source, &host_ctx);
        if !client.supports("parseProblemUrl")? {
            continue;
        }
        let Some(parsed) = client.parse_problem_url(trimmed)? else {
            continue;
        };

        let cached = if SyncDb::db_path(data_dir).exists() {
            let db = SyncDb::open(data_dir)?;
            db.lookup_problem_meta(&parsed.platform, &parsed.problem_id)?
        } else {
            None
        };

        let mut title = cached.as_ref().and_then(|m| m.title.clone());
        let mut raw_rating = cached.as_ref().and_then(|m| m.raw_rating);
        let mut tags = cached.as_ref().map(|m| m.tags.clone()).unwrap_or_default();
        let mut statement_md = None;
        let mut samples = Vec::new();

        if fetch_remote
            && (include_statement || title.is_none())
            && client.supports("fetchProblem")?
        {
            let oj_ctx = OjContext {
                handle: config
                    .handle_for(&parsed.platform)
                    .unwrap_or("")
                    .to_string(),
            };
            if let Ok(Some(detail)) = client.fetch_problem(&oj_ctx, &parsed.problem_id) {
                if title.is_none() && !detail.title.trim().is_empty() {
                    title = Some(detail.title);
                }
                if raw_rating.is_none() {
                    raw_rating = detail
                        .raw_rating
                        .filter(|v| v.is_finite())
                        .map(|v| v.round() as i64);
                }
                if tags.is_empty() && !detail.tags.is_empty() {
                    tags = detail.tags;
                }
                statement_md = detail.statement_md;
                samples = detail.samples;

                // Cache newly fetched metadata for subsequent lookups.
                if let Ok(mut db) = SyncDb::open(data_dir) {
                    let _ = db.upsert_problem_meta(&CachedProblemMeta {
                        platform: parsed.platform.clone(),
                        problem_key: parsed.problem_id.clone(),
                        title: title.clone(),
                        url: detail.url.or_else(|| Some(parsed.url.clone())),
                        raw_rating,
                        normalized_rating: None,
                        tags: tags.clone(),
                        updated_at: now_rfc3339_utc(),
                    });
                }
            }
        }

        let slug_prefix = loaded
            .info
            .manifest
            .oj
            .as_ref()
            .and_then(|oj| oj.slug_prefix.as_deref());
        let suggested_slug =
            suggest_problem_slug_with_prefix(slug_prefix, &parsed.platform, &parsed.problem_id);

        return Ok(Some(ResolvedProblemUrl {
            platform: parsed.platform,
            problem_key: parsed.problem_id,
            contest_id: parsed.contest_id,
            problem_index: parsed.problem_index,
            url: parsed.url,
            suggested_slug,
            title,
            raw_rating,
            normalized_rating: None,
            tags,
            statement_md,
            samples,
        }));
    }

    Ok(None)
}

/// Suggests a clean problem directory slug (always satisfying [`xcpc_domain::check_id`]).
///
/// Examples:
/// - `("codeforces", "1999A")` -> `"cf-1999a"`
/// - `("atcoder", "abc350_a")` -> `"atcoder-abc350-a"`
pub fn suggest_problem_slug(platform: &str, problem_key: &str) -> String {
    suggest_problem_slug_with_prefix(None, platform, problem_key)
}

/// Suggests a clean problem directory slug using an optional plugin-declared `[oj].slug_prefix`
/// (falling back to the platform ID when absent).
pub fn suggest_problem_slug_with_prefix(
    slug_prefix: Option<&str>,
    platform: &str,
    problem_key: &str,
) -> String {
    let prefix_raw = match slug_prefix
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(sanitize_slug_segment)
    {
        Some(custom) if !custom.is_empty() => custom,
        _ => match platform.trim().to_ascii_lowercase().as_str() {
            "codeforces" => "cf".to_string(),
            other => sanitize_slug_segment(other),
        },
    };
    let key_clean = sanitize_slug_segment(problem_key);

    let combined = match (prefix_raw.is_empty(), key_clean.is_empty()) {
        (true, true) => "problem".to_string(),
        (true, false) => key_clean,
        (false, true) => prefix_raw,
        (false, false) => {
            if key_clean == prefix_raw || key_clean.starts_with(&format!("{prefix_raw}-")) {
                key_clean
            } else {
                format!("{prefix_raw}-{key_clean}")
            }
        }
    };

    let mut slug = combined;
    if !slug
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
    {
        slug = format!("p-{slug}");
    }
    if slug.len() > 64 {
        slug.truncate(64);
        while slug.ends_with('-') || slug.ends_with('_') {
            slug.pop();
        }
    }
    if slug.is_empty() || xcpc_domain::check_id(&slug).is_err() {
        "problem".to_string()
    } else {
        slug
    }
}

fn sanitize_slug_segment(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        let lower = ch.to_ascii_lowercase();
        if lower.is_ascii_lowercase() || lower.is_ascii_digit() {
            out.push(lower);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}
