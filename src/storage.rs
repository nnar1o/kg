use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::KgConfig;
use crate::graph::GraphFile;
use crate::index::Bm25Index;

const REDB_GRAPH_TABLE: redb::TableDefinition<&str, &[u8]> = redb::TableDefinition::new("graph");
const REDB_GRAPH_KEY: &str = "current";
pub trait GraphStore {
    /// Path a new graph would be written to, before it exists. Callers take
    /// the writer lock on this path before creating it.
    fn create_graph_path(&self, graph_name: &str) -> PathBuf;
    fn create_graph(&self, graph_name: &str) -> Result<PathBuf>;
    fn resolve_graph_path(&self, graph: &str) -> Result<PathBuf>;
    /// Resolve without any migration/write side effects (read-only callers).
    fn resolve_graph_path_readonly(&self, graph: &str) -> Result<PathBuf> {
        self.resolve_graph_path(graph)
    }
    fn resolve_graph_path_inner(&self, graph: &str, allow_migration: bool) -> Result<PathBuf> {
        if allow_migration {
            self.resolve_graph_path(graph)
        } else {
            self.resolve_graph_path_readonly(graph)
        }
    }
    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>>;
    fn load_graph(&self, path: &Path) -> Result<GraphFile>;
    /// Load without upgrading/migrating or refreshing derived sidecars.
    fn load_graph_readonly(&self, path: &Path) -> Result<GraphFile> {
        self.load_graph(path)
    }
    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<()>;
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

    fn migrate_json_to_kg(&self, json_path: &Path, kg_path: &Path) -> Result<()> {
        if kg_path.exists() {
            return Ok(());
        }
        // Lazy migration writes a graph file, so it must hold the same writer
        // lock as every other mutation of the target.
        let _lock = crate::graph_lock::acquire_for_graph(kg_path)?;
        // Another process may have migrated while this one waited for the lock.
        if kg_path.exists() {
            return Ok(());
        }
        // The source graph is the only copy of the user's data: a migration
        // cannot start unless a backup of it was written successfully.
        write_required_migration_backup(json_path)?;

        if let Some(parent) = kg_path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("failed to create directory: {}", parent.display()))?;
        }
        let mut graph = GraphFile::load(json_path).with_context(|| {
            format!(
                "failed to load source graph for migration: {}",
                json_path.display()
            )
        })?;
        let report = normalize_migrated_graph(&mut graph);
        graph.save(kg_path).with_context(|| {
            format!(
                "failed to migrate graph {} -> {}",
                json_path.display(),
                kg_path.display()
            )
        })?;
        let report_path = kg_migration_report_path(kg_path);
        if let Err(error) = write_migration_report(&report_path, json_path, kg_path, &report) {
            eprintln!("warning: graph migrated but the migration report was not written: {error}");
        }
        Ok(())
    }

    fn resolve_json_or_kg_mode(
        &self,
        json_path: PathBuf,
        kg_path: PathBuf,
        allow_migration: bool,
    ) -> Result<Option<PathBuf>> {
        if self.force_legacy_json {
            if json_path.exists() {
                return Ok(Some(json_path));
            }
            if kg_path.exists() {
                return Ok(Some(kg_path));
            }
            return Ok(None);
        }

        if kg_path.exists() {
            return Ok(Some(kg_path));
        }
        if json_path.exists() {
            if allow_migration {
                self.migrate_json_to_kg(&json_path, &kg_path)?;
                return Ok(Some(kg_path));
            }
            return Ok(Some(json_path));
        }
        Ok(None)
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

/// Copy the legacy source graph aside before a migration changes anything.
/// The backup is required: if it cannot be written the migration is refused
/// and the original graph stays untouched.
fn write_required_migration_backup(json_path: &Path) -> Result<()> {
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
    if backup_path.exists() {
        return Ok(());
    }
    crate::fault::check(crate::fault::Seam::Backup)?;
    fs::copy(json_path, &backup_path).with_context(|| {
        format!(
            "failed to back up source graph before migration: {} -> {}",
            json_path.display(),
            backup_path.display()
        )
    })?;
    Ok(())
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
        self.resolve_graph_path_inner(graph, true)
    }

    fn resolve_graph_path_readonly(&self, graph: &str) -> Result<PathBuf> {
        self.resolve_graph_path_inner(graph, false)
    }

    fn load_graph_readonly(&self, path: &Path) -> Result<GraphFile> {
        GraphFile::load(path)
    }

    fn resolve_graph_path_inner(&self, graph: &str, allow_migration: bool) -> Result<PathBuf> {
        if let Some(path) = self.config_graph_path(graph)
            && path.is_file()
        {
            if !self.force_legacy_json
                && path.extension().and_then(|ext| ext.to_str()) == Some("json")
            {
                let kg_path = path.with_extension("kg");
                if let Some(resolved) =
                    self.resolve_json_or_kg_mode(path.clone(), kg_path, allow_migration)?
                {
                    return Ok(resolved);
                }
            }
            return Ok(path);
        }
        for config_graph_dir in self.config_graph_dirs() {
            let direct = config_graph_dir.join(graph);
            let json = config_graph_dir.join(format!("{graph}.json"));
            let kg = config_graph_dir.join(format!("{graph}.kg"));
            if direct.is_file() {
                return Ok(direct);
            }
            if let Some(path) = self.resolve_json_or_kg_mode(json, kg, allow_migration)? {
                return Ok(path);
            }
        }

        let raw = PathBuf::from(graph);
        let candidates = [
            raw.clone(),
            self.cwd.join(graph),
            self.graph_root.join(graph),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        if let Some(path) = self.resolve_json_or_kg_mode(
            self.cwd.join(format!("{graph}.json")),
            self.cwd.join(format!("{graph}.kg")),
            allow_migration,
        )? {
            return Ok(path);
        }
        if let Some(path) = self.resolve_json_or_kg_mode(
            self.graph_root.join(format!("{graph}.json")),
            self.graph_root.join(format!("{graph}.kg")),
            allow_migration,
        )? {
            return Ok(path);
        }
        if self.force_legacy_json {
            let fallback = self.cwd.join(format!("graph-example-{graph}.json"));
            if fallback.is_file() {
                return Ok(fallback);
            }
        }
        bail!("graph not found: {graph}")
    }

    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>> {
        let mut dirs = vec![self.graph_root.clone(), self.cwd.join(".kg").join("graphs")];
        dirs.extend(self.config_graph_dirs());
        dirs.sort();
        dirs.dedup();

        let mut graphs: Vec<(String, PathBuf)> = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Some(ext) = path.extension().and_then(|ext| ext.to_str()) else {
                    continue;
                };
                if ext != "json" && ext != "kg" {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                graphs.push((stem.to_owned(), path));
            }
        }

        graphs.sort_by(|a, b| {
            let ext_rank = |path: &Path| -> u8 {
                match path.extension().and_then(|ext| ext.to_str()) {
                    Some("kg") => 0,
                    Some("json") => 1,
                    _ => 2,
                }
            };
            a.0.cmp(&b.0)
                .then_with(|| ext_rank(&a.1).cmp(&ext_rank(&b.1)))
                .then_with(|| a.1.cmp(&b.1))
        });
        graphs.dedup_by(|a, b| a.0 == b.0);
        Ok(graphs)
    }

    fn load_graph(&self, path: &Path) -> Result<GraphFile> {
        let (graph, needs_upgrade) = GraphFile::load_detecting_upgrade(path)?;
        let graph = if needs_upgrade {
            match GraphFile::upgrade_legacy_graph(path) {
                Ok(()) => GraphFile::load_detecting_upgrade(path)?.0,
                Err(error) => {
                    eprintln!(
                        "warning: legacy graph {} could not be upgraded in place: {error}",
                        path.display()
                    );
                    graph
                }
            }
        } else {
            graph
        };
        if let Err(error) = crate::kg_sidecar::ensure_kgindex_fresh(path) {
            eprintln!("warning: failed to refresh kgindex sidecar: {error}");
        }
        Ok(graph)
    }

    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<()> {
        graph.save(path)?;
        if let Err(error) = crate::kg_sidecar::invalidate_kgindex(path) {
            eprintln!("warning: failed to invalidate kgindex sidecar: {error}");
        }
        Ok(())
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
            && path.is_file()
        {
            return Ok(path);
        }
        for config_graph_dir in self.config_graph_dirs() {
            let direct = config_graph_dir.join(graph);
            let db = config_graph_dir.join(format!("{graph}.db"));
            if direct.is_file() {
                return Ok(direct);
            }
            if db.is_file() {
                return Ok(db);
            }
        }

        let raw = PathBuf::from(graph);
        let candidates = [
            raw.clone(),
            self.cwd.join(graph),
            self.cwd.join(format!("{graph}.db")),
            self.graph_root.join(graph),
            self.graph_root.join(format!("{graph}.db")),
        ];
        for candidate in candidates {
            if candidate.is_file() {
                return Ok(candidate);
            }
        }
        bail!("graph not found: {graph}")
    }

    fn list_graphs(&self) -> Result<Vec<(String, PathBuf)>> {
        let mut dirs = vec![self.graph_root.clone(), self.cwd.join(".kg").join("graphs")];
        dirs.extend(self.config_graph_dirs());
        dirs.sort();
        dirs.dedup();

        let mut graphs: Vec<(String, PathBuf)> = Vec::new();
        for dir in dirs {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().and_then(|ext| ext.to_str()) != Some("db") {
                    continue;
                }
                let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                    continue;
                };
                graphs.push((stem.to_owned(), path));
            }
        }

        graphs.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        graphs.dedup_by(|a, b| a.0 == b.0);
        Ok(graphs)
    }

    fn load_graph(&self, path: &Path) -> Result<GraphFile> {
        let db = self.open_db(path)?;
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
        let raw_str = std::str::from_utf8(raw.value()).context("invalid UTF-8 in graph entry")?;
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
        Ok(graph)
    }

    fn save_graph(&self, path: &Path, graph: &GraphFile) -> Result<()> {
        let mut snapshot = graph.clone();
        snapshot.refresh_counts();
        let raw = serde_json::to_string_pretty(&snapshot).context("failed to serialize graph")?;
        let db = self.open_db(path)?;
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

        // The redb transaction above is the commit point. The BM25 sidecar is
        // derived data: a failure to publish it must not report the committed
        // mutation as failed, and the next read must not trust the stale index.
        let fingerprint = crate::fingerprint::content_fingerprint(raw.as_bytes());
        if let Err(error) = publish_bm25_index(path, &snapshot, &fingerprint) {
            eprintln!(
                "warning: graph {} committed but the search index was not updated: {error}",
                path.display()
            );
        }

        Ok(())
    }
}

fn publish_bm25_index(graph_path: &Path, graph: &GraphFile, fingerprint: &str) -> Result<()> {
    crate::fault::check(crate::fault::Seam::IndexWrite)?;
    let index_path = redb_index_path(graph_path);
    // Reuse the derived index when its content is unchanged. Changes to edges,
    // importance or validity dates do not feed a BM25 document, so only the
    // graph-bytes fingerprint needs refreshing.
    if let Some((stored_source, stored_indexed)) = Bm25Index::stored_fingerprints(&index_path) {
        if stored_source == fingerprint {
            return Ok(());
        }
        if stored_indexed == Bm25Index::indexed_content_fingerprint(graph) {
            return Bm25Index::update_source_fingerprint(&index_path, fingerprint);
        }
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

fn raw_graph_bytes(graph_path: &Path) -> Result<Vec<u8>> {
    if graph_path.extension().and_then(|ext| ext.to_str()) == Some("db") {
        let db = redb::Database::open(graph_path)
            .with_context(|| format!("failed to open redb: {}", graph_path.display()))?;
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
        return Ok(raw.value().to_vec());
    }
    std::fs::read(graph_path)
        .with_context(|| format!("failed to read graph: {}", graph_path.display()))
}

pub fn load_graph_index(graph_path: &Path) -> Result<Option<Bm25Index>> {
    let index_path = redb_index_path(graph_path);
    if !index_path.exists() {
        return Ok(None);
    }
    let fingerprint = match raw_graph_bytes(graph_path) {
        Ok(bytes) => crate::fingerprint::content_fingerprint(&bytes),
        Err(_) => return Ok(None),
    };
    match Bm25Index::load_verified(&index_path, &fingerprint) {
        Ok(Some(index)) => Ok(Some(index)),
        Ok(None) => {
            eprintln!(
                "warning: ignoring stale search index {} (graph changed or index format changed)",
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
