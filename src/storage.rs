use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::app::contract::{CommitStatus, Warning, warning_code};
use crate::config::KgConfig;
use crate::graph::GraphFile;
use crate::index::Bm25Index;

const REDB_GRAPH_TABLE: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("graph");
const REDB_GRAPH_KEY: &str = "current";

/// One graph snapshot plus the fingerprint of the exact bytes it was loaded
/// from. Caches and sidecars are verified against this identity, never against
/// a later read of the primary file.
#[derive(Debug, Clone)]
pub struct LoadedGraph {
    pub graph: GraphFile,
    pub source_fingerprint: String,
    pub path: PathBuf,
}

/// Typed result of one storage write.
///
/// `status` is `committed` when the primary write reached durable storage and
/// `durability_uncertain` when it succeeded but a post-commit durability step
/// (directory sync) failed. `warnings` carries stable codes for optional
/// artifacts so callers never scrape stderr.
#[derive(Debug, Clone)]
pub struct StorageOutcome {
    pub status: CommitStatus,
    pub warnings: Vec<Warning>,
    pub published_path: PathBuf,
}

impl StorageOutcome {
    fn committed(path: PathBuf) -> Self {
        Self {
            status: CommitStatus::Committed,
            warnings: Vec::new(),
            published_path: path,
        }
    }

    fn warning(&mut self, code: &str, message: String) {
        self.warnings.push(Warning {
            code: code.to_owned(),
            message,
        });
    }
}

/// Backend-aware read-only graph inventory: the selectable graphs and the
/// paths the readonly resolver actually selects for them, plus bounded
/// diagnostics for candidates that had to be skipped.
#[derive(Debug, Clone)]
pub struct GraphInventory {
    pub graphs: Vec<(String, PathBuf)>,
    /// Total number of invalid candidates skipped (at most five carry a
    /// warning below).
    pub skipped: usize,
    pub warnings: Vec<Warning>,
}

#[derive(Debug, Default)]
struct InventoryDiagnostics {
    skipped: usize,
    warnings: Vec<Warning>,
    /// Candidate names already counted, so the same invalid name seen in
    /// two recognized roots is only diagnosed once.
    diagnosed: HashSet<String>,
}

impl InventoryDiagnostics {
    fn skip(&mut self, name: &str) {
        if !self.diagnosed.insert(name.to_owned()) {
            return;
        }
        self.skipped += 1;
        if self.warnings.len() < 5 {
            self.warnings.push(Warning {
                code: warning_code::INVALID_GRAPH_CANDIDATE.to_owned(),
                message: format!("skipped invalid graph candidate `{name}`"),
            });
        }
    }
}

pub trait GraphStore {
    /// Path a new graph would be written to, before it exists. Callers take
    /// the writer lock on this path before creating it.
    fn create_graph_path(&self, graph_name: &str) -> PathBuf;
    fn create_graph(&self, graph_name: &str) -> Result<PathBuf>;
    fn resolve_graph_path(&self, graph: &str) -> Result<PathBuf>;
    /// Resolve without any migration/write side effects (read-only callers).
    /// Resolution never migrates; only an explicit mutation publishes `.kg`.
    fn resolve_graph_path_readonly(&self, graph: &str) -> Result<PathBuf> {
        self.resolve_graph_path(graph)
    }
    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>>;
    /// Full inventory with bounded diagnostics for skipped candidates.
    /// Stores with a real inventory override this; the default derives it
    /// from `list_graphs` with no diagnostics.
    fn list_graphs_with_diagnostics(&self) -> Result<GraphInventory> {
        Ok(GraphInventory {
            graphs: self.list_graphs()?,
            skipped: 0,
            warnings: Vec::new(),
        })
    }
    fn load_graph(&self, path: &Path) -> Result<LoadedGraph>;
    /// Load for a mutation with strict parsing. A graph that would be silently
    /// repaired by a lenient read must fail before any write.
    fn load_graph_for_mutation(&self, path: &Path) -> Result<LoadedGraph> {
        self.load_graph(path)
    }
    /// Load without upgrading/migrating or refreshing derived sidecars.
    /// `load_graph` is already a no-rewrite read snapshot, so read-only
    /// callers (kg-tui) use it through this name.
    fn load_graph_readonly(&self, path: &Path) -> Result<LoadedGraph> {
        self.load_graph(path)
    }
    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<StorageOutcome>;
}

pub fn graph_store(
    cwd: &Path,
    graph_root: &Path,
    force_legacy_json: bool,
) -> Result<Box<dyn GraphStore>> {
    let config = KgConfig::discover(cwd)?;
    let backend = config
        .as_ref()
        .and_then(|(_, config)| config.backend.as_deref())
        .unwrap_or("json");
    let backend = if force_legacy_json { "json" } else { backend };

    match backend {
        "json" => Ok(Box::new(JsonGraphStore::new_with_config(
            cwd,
            graph_root,
            config,
            force_legacy_json,
        )?)),
        "redb" => Ok(Box::new(RedbGraphStore::new_with_config(
            cwd, graph_root, config,
        )?)),
        other => bail!("unsupported backend: {other}"),
    }
}

#[derive(Debug)]
pub struct JsonGraphStore {
    cwd: PathBuf,
    graph_root: PathBuf,
    config: Option<(PathBuf, KgConfig)>,
    force_legacy_json: bool,
}

#[derive(Debug)]
pub struct RedbGraphStore {
    cwd: PathBuf,
    graph_root: PathBuf,
    config: Option<(PathBuf, KgConfig)>,
}

impl JsonGraphStore {
    pub fn new_with_config(
        cwd: &Path,
        graph_root: &Path,
        config: Option<(PathBuf, KgConfig)>,
        force_legacy_json: bool,
    ) -> Result<Self> {
        Ok(Self {
            cwd: cwd.to_path_buf(),
            graph_root: graph_root.to_path_buf(),
            config,
            force_legacy_json,
        })
    }

    fn config_graph_dirs(&self) -> Vec<PathBuf> {
        self.config
            .as_ref()
            .map(|(config_path, config)| config.graph_dirs(config_path))
            .unwrap_or_default()
    }

    fn config_graph_path(&self, graph: &str) -> Option<PathBuf> {
        self.config
            .as_ref()
            .and_then(|(config_path, config)| config.graph_path(config_path, graph))
    }

    fn config_alias_names(&self) -> Vec<String> {
        self.config
            .as_ref()
            .map(|(_, config)| config.graphs.keys().cloned().collect())
            .unwrap_or_default()
    }

    /// Migrate a named legacy JSON graph to its native `.kg` target.
    ///
    /// The caller already holds the source graph lock. The target lock is
    /// acquired before rechecking, so two migrations cannot both publish.
    fn migrate_json_to_kg(
        &self,
        json_path: &Path,
        kg_path: &Path,
        graph: &GraphFile,
    ) -> Result<StorageOutcome> {
        // The caller already holds the source graph lock; re-acquiring it is
        // re-entrant. The target lock is acquired before rechecking, so two
        // migrations cannot both publish.
        let _source_lock = crate::graph_lock::acquire_for_graph(json_path)?;
        let _target_lock = crate::graph_lock::acquire_for_graph(kg_path)?;
        if kg_path.exists() {
            bail!(
                "refusing to overwrite native graph created by another writer: {}",
                kg_path.display()
            );
        }
        if !json_path.exists() {
            bail!(
                "legacy graph disappeared before migration: {}",
                json_path.display()
            );
        }
        // The exact source snapshot is the only copy of the user's data: a
        // migration cannot start unless its backup was written successfully.
        let source_bytes = fs::read(json_path)
            .with_context(|| format!("failed to read migration source: {}", json_path.display()))?;
        write_required_migration_backup(json_path, &source_bytes)?;

        // The candidate was validated by the commit boundary before it reached
        // storage; validate again so no other caller can bypass that guarantee.
        let report = crate::validate::validate_candidate(graph);
        if !report.errors.is_empty() {
            bail!(
                "refusing to migrate an invalid graph:\n{}",
                report.errors.join("\n")
            );
        }

        if let Some(parent) = kg_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory: {}", parent.display()))?;
        }
        let mut migrated = graph.clone();
        // The in-memory candidate was already normalized for migration. Read
        // the untouched source once more to build an accurate migration report
        // (edge rewrites are no longer visible after the first normalization).
        let mut report_graph = GraphFile::load(json_path).with_context(|| {
            format!(
                "failed to read migration source for report: {}",
                json_path.display()
            )
        })?;
        let normalization = normalize_migrated_graph(&mut report_graph);
        renormalize_migrated_ids(&mut migrated);
        let save = migrated.save_with_outcome(kg_path).with_context(|| {
            format!(
                "failed to migrate graph {} -> {}",
                json_path.display(),
                kg_path.display()
            )
        })?;

        let mut outcome = StorageOutcome::committed(kg_path.to_path_buf());
        if let Some(warning) = save.backup_warning {
            outcome.warning(
                warning_code::BACKUP,
                format!("previous backup could not be written: {warning}"),
            );
        }
        if let Some(warning) = save.rotating_backup_warning {
            outcome.warning(
                warning_code::BACKUP,
                format!("rotating backup failed: {warning}"),
            );
        }
        if let Some(warning) = save.dir_sync_warning {
            outcome.status = CommitStatus::DurabilityUncertain;
            outcome.warning(
                warning_code::DIR_SYNC,
                format!(
                    "directory sync failed after migration; durability is uncertain: {warning}"
                ),
            );
        }

        let report_path = kg_migration_report_path(kg_path);
        if let Err(error) = write_migration_report(&report_path, json_path, kg_path, &normalization)
        {
            outcome.warning(
                warning_code::MIGRATION_REPORT,
                format!("graph migrated but the migration report was not written: {error:#}"),
            );
        }
        if let Err(error) = crate::kg_sidecar::ensure_kgindex_fresh(kg_path) {
            outcome.warning(
                warning_code::INDEX,
                format!("graph migrated but the offset index was not refreshed: {error:#}"),
            );
        }
        Ok(outcome)
    }

    /// Resolve a named legacy graph to its readable primary path. Reads never
    /// migrate or otherwise create a side-by-side `.kg` file; only an explicit
    /// successful mutation may do that.
    fn resolve_json_or_kg(&self, json_path: PathBuf, kg_path: PathBuf) -> Result<Option<PathBuf>> {
        if self.force_legacy_json {
            if json_path.exists() {
                return Ok(Some(canonicalize_graph_path(&json_path, &self.cwd, false)?));
            }
            if kg_path.exists() {
                return Ok(Some(canonicalize_graph_path(&kg_path, &self.cwd, false)?));
            }
            return Ok(None);
        }

        if kg_path.exists() {
            return Ok(Some(canonicalize_graph_path(&kg_path, &self.cwd, false)?));
        }
        if json_path.exists() {
            return Ok(Some(canonicalize_graph_path(&json_path, &self.cwd, false)?));
        }
        Ok(None)
    }
}

/// Recognized inventory roots: the default graph root, `<cwd>/.kg/graphs`
/// and every configured graph directory. Missing roots are normal; a root
/// that exists but cannot be read is an IO error surfaced to the caller.
fn inventory_roots(graph_root: &Path, cwd: &Path, config_dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut dirs = vec![graph_root.to_path_buf(), cwd.join(".kg").join("graphs")];
    dirs.extend(config_dirs.iter().cloned());
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Collect distinct candidate graph names from the recognized roots plus the
/// configured alias keys. Only regular files (or symlinks to regular files)
/// with a backend-supported extension are candidates; directories, dangling
/// links and non-graph extensions are skipped with bounded diagnostics.
fn collect_candidate_names(
    roots: &[PathBuf],
    alias_names: &[String],
    extensions: &[&str],
    diagnostics: &mut InventoryDiagnostics,
) -> Result<BTreeSet<String>> {
    let mut names: BTreeSet<String> = alias_names
        .iter()
        .filter(|name| !name.is_empty())
        .cloned()
        .collect();
    for root in roots {
        let entries = match std::fs::read_dir(root) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| {
                    format!("failed to list graph directory: {}", root.display())
                });
            }
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
                continue;
            };
            if !extensions.contains(&ext) {
                continue;
            }
            let Some(stem) = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .filter(|stem| !stem.is_empty())
            else {
                continue;
            };
            // `fs::metadata` follows symlinks (unlike `DirEntry::metadata`):
            // a link to a regular graph file is a candidate, a dangling
            // link is not.
            match std::fs::metadata(&path) {
                Ok(metadata) if metadata.is_file() => {
                    names.insert(stem.to_owned());
                }
                // Directories with a graph suffix, dangling symlinks and
                // other non-regular entries are not selectable graphs.
                _ => diagnostics.skip(stem),
            }
        }
    }
    Ok(names)
}

/// Build the shared inventory: every candidate name is resolved through the
/// same readonly resolver used for reads and validated with the readonly
/// loader, so an advertised (name, path) pair is exactly what a read would
/// select. A name whose selected file is unreadable is skipped instead of
/// silently advertising a different file. Validation results are cached per
/// canonical path for this one operation (aliases may share a file).
fn build_inventory(
    store: &dyn GraphStore,
    graph_root: &Path,
    cwd: &Path,
    config_dirs: &[PathBuf],
    alias_names: &[String],
    extensions: &[&str],
) -> Result<GraphInventory> {
    let mut diagnostics = InventoryDiagnostics::default();
    let roots = inventory_roots(graph_root, cwd, config_dirs);
    let candidates = collect_candidate_names(&roots, alias_names, extensions, &mut diagnostics)?;

    let mut graphs: Vec<(String, PathBuf)> = Vec::new();
    let mut readable: HashMap<PathBuf, bool> = HashMap::new();
    for name in candidates {
        let path = match store.resolve_graph_path_readonly(&name) {
            Ok(path) => path,
            Err(_) => {
                diagnostics.skip(&name);
                continue;
            }
        };
        let is_readable = *readable
            .entry(path.clone())
            .or_insert_with(|| store.load_graph_readonly(&path).is_ok());
        if is_readable {
            graphs.push((name, path));
        } else {
            diagnostics.skip(&name);
        }
    }

    Ok(GraphInventory {
        graphs,
        skipped: diagnostics.skipped,
        warnings: diagnostics.warnings,
    })
}

/// Distinguish an absent candidate from a dangling symlink or an IO error.
fn existing_graph_file(path: &Path) -> Result<bool> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            if fs::symlink_metadata(path)
                .map(|metadata| metadata.file_type().is_symlink())
                .unwrap_or(false)
            {
                bail!("graph path is a dangling symlink: {}", path.display());
            }
            Ok(false)
        }
        Err(error) => Err(error)
            .with_context(|| format!("failed to inspect graph candidate: {}", path.display())),
    }
}

/// Canonical primary-path identity used for load, lock, save, backup, cache
/// and event paths. `base` resolves relative paths (never the process cwd when
/// the caller supplied a workspace).
pub(crate) fn canonicalize_graph_path(
    path: &Path,
    base: &Path,
    for_write: bool,
) -> Result<PathBuf> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    };
    match fs::symlink_metadata(&absolute) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            let target = fs::canonicalize(&absolute).with_context(|| {
                format!(
                    "graph path is a dangling or unreadable symlink: {}",
                    absolute.display()
                )
            })?;
            #[cfg(unix)]
            if for_write {
                use std::os::unix::fs::MetadataExt;
                let target_meta = fs::metadata(&target).with_context(|| {
                    format!("failed to inspect symlink target: {}", target.display())
                })?;
                if target_meta.nlink() > 1 {
                    bail!(
                        "writing through a hard-link alias is not supported: {}",
                        absolute.display()
                    );
                }
            }
            Ok(target)
        }
        Ok(metadata) => {
            #[cfg(unix)]
            if for_write {
                use std::os::unix::fs::MetadataExt;
                if metadata.nlink() > 1 {
                    bail!(
                        "writing through a hard-link alias is not supported: {}",
                        absolute.display()
                    );
                }
            }
            #[cfg(not(unix))]
            let _ = (for_write, &metadata);
            Ok(fs::canonicalize(&absolute).unwrap_or(absolute))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            crate::graph_lock::canonical_graph_identity(&absolute)
        }
        Err(error) => Err(error)
            .with_context(|| format!("failed to inspect graph path: {}", absolute.display())),
    }
}

#[derive(Default)]
struct MigrationReport {
    mapped_node_types: usize,
    custom_node_types: usize,
    mapped_relations: usize,
    incoming_edges_rewritten: usize,
    duplicate_edges_removed: usize,
    warnings: Vec<String>,
}

fn kg_migration_report_path(kg_path: &Path) -> PathBuf {
    let stem = kg_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("graph");
    crate::cache_paths::cache_root_for_graph(kg_path).join(format!("{stem}.migration.log"))
}

/// Copy the exact legacy source bytes aside before a migration changes
/// anything, and sync the backup. The backup is required: if it cannot be
/// written the migration is refused and the original graph stays untouched.
fn write_required_migration_backup(json_path: &Path, source_bytes: &[u8]) -> Result<()> {
    let cache_dir = crate::cache_paths::cache_root_for_graph(json_path);
    fs::create_dir_all(&cache_dir)
        .with_context(|| format!("failed to create cache directory: {}", cache_dir.display()))?;
    let stem = json_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("graph");
    let ext = json_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("json");
    let backup_path = cache_dir.join(format!("{stem}.{ext}.pre-migration.bak"));
    crate::fault::check(crate::fault::Seam::Backup)?;
    let tmp = backup_path.with_extension(format!("tmp.{}", std::process::id()));
    let write = (|| -> Result<()> {
        let mut file = fs::File::create(&tmp)
            .with_context(|| format!("failed to create migration backup: {}", tmp.display()))?;
        use std::io::Write as _;
        file.write_all(source_bytes)
            .with_context(|| format!("failed to write migration backup: {}", tmp.display()))?;
        file.sync_all()
            .with_context(|| format!("failed to sync migration backup: {}", tmp.display()))?;
        fs::rename(&tmp, &backup_path).with_context(|| {
            format!(
                "failed to publish migration backup: {}",
                backup_path.display()
            )
        })?;
        Ok(())
    })();
    if write.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    write.with_context(|| {
        format!(
            "failed to back up source graph before migration: {} -> {}",
            json_path.display(),
            backup_path.display()
        )
    })
}

fn write_migration_report(
    report_path: &Path,
    json_path: &Path,
    kg_path: &Path,
    report: &MigrationReport,
) -> Result<()> {
    if let Some(parent) = report_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }
    fs::write(
        report_path,
        render_migration_report(json_path, kg_path, report),
    )
    .with_context(|| {
        format!(
            "failed to write migration report: {}",
            report_path.display()
        )
    })
}

fn render_migration_report(json_path: &Path, kg_path: &Path, report: &MigrationReport) -> String {
    let mut lines = vec![
        String::from("= migration-report"),
        format!("source: {}", json_path.display()),
        format!("target: {}", kg_path.display()),
        format!("mapped_node_types: {}", report.mapped_node_types),
        format!("custom_node_types: {}", report.custom_node_types),
        format!("mapped_relations: {}", report.mapped_relations),
        format!(
            "incoming_edges_rewritten: {}",
            report.incoming_edges_rewritten
        ),
        format!(
            "duplicate_edges_removed: {}",
            report.duplicate_edges_removed
        ),
        format!("warnings: {}", report.warnings.len()),
    ];
    if !report.warnings.is_empty() {
        lines.push(String::from("warning-list:"));
        for warning in &report.warnings {
            lines.push(format!("- {warning}"));
        }
    }
    format!("{}\n", lines.join("\n"))
}

fn normalize_migrated_graph(graph: &mut GraphFile) -> MigrationReport {
    let mut report = MigrationReport::default();

    for node in &mut graph.nodes {
        let original = node.r#type.clone();
        // Generated records have stable system types (`^`, `GDIR`, ...) and are
        // never renamed by migration normalization.
        if original == "^" || crate::validate::is_generated_node_type(&original) {
            continue;
        }
        if let Some(mapped) = map_node_type_alias(&original) {
            if mapped != original {
                report.mapped_node_types += 1;
                node.r#type = mapped.to_owned();
            }
            continue;
        }

        let custom = sanitize_custom_key(&original);
        if custom != original {
            report.custom_node_types += 1;
            report.warnings.push(format!(
                "node {}: unknown type '{}' migrated as custom '{}'",
                node.id, original, custom
            ));
            node.r#type = custom;
        }
    }

    for edge in &mut graph.edges {
        let original_relation = edge.relation.clone();
        let mut relation = original_relation.clone();
        let mut incoming = false;

        if let Some(stripped) = relation.strip_prefix("<-") {
            incoming = true;
            relation = stripped.trim().to_owned();
        } else if let Some(stripped) = relation.strip_suffix("<-") {
            incoming = true;
            relation = stripped.trim().to_owned();
        }

        if let Some(mapped) = map_relation_alias(&relation) {
            if mapped != relation {
                report.mapped_relations += 1;
            }
            relation = mapped.to_owned();
        }

        if incoming {
            std::mem::swap(&mut edge.source_id, &mut edge.target_id);
            report.incoming_edges_rewritten += 1;
            report.warnings.push(format!(
                "edge rewritten from incoming to outgoing: {} {} {}",
                edge.source_id, relation, edge.target_id
            ));
        }

        edge.relation = relation;

        if edge.source_id == edge.target_id {
            report.warnings.push(format!(
                "self-edge kept: {} {}",
                edge.source_id, edge.relation
            ));
        }
    }

    let mut seen = HashSet::new();
    let original_len = graph.edges.len();
    graph.edges.retain(|edge| {
        seen.insert(format!(
            "{}|{}|{}|{}",
            edge.source_id, edge.relation, edge.target_id, edge.properties.detail
        ))
    });
    report.duplicate_edges_removed = original_len.saturating_sub(graph.edges.len());

    report
}

/// Rebuild node-id prefixes after migration renames node types, and remap
/// every edge/note reference with the same mapping.
fn renormalize_migrated_ids(graph: &mut GraphFile) {
    let mut remap: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    for node in &mut graph.nodes {
        if node.r#type == "^" || crate::validate::is_generated_node_type(&node.r#type) {
            continue;
        }
        let normalized = crate::validate::canonicalize_node_id_for_type(&node.id, &node.r#type)
            .unwrap_or_else(|_| {
                let suffix = node
                    .id
                    .split_once(':')
                    .map(|(_, suffix)| suffix)
                    .unwrap_or(node.id.as_str());
                if crate::validate::canonical_type_code_for(&node.r#type).is_none()
                    && !suffix.is_empty()
                {
                    format!("{}:{suffix}", node.r#type)
                } else {
                    node.id.clone()
                }
            });
        if normalized != node.id {
            remap.insert(node.id.clone(), normalized.clone());
            node.id = normalized;
        }
    }
    if remap.is_empty() {
        return;
    }
    for edge in &mut graph.edges {
        if let Some(mapped) = remap.get(&edge.source_id) {
            edge.source_id = mapped.clone();
        }
        if let Some(mapped) = remap.get(&edge.target_id) {
            edge.target_id = mapped.clone();
        }
    }
    for note in &mut graph.notes {
        if let Some(mapped) = remap.get(&note.node_id) {
            note.node_id = mapped.clone();
        }
    }
}

fn normalize_alias_token(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect::<String>()
}

fn map_node_type_alias(value: &str) -> Option<&'static str> {
    match normalize_alias_token(value).as_str() {
        "feature" | "features" => Some("Feature"),
        "concept" | "concepts" => Some("Concept"),
        "interface" | "interfaces" | "iface" => Some("Interface"),
        "process" | "processes" => Some("Process"),
        "datastore" | "datastores" | "data" | "datastorage" => Some("DataStore"),
        "attribute" | "attributes" => Some("Attribute"),
        "entity" | "entities" => Some("Entity"),
        "note" | "notes" => Some("Note"),
        "rule" | "rules" => Some("Rule"),
        "convention" | "conventions" => Some("Convention"),
        "bug" | "bugs" => Some("Bug"),
        "decision" | "decisions" => Some("Decision"),
        "openquestion" | "question" | "questions" => Some("OpenQuestion"),
        "claim" | "claims" => Some("Claim"),
        "insight" | "insights" => Some("Insight"),
        "reference" | "references" | "ref" | "refs" => Some("Reference"),
        "term" | "terms" => Some("Term"),
        "status" | "statuses" => Some("Status"),
        "doubt" | "doubts" => Some("Doubt"),
        _ => None,
    }
}

fn map_relation_alias(value: &str) -> Option<&'static str> {
    match normalize_alias_token(value).as_str() {
        "documentedin" | "documents" => Some("DOCUMENTED_IN"),
        "has" => Some("HAS"),
        "triggers" => Some("TRIGGERS"),
        "affectedby" | "affects" => Some("AFFECTED_BY"),
        "readsfrom" | "reads" | "storedin" => Some("READS_FROM"),
        "governedby" | "governs" => Some("GOVERNED_BY"),
        "dependson" | "depends" | "?" => Some("DEPENDS_ON"),
        "availablein" => Some("AVAILABLE_IN"),
        "supports" => Some("SUPPORTS"),
        "summarizes" => Some("SUMMARIZES"),
        "relatedto" | "doubtd" => Some("RELATED_TO"),
        "contradicts" | "contradictsx" => Some("CONTRADICTS"),
        "createdby" | "creates" => Some("CREATED_BY"),
        "decidedby" => Some("DECIDED_BY"),
        "uses" => Some("USES"),
        "transitions" => Some("TRANSITIONS"),
        "available" => Some("AVAILABLE_IN"),
        _ => None,
    }
}

fn sanitize_custom_key(value: &str) -> String {
    let mut out: String = value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .flat_map(char::to_lowercase)
        .collect();
    if out.len() < 2 {
        out = format!("x{out}");
    }
    if out.len() > 10 {
        out.truncate(10);
    }
    out
}

impl RedbGraphStore {
    pub fn new_with_config(
        cwd: &Path,
        graph_root: &Path,
        config: Option<(PathBuf, KgConfig)>,
    ) -> Result<Self> {
        Ok(Self {
            cwd: cwd.to_path_buf(),
            graph_root: graph_root.to_path_buf(),
            config,
        })
    }

    fn config_graph_dirs(&self) -> Vec<PathBuf> {
        self.config
            .as_ref()
            .map(|(config_path, config)| config.graph_dirs(config_path))
            .unwrap_or_default()
    }

    fn config_graph_path(&self, graph: &str) -> Option<PathBuf> {
        self.config
            .as_ref()
            .and_then(|(config_path, config)| config.graph_path(config_path, graph))
    }

    fn config_alias_names(&self) -> Vec<String> {
        self.config
            .as_ref()
            .map(|(_, config)| config.graphs.keys().cloned().collect())
            .unwrap_or_default()
    }

    fn open_db(&self, path: &Path) -> Result<redb::Database> {
        if path.exists() {
            redb::Database::open(path)
                .with_context(|| format!("failed to open redb: {}", path.display()))
        } else {
            redb::Database::create(path)
                .with_context(|| format!("failed to create redb: {}", path.display()))
        }
    }
}

impl GraphStore for JsonGraphStore {
    fn create_graph_path(&self, graph_name: &str) -> PathBuf {
        let ext = if self.force_legacy_json { "json" } else { "kg" };
        self.graph_root.join(format!("{graph_name}.{ext}"))
    }

    fn create_graph(&self, graph_name: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.graph_root)?;
        let path = self.create_graph_path(graph_name);
        let legacy_json_path = self.graph_root.join(format!("{graph_name}.json"));
        let native_kg_path = self.graph_root.join(format!("{graph_name}.kg"));
        if legacy_json_path.exists() || native_kg_path.exists() {
            bail!("graph already exists: {}", graph_name);
        }
        if path.exists() {
            bail!("graph already exists: {}", path.display());
        }
        let graph = GraphFile::new(graph_name);
        graph.save(&path)?;
        Ok(path)
    }

    fn resolve_graph_path(&self, graph: &str) -> Result<PathBuf> {
        if let Some(path) = self.config_graph_path(graph)
            && existing_graph_file(&path)?
        {
            if !self.force_legacy_json
                && path.extension().and_then(|ext| ext.to_str()) == Some("json")
            {
                let kg_path = path.with_extension("kg");
                if let Some(resolved) = self.resolve_json_or_kg(path.clone(), kg_path)? {
                    return Ok(resolved);
                }
            }
            return canonicalize_graph_path(&path, &self.cwd, false);
        }
        for config_graph_dir in self.config_graph_dirs() {
            let direct = config_graph_dir.join(graph);
            let json = config_graph_dir.join(format!("{graph}.json"));
            let kg = config_graph_dir.join(format!("{graph}.kg"));
            if existing_graph_file(&direct)? {
                return canonicalize_graph_path(&direct, &self.cwd, false);
            }
            if let Some(path) = self.resolve_json_or_kg(json, kg)? {
                return Ok(path);
            }
        }

        // A relative path is resolved against the caller-provided workspace,
        // never against the process cwd.
        let raw = PathBuf::from(graph);
        let explicit = if raw.is_absolute() {
            raw
        } else {
            self.cwd.join(raw)
        };
        let candidates = [explicit, self.graph_root.join(graph)];
        for candidate in candidates {
            if existing_graph_file(&candidate)? {
                return canonicalize_graph_path(&candidate, &self.cwd, false);
            }
        }
        if let Some(path) = self.resolve_json_or_kg(
            self.cwd.join(format!("{graph}.json")),
            self.cwd.join(format!("{graph}.kg")),
        )? {
            return Ok(path);
        }
        if let Some(path) = self.resolve_json_or_kg(
            self.graph_root.join(format!("{graph}.json")),
            self.graph_root.join(format!("{graph}.kg")),
        )? {
            return Ok(path);
        }
        if self.force_legacy_json {
            let fallback = self.cwd.join(format!("graph-example-{graph}.json"));
            if existing_graph_file(&fallback)? {
                return canonicalize_graph_path(&fallback, &self.cwd, false);
            }
        }
        bail!("graph not found: {graph}")
    }

    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>> {
        Ok(self.list_graphs_with_diagnostics()?.graphs)
    }

    fn list_graphs_with_diagnostics(&self) -> Result<GraphInventory> {
        build_inventory(
            self,
            &self.graph_root,
            &self.cwd,
            &self.config_graph_dirs(),
            &self.config_alias_names(),
            &["json", "kg"],
        )
    }

    fn load_graph(&self, path: &Path) -> Result<LoadedGraph> {
        let path = canonicalize_graph_path(path, &self.cwd, false)?;
        let (graph, source_fingerprint) = GraphFile::load_read_snapshot(&path)?;
        Ok(LoadedGraph {
            graph,
            source_fingerprint,
            path,
        })
    }

    fn load_graph_for_mutation(&self, path: &Path) -> Result<LoadedGraph> {
        let path = canonicalize_graph_path(path, &self.cwd, true)?;
        let (mut graph, source_fingerprint) = GraphFile::load_for_mutation(&path)?;
        // A named legacy JSON graph is normalized for its migration now, so a
        // legacy alias cannot fail the validation that precedes its first write.
        if !self.force_legacy_json && path.extension().and_then(|ext| ext.to_str()) == Some("json")
        {
            normalize_migrated_graph(&mut graph);
            renormalize_migrated_ids(&mut graph);
        }
        Ok(LoadedGraph {
            graph,
            source_fingerprint,
            path,
        })
    }

    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<StorageOutcome> {
        let path = canonicalize_graph_path(path, &self.cwd, true)?;
        if !self.force_legacy_json && path.extension().and_then(|ext| ext.to_str()) == Some("json")
        {
            let kg_path = path.with_extension("kg");
            return self.migrate_json_to_kg(&path, &kg_path, graph);
        }

        let save = graph.save_with_outcome(&path)?;
        let mut outcome = StorageOutcome::committed(path.clone());
        if let Some(warning) = save.backup_warning {
            outcome.warning(
                warning_code::BACKUP,
                format!("previous backup could not be written: {warning}"),
            );
        }
        if let Some(warning) = save.rotating_backup_warning {
            outcome.warning(
                warning_code::BACKUP,
                format!("rotating backup failed: {warning}"),
            );
        }
        if let Some(warning) = save.dir_sync_warning {
            outcome.status = CommitStatus::DurabilityUncertain;
            outcome.warning(
                warning_code::DIR_SYNC,
                format!("directory sync failed after commit; durability is uncertain: {warning}"),
            );
        }
        if let Err(error) = crate::kg_sidecar::ensure_kgindex_fresh(&path) {
            outcome.warning(
                warning_code::INDEX,
                format!("committed graph but the offset index was not refreshed: {error:#}"),
            );
        }
        Ok(outcome)
    }
}

impl GraphStore for RedbGraphStore {
    fn create_graph_path(&self, graph_name: &str) -> PathBuf {
        self.graph_root.join(format!("{graph_name}.db"))
    }

    fn create_graph(&self, graph_name: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(&self.graph_root)?;
        let path = self.create_graph_path(graph_name);
        if path.exists() {
            bail!("graph already exists: {}", path.display());
        }
        let graph = GraphFile::new(graph_name);
        self.save_graph(&path, &graph)?;
        Ok(path)
    }

    fn resolve_graph_path(&self, graph: &str) -> Result<PathBuf> {
        if let Some(path) = self.config_graph_path(graph)
            && existing_graph_file(&path)?
        {
            return canonicalize_graph_path(&path, &self.cwd, false);
        }
        for config_graph_dir in self.config_graph_dirs() {
            let direct = config_graph_dir.join(graph);
            let db = config_graph_dir.join(format!("{graph}.db"));
            if existing_graph_file(&direct)? {
                return canonicalize_graph_path(&direct, &self.cwd, false);
            }
            if existing_graph_file(&db)? {
                return canonicalize_graph_path(&db, &self.cwd, false);
            }
        }

        let raw = PathBuf::from(graph);
        let explicit = if raw.is_absolute() {
            raw
        } else {
            self.cwd.join(raw)
        };
        let candidates = [
            explicit,
            self.cwd.join(format!("{graph}.db")),
            self.graph_root.join(graph),
            self.graph_root.join(format!("{graph}.db")),
        ];
        for candidate in candidates {
            if existing_graph_file(&candidate)? {
                return canonicalize_graph_path(&candidate, &self.cwd, false);
            }
        }
        bail!("graph not found: {graph}")
    }

    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>> {
        Ok(self.list_graphs_with_diagnostics()?.graphs)
    }

    fn list_graphs_with_diagnostics(&self) -> Result<GraphInventory> {
        build_inventory(
            self,
            &self.graph_root,
            &self.cwd,
            &self.config_graph_dirs(),
            &self.config_alias_names(),
            &["db"],
        )
    }

    fn load_graph(&self, path: &Path) -> Result<LoadedGraph> {
        let path = canonicalize_graph_path(path, &self.cwd, false)?;
        let (graph, source_fingerprint) = load_redb_snapshot(&path)?;
        Ok(LoadedGraph {
            graph,
            source_fingerprint,
            path,
        })
    }

    fn load_graph_for_mutation(&self, path: &Path) -> Result<LoadedGraph> {
        let path = canonicalize_graph_path(path, &self.cwd, true)?;
        let (graph, source_fingerprint) = load_redb_snapshot(&path)?;
        Ok(LoadedGraph {
            graph,
            source_fingerprint,
            path,
        })
    }

    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<StorageOutcome> {
        let path = canonicalize_graph_path(path, &self.cwd, true)?;
        let mut snapshot = graph.clone();
        snapshot.refresh_counts();
        let raw = serde_json::to_string_pretty(&snapshot).context("failed to serialize graph")?;
        let db = self.open_db(&path)?;
        let write_txn = db
            .begin_write()
            .context("failed to start redb write transaction")?;
        {
            let mut table = write_txn
                .open_table(REDB_GRAPH_TABLE)
                .context("failed to open graph table")?;
            table.insert(REDB_GRAPH_KEY, raw.as_bytes())?;
        }
        // Failure before the transaction commits leaves the previous graph in
        // place; after the commit the mutation is durable and only derived
        // artifacts may still fail.
        crate::fault::check(crate::fault::Seam::PreCommit)?;
        write_txn.commit().context("failed to commit redb")?;
        drop(db);

        let mut outcome = StorageOutcome::committed(path.clone());
        if let Err(error) = crate::graph::sync_graph_directory(&path) {
            outcome.status = CommitStatus::DurabilityUncertain;
            outcome.warning(
                warning_code::DIR_SYNC,
                format!("directory sync failed after commit; durability is uncertain: {error:#}"),
            );
        }

        // The redb transaction above is the commit point. The BM25 sidecar is
        // derived data: a failure to publish it must not report the committed
        // mutation as failed, and the next read must not trust the stale index.
        let fingerprint = crate::fingerprint::content_fingerprint(raw.as_bytes());
        if let Err(error) = publish_bm25_index(&path, &snapshot, &fingerprint) {
            outcome.warning(
                warning_code::INDEX,
                format!(
                    "graph {} committed but the search index was not updated: {error:#}",
                    path.display()
                ),
            );
        }

        Ok(outcome)
    }
}

fn load_redb_snapshot(path: &Path) -> Result<(GraphFile, String)> {
    let db = if path.exists() {
        redb::Database::open(path)
            .with_context(|| format!("failed to open redb: {}", path.display()))?
    } else {
        bail!("graph not found: {}", path.display());
    };
    let read_txn = db
        .begin_read()
        .context("failed to start redb read transaction")?;
    let table = read_txn
        .open_table(REDB_GRAPH_TABLE)
        .context("missing graph table")?;
    let raw = table
        .get(REDB_GRAPH_KEY)
        .context("failed to read graph entry")?
        .ok_or_else(|| anyhow::anyhow!("graph entry missing"))?;
    let raw_bytes = raw.value().to_vec();
    let fingerprint = crate::fingerprint::content_fingerprint(&raw_bytes);
    let raw_str = std::str::from_utf8(&raw_bytes).context("invalid UTF-8 in graph entry")?;
    let mut graph: GraphFile = serde_json::from_str(raw_str).map_err(|error| {
        anyhow::anyhow!(
            "invalid graph JSON in redb: {} at line {}, column {}\n{}",
            path.display(),
            error.line(),
            error.column(),
            raw_str
                .lines()
                .nth(error.line().saturating_sub(1))
                .map(|line| {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        "fragment: <empty line>".to_owned()
                    } else {
                        format!("fragment: {trimmed}")
                    }
                })
                .unwrap_or_else(|| "fragment: <unavailable>".to_owned())
        )
    })?;
    graph.refresh_counts();
    Ok((graph, fingerprint))
}

fn publish_bm25_index(graph_path: &Path, graph: &GraphFile, fingerprint: &str) -> Result<()> {
    crate::fault::check(crate::fault::Seam::IndexWrite)?;
    let index_path = redb_index_path(graph_path);
    let indexed = Bm25Index::indexed_content_fingerprint(graph);
    let build = Bm25Index::build_fingerprint();
    let normalization = crate::text_norm::normalization_fingerprint();
    // Reuse the derived index when its exact indexed content and build inputs
    // are unchanged. Changes to edges, importance or validity dates do not feed
    // a BM25 document, so only the graph-bytes fingerprint needs refreshing.
    if let Some(stored) = Bm25Index::stored_identity(&index_path)
        && stored.format_version == crate::index::INDEX_FORMAT_VERSION
        && stored.indexed_fingerprint == indexed
        && stored.build_fingerprint == build
        && stored.normalization_fingerprint == normalization
    {
        if stored.source_fingerprint == fingerprint {
            return Ok(());
        }
        return Bm25Index::update_source_fingerprint(&index_path, fingerprint);
    }
    let mut index = Bm25Index::build(graph);
    index.source_fingerprint = fingerprint.to_owned();
    publish_file_atomically(&index_path, |tmp| index.save(tmp))
}

/// Write a derived file through a same-directory temp path and rename it into
/// place, so readers never observe a half-written cache.
fn publish_file_atomically(dest: &Path, write: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let file_name = dest
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "cache".to_owned());
    let tmp = dest.with_file_name(format!(".{file_name}.tmp.{}.{unique}", std::process::id()));
    let result = write(&tmp).and_then(|()| {
        std::fs::rename(&tmp, dest).with_context(|| format!("failed to publish {}", dest.display()))
    });
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Load the persisted BM25 index only when it matches the exact snapshot that
/// was already loaded for this operation. The graph bytes are never reread.
pub fn load_graph_index(
    graph_path: &Path,
    graph: &GraphFile,
    source_fingerprint: &str,
) -> Result<Option<Bm25Index>> {
    let index_path = redb_index_path(graph_path);
    if !index_path.exists() {
        return Ok(None);
    }
    let indexed = Bm25Index::indexed_content_fingerprint(graph);
    let build = Bm25Index::build_fingerprint();
    match Bm25Index::load_verified(&index_path, source_fingerprint, &indexed, &build) {
        Ok(Some(index)) => Ok(Some(index)),
        Ok(None) => {
            eprintln!(
                "warning: ignoring stale search index {} (graph snapshot, identity or index format changed)",
                index_path.display()
            );
            Ok(None)
        }
        Err(error) => {
            eprintln!(
                "warning: ignoring unreadable search index {}: {error}",
                index_path.display()
            );
            Ok(None)
        }
    }
}

fn redb_index_path(graph_path: &Path) -> PathBuf {
    let stem = graph_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("graph");
    let ext = graph_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("db");
    crate::cache_paths::cache_root_for_graph(graph_path).join(format!("{stem}.{ext}.index.db"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::{GraphFile, Node, NodeProperties};
    use std::sync::{Arc, Barrier};

    const REDB_TEST_TABLE: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("graph");
    const REDB_TEST_KEY: &str = "current";

    fn temp_store() -> (tempfile::TempDir, RedbGraphStore) {
        let dir = tempfile::tempdir().expect("tempdir");
        let store =
            RedbGraphStore::new_with_config(dir.path(), dir.path(), None).expect("redb store");
        (dir, store)
    }

    fn graph_with_node(name: &str) -> GraphFile {
        let mut graph = GraphFile::new("snapshot");
        graph.nodes.push(Node {
            id: "concept:alpha".to_owned(),
            r#type: "Concept".to_owned(),
            name: name.to_owned(),
            properties: NodeProperties {
                description: "text used by the index".to_owned(),
                provenance: "U".to_owned(),
                ..NodeProperties::default()
            },
            source_files: vec!["DOC unit".to_owned()],
        });
        graph.refresh_counts();
        graph
    }

    #[test]
    fn hand_authored_redb_fixture_preserves_generated_metadata() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("legacy.db");
        let raw = r#"{
          "metadata": {"name": "legacy", "schema_version": 1, "version": "1.0", "description": "x", "node_count": 2, "edge_count": 0},
          "nodes": [
            {"id": "^:graph_info", "type": "^", "name": "graph_info", "properties": {"description": "meta", "key_facts": ["schema_version=2","graph_uuid=00112233445566778899aabbccddeeff"], "provenance": "U", "importance": 0.5}, "source_files": ["DOC .kg/internal/graph_info"]},
            {"id": "GDIR:src", "type": "GDIR", "name": "src", "properties": {"description": "generated", "domain_area": "legacy_scan", "provenance": "U", "confidence": 0.75, "created_at": "2026-01-02T03:04:05Z", "importance": 0.9, "alias": ["source tree"], "valid_from": "2025-01-01", "valid_to": "2027-01-01"}, "source_files": ["SOURCECODE docs/src"]}
          ],
          "edges": [],
          "notes": []
        }"#;
        let db = redb::Database::create(&path).expect("create redb");
        let write = db.begin_write().expect("write");
        {
            let mut table = write.open_table(REDB_TEST_TABLE).expect("table");
            table.insert(REDB_TEST_KEY, raw.as_bytes()).expect("insert");
        }
        write.commit().expect("commit");
        drop(db);

        let store = RedbGraphStore::new_with_config(dir.path(), dir.path(), None).expect("store");
        let loaded = store.load_graph(&path).expect("load fixture").graph;
        let generated = loaded.node_by_id("GDIR:src").expect("generated node");
        assert_eq!(generated.properties.domain_area, "legacy_scan");
        assert_eq!(generated.properties.confidence, Some(0.75));
        assert_eq!(generated.properties.created_at, "2026-01-02T03:04:05Z");
        assert_eq!(generated.properties.importance, 0.9);
        assert_eq!(generated.properties.valid_from, "2025-01-01");
        assert_eq!(generated.properties.valid_to, "2027-01-01");
        assert_eq!(
            generated.source_files,
            vec!["SOURCECODE docs/src".to_owned()]
        );

        store.save_graph(&path, &loaded).expect("save");
        let reloaded = store.load_graph(&path).expect("reload").graph;
        let generated = reloaded.node_by_id("GDIR:src").expect("generated node");
        assert_eq!(generated.properties.domain_area, "legacy_scan");
        assert_eq!(generated.properties.confidence, Some(0.75));
        assert_eq!(generated.properties.created_at, "2026-01-02T03:04:05Z");
        assert_eq!(generated.properties.importance, 0.9);
        assert_eq!(generated.properties.valid_from, "2025-01-01");
        assert_eq!(generated.properties.valid_to, "2027-01-01");
        assert_eq!(
            generated.source_files,
            vec!["SOURCECODE docs/src".to_owned()]
        );
    }

    #[test]
    fn relative_path_uses_the_provided_workspace_not_process_cwd() {
        let dir = tempfile::tempdir().expect("tempdir");
        let base = dir.path().join("workspace");
        std::fs::create_dir_all(&base).expect("workspace");
        let graph = base.join("graph.kg");
        std::fs::write(&graph, "@ K:x\nN X\nD Desc\nV 0.5\nP U\n").expect("write graph");

        let resolved =
            canonicalize_graph_path(Path::new("graph.kg"), &base, false).expect("resolve");
        assert_eq!(resolved, std::fs::canonicalize(&graph).expect("canonical"));
    }

    #[test]
    fn index_from_snapshot_a_is_never_used_for_snapshot_b() {
        let (_dir, store) = temp_store();
        let path = _dir.path().join("snapshot.db");
        store
            .save_graph(&path, &graph_with_node("alpha text"))
            .expect("save A");
        let snapshot_a = store.load_graph(&path).expect("load A");
        let index_a = load_graph_index(&path, &snapshot_a.graph, &snapshot_a.source_fingerprint)
            .expect("load index A")
            .expect("index A valid");

        store
            .save_graph(&path, &graph_with_node("beta text"))
            .expect("save B");
        assert!(
            load_graph_index(&path, &snapshot_a.graph, &snapshot_a.source_fingerprint)
                .expect("load index A after B")
                .is_none(),
            "an index built for B must not be adopted for snapshot A"
        );
        let snapshot_b = store.load_graph(&path).expect("load B");
        let index_b = load_graph_index(&path, &snapshot_b.graph, &snapshot_b.source_fingerprint)
            .expect("load index B")
            .expect("index B valid");
        assert_eq!(index_a.doc_count, index_b.doc_count);
    }

    #[test]
    fn same_basename_graphs_keep_separate_index_namespaces() {
        let left = tempfile::tempdir().expect("left");
        let right = tempfile::tempdir().expect("right");
        let left_store =
            RedbGraphStore::new_with_config(left.path(), left.path(), None).expect("left store");
        let right_store =
            RedbGraphStore::new_with_config(right.path(), right.path(), None).expect("right store");
        let left_path = left.path().join("graph.db");
        let right_path = right.path().join("graph.db");
        left_store
            .save_graph(&left_path, &graph_with_node("left text"))
            .expect("left save");
        right_store
            .save_graph(&right_path, &graph_with_node("right text"))
            .expect("right save");

        assert_ne!(
            redb_index_path(&left_path),
            redb_index_path(&right_path),
            "same basename in different directories must not share a cache"
        );
        let left_loaded = left_store.load_graph(&left_path).expect("left load");
        let right_loaded = right_store.load_graph(&right_path).expect("right load");
        assert!(
            load_graph_index(
                &left_path,
                &left_loaded.graph,
                &left_loaded.source_fingerprint
            )
            .expect("left index")
            .is_some()
        );
        assert!(
            load_graph_index(
                &right_path,
                &right_loaded.graph,
                &right_loaded.source_fingerprint
            )
            .expect("right index")
            .is_some()
        );
    }

    #[test]
    fn json_and_kg_snapshots_fingerprint_exactly_the_loaded_bytes() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = JsonGraphStore::new_with_config(dir.path(), dir.path(), None, false)
            .expect("json store");
        let path = dir.path().join("snapshot.kg");
        store
            .save_graph(&path, &graph_with_node("alpha text"))
            .expect("save A");
        let snapshot_a = store.load_graph(&path).expect("load A");
        assert!(
            load_graph_index(&path, &snapshot_a.graph, &snapshot_a.source_fingerprint)
                .expect("index lookup")
                .is_none(),
            "a .kg graph without a persisted index falls back in memory"
        );

        store
            .save_graph(&path, &graph_with_node("beta text"))
            .expect("save B");
        let snapshot_b = store.load_graph(&path).expect("load B");
        assert_ne!(
            snapshot_a.source_fingerprint, snapshot_b.source_fingerprint,
            "same node count with changed text must have a different fingerprint"
        );
        assert_eq!(
            snapshot_b.graph.nodes.len(),
            snapshot_a.graph.nodes.len(),
            "the snapshot race fixture must keep the node count equal"
        );
    }

    #[test]
    fn barrier_controlled_reader_does_not_mix_writer_b_into_snapshot_a() {
        let (_dir, store) = temp_store();
        let path = _dir.path().join("barrier.db");
        store
            .save_graph(&path, &graph_with_node("alpha text"))
            .expect("save A");
        let (snapshot_tx, snapshot_rx) = std::sync::mpsc::channel();
        let writer_done = Arc::new(Barrier::new(2));
        let path_for_reader = path.clone();
        let done = Arc::clone(&writer_done);
        let workspace = _dir.path().to_path_buf();

        let reader = std::thread::spawn(move || {
            let store = RedbGraphStore::new_with_config(&workspace, &workspace, None)
                .expect("reader store");
            let snapshot = store.load_graph(&path_for_reader).expect("reader load");
            let snapshot_a = snapshot.clone();
            snapshot_tx.send(snapshot).expect("send snapshot");
            done.wait();
            // The writer committed B in between. Cache lookup must still be
            // evaluated against the snapshot loaded before that boundary.
            load_graph_index(
                &path_for_reader,
                &snapshot_a.graph,
                &snapshot_a.source_fingerprint,
            )
            .expect("load index for A")
        });

        // Wait deterministically until the reader has loaded snapshot A.
        let snapshot_a = snapshot_rx.recv().expect("snapshot A");
        store
            .save_graph(&path, &graph_with_node("beta text"))
            .expect("writer save B");
        writer_done.wait();

        let result = reader.join().expect("reader");
        assert!(result.is_none(), "reader A must not use writer B's index");
        assert!(
            load_graph_index(&path, &snapshot_a.graph, &snapshot_a.source_fingerprint)
                .expect("load index for A")
                .is_none(),
            "reader A must not use writer B's index"
        );
    }

    fn write_json_graph(path: &Path, name: &str) {
        let graph = GraphFile::new(name);
        std::fs::write(
            path,
            serde_json::to_string_pretty(&graph).expect("serialize graph fixture"),
        )
        .expect("write json graph fixture");
    }

    fn snapshot_bytes(paths: &[PathBuf]) -> Vec<(PathBuf, Vec<u8>)> {
        paths
            .iter()
            .map(|path| {
                (
                    path.clone(),
                    std::fs::read(path).expect("snapshot graph bytes"),
                )
            })
            .collect()
    }

    fn assert_bytes_unchanged(before: &[(PathBuf, Vec<u8>)]) {
        for (path, bytes) in before {
            assert_eq!(
                &std::fs::read(path).expect("reread graph bytes"),
                bytes,
                "graph bytes changed for {}",
                path.display()
            );
        }
    }

    #[test]
    fn json_inventory_advertises_only_readable_graphs_matching_the_resolver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = dir.path().join("ws");
        // The usual deployment shape: the default graph root is the
        // workspace graph directory itself (HOME == cwd for MCP sessions).
        let root = cwd.join(".kg").join("graphs");
        std::fs::create_dir_all(&root).expect("graph root");
        let store = JsonGraphStore::new_with_config(&cwd, &root, None, false).expect("json store");

        let valid_kg = root.join("valid_kg.kg");
        store
            .save_graph(&valid_kg, &GraphFile::new("valid_kg"))
            .expect("save native graph");
        let valid_json = root.join("valid_json.json");
        write_json_graph(&valid_json, "valid_json");
        let valid_in_cwd = cwd.join(".kg").join("graphs").join("valid_in_cwd.kg");
        store
            .save_graph(&valid_in_cwd, &GraphFile::new("valid_in_cwd"))
            .expect("save cwd graph");

        std::fs::create_dir_all(root.join(".git")).expect(".git dir");
        std::fs::write(root.join("README.md"), "# not a graph\n").expect("readme");
        std::fs::write(root.join("random.json"), "{\"hello\":\"world\"}\n").expect("random json");
        let corrupt = root.join("corrupt.kg");
        std::fs::write(&corrupt, [0xff, 0xfe, 0x00, 0x01]).expect("corrupt kg");
        std::fs::create_dir_all(root.join("fake_dir.kg")).expect("directory with graph suffix");
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("missing_target.kg"), root.join("dangling.kg"))
            .expect("dangling symlink");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&valid_kg, root.join("linked.kg")).expect("valid symlink");

        let before = snapshot_bytes(&[valid_kg.clone(), valid_json.clone(), corrupt.clone()]);
        let graphs = store.list_graphs().expect("list json graphs");
        assert_bytes_unchanged(&before);

        let names: Vec<&str> = graphs.iter().map(|(name, _)| name.as_str()).collect();
        #[cfg(unix)]
        assert_eq!(
            names,
            vec!["linked", "valid_in_cwd", "valid_json", "valid_kg"]
        );
        #[cfg(not(unix))]
        assert_eq!(names, vec!["valid_in_cwd", "valid_json", "valid_kg"]);

        for (name, path) in &graphs {
            let resolved = store
                .resolve_graph_path_readonly(name)
                .expect("advertised name resolves");
            assert_eq!(
                path, &resolved,
                "advertised path for {name} differs from resolver output"
            );
            store
                .load_graph_readonly(path)
                .expect("advertised graph is readable");
        }
    }

    #[test]
    fn json_inventory_honors_alias_config_dirs_and_selected_corruption() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = dir.path().join("ws");
        let root = dir.path().join("root");
        let extra = dir.path().join("extra");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&root).expect("graph root");
        std::fs::create_dir_all(&extra).expect("config graph dir");

        // Native beats legacy for the same stem in the same root.
        write_json_graph(&root.join("dup.json"), "dup");
        std::fs::write(root.join("dup.kg"), "@ K:dup\nN X\nD Desc\nV 0.5\nP U\n")
            .expect("native dup");
        // Selected native file is corrupt: no silent fallback to the valid JSON.
        write_json_graph(&root.join("corrupt_first.json"), "corrupt_first");
        std::fs::write(root.join("corrupt_first.kg"), [0xff, 0xfe, 0x00]).expect("corrupt native");
        // Configured directory wins over the default root for `shared`.
        std::fs::write(
            extra.join("shared.kg"),
            "@ K:shared\nN X\nD Desc\nV 0.5\nP U\n",
        )
        .expect("shared in config dir");
        std::fs::write(root.join("shared.kg"), [0xff, 0xfe, 0x00]).expect("corrupt shared in root");
        // Alias points at a JSON file whose stem differs from the alias name.
        let real = extra.join("real.json");
        write_json_graph(&real, "real");

        let mut config = KgConfig {
            graph_dirs: vec![extra.clone()],
            ..Default::default()
        };
        config.graphs.insert("aliased".to_owned(), real.clone());
        config
            .graphs
            .insert("second_alias".to_owned(), real.clone());
        let config_path = cwd.join(".kg.toml");
        let store =
            JsonGraphStore::new_with_config(&cwd, &root, Some((config_path, config)), false)
                .expect("json store");

        let before = snapshot_bytes(&[real.clone(), extra.join("shared.kg")]);
        let graphs = store.list_graphs().expect("list json graphs");
        assert_bytes_unchanged(&before);

        let by_name: std::collections::HashMap<&str, &PathBuf> = graphs
            .iter()
            .map(|(name, path)| (name.as_str(), path))
            .collect();
        assert!(
            !by_name.contains_key("corrupt_first"),
            "corrupt selected graph must not be advertised via its valid alternative: {graphs:?}"
        );
        assert_eq!(
            by_name.get("dup").expect("dup advertised"),
            &&store
                .resolve_graph_path_readonly("dup")
                .expect("dup resolves")
        );
        assert!(
            by_name["dup"].extension().is_some_and(|ext| ext == "kg"),
            "native format must win over legacy JSON: {:?}",
            by_name["dup"]
        );
        assert_eq!(
            by_name.get("shared").expect("shared advertised"),
            &&store
                .resolve_graph_path_readonly("shared")
                .expect("shared resolves")
        );
        assert_eq!(
            by_name.get("aliased").expect("alias advertised"),
            &&std::fs::canonicalize(&real).expect("canonical real")
        );
        assert_eq!(
            by_name.get("second_alias"),
            by_name.get("aliased"),
            "both aliases target the same selected file"
        );
        for (name, path) in &graphs {
            assert_eq!(
                path,
                &store
                    .resolve_graph_path_readonly(name)
                    .expect("advertised name resolves"),
                "advertised path for {name} differs from resolver output"
            );
        }
    }

    #[test]
    fn redb_inventory_advertises_only_readable_graphs_matching_the_resolver() {
        let dir = tempfile::tempdir().expect("tempdir");
        let cwd = dir.path().join("ws");
        let root = dir.path().join("root");
        std::fs::create_dir_all(&cwd).expect("cwd");
        std::fs::create_dir_all(&root).expect("graph root");
        let store = RedbGraphStore::new_with_config(&cwd, &root, None).expect("redb store");

        let valid = root.join("valid.db");
        store
            .save_graph(&valid, &GraphFile::new("valid"))
            .expect("save redb graph");
        let bogus = root.join("bogus.db");
        std::fs::write(&bogus, [0xde_u8; 128]).expect("bogus db");
        std::fs::create_dir_all(root.join("fake_dir.db")).expect("directory with db suffix");
        write_json_graph(&root.join("ignored.json"), "ignored");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&valid, root.join("linked.db")).expect("valid symlink");

        let before = snapshot_bytes(&[valid.clone(), bogus.clone()]);
        let graphs = store.list_graphs().expect("list redb graphs");
        assert_bytes_unchanged(&before);

        #[cfg(unix)]
        let expected = vec!["linked", "valid"];
        #[cfg(not(unix))]
        let expected = vec!["valid"];
        let names: Vec<&str> = graphs.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, expected);
        for (name, path) in &graphs {
            assert_eq!(
                path,
                &store
                    .resolve_graph_path_readonly(name)
                    .expect("advertised name resolves"),
                "advertised path for {name} differs from resolver output"
            );
        }
    }
}
