use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::time_util;
use anyhow::{Context, Result};

fn is_kg_graph(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()) == Some("kg")
}

pub fn kglog_path(graph_path: &Path) -> Option<PathBuf> {
    if is_kg_graph(graph_path) {
        let stem = graph_path.file_stem()?.to_str()?;
        Some(crate::cache_paths::cache_root_for_graph(graph_path).join(format!("{stem}.kglog")))
    } else {
        None
    }
}

pub fn kgindex_path(graph_path: &Path) -> Option<PathBuf> {
    if is_kg_graph(graph_path) {
        let stem = graph_path.file_stem()?.to_str()?;
        Some(crate::cache_paths::cache_root_for_graph(graph_path).join(format!("{stem}.kgindex")))
    } else {
        None
    }
}

pub fn append_hit_with_uid(graph_path: &Path, user_short_uid: &str, node_id: &str) -> Result<()> {
    append_kglog_line(graph_path, user_short_uid, 'H', node_id, None)
}

pub fn append_warning(graph_path: &Path, warning: &str) -> Result<()> {
    append_kglog_line(graph_path, "kgparse0", 'W', "-", Some(warning))
}

fn normalize_kglog_field(value: &str) -> String {
    value
        .trim()
        .replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}

fn append_kglog_line(
    graph_path: &Path,
    user_short_uid: &str,
    marker: char,
    node_id: &str,
    message: Option<&str>,
) -> Result<()> {
    let Some(path) = kglog_path(graph_path) else {
        return Ok(());
    };

    let mut line = format!(
        "{} {} {} {}",
        time_util::utc_timestamp(),
        user_short_uid,
        marker,
        node_id
    );
    if let Some(value) = message {
        line.push(' ');
        line.push_str(&normalize_kglog_field(value));
    }
    line.push('\n');

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }

    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .with_context(|| format!("failed to open kglog file: {}", path.display()))?;
    file.write_all(line.as_bytes())
        .with_context(|| format!("failed to write kglog file: {}", path.display()))?;
    Ok(())
}

pub fn ensure_kgindex_fresh(graph_path: &Path) -> Result<()> {
    let Some(index_path) = kgindex_path(graph_path) else {
        return Ok(());
    };
    let should_rebuild = if !index_path.exists() {
        true
    } else {
        let current = graph_fingerprint(graph_path)?;
        !read_index_header(&index_path)?.is_some_and(|header| header.matches(&current))
    };

    if should_rebuild {
        rebuild_kgindex(graph_path)?;
    }
    Ok(())
}

pub fn lookup_node_line(
    graph_path: &Path,
    node_id: &str,
    expected_fingerprint: &str,
) -> Option<usize> {
    let index_path = kgindex_path(graph_path)?;
    if !index_path.exists() {
        return None;
    }
    let raw = fs::read_to_string(index_path).ok()?;
    let mut lines = raw.lines();
    let header = KgIndexHeader::parse(lines.next()?)?;
    if !header.matches(expected_fingerprint) {
        return None;
    }
    for line in lines {
        let (id, line_no) = line.split_once(' ')?;
        if id == node_id {
            return line_no.trim().parse::<usize>().ok();
        }
    }
    None
}

pub fn rebuild_kgindex(graph_path: &Path) -> Result<()> {
    let Some(index_path) = kgindex_path(graph_path) else {
        return Ok(());
    };
    let raw = fs::read_to_string(graph_path)
        .with_context(|| format!("failed to read graph file: {}", graph_path.display()))?;

    let mut lines = Vec::new();
    for (idx, line) in raw.lines().enumerate() {
        if let Some(node_id) = parse_node_id_from_header(line.trim()) {
            lines.push(format!("{} {}", node_id, idx + 1));
        }
    }

    if let Some(parent) = index_path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("failed to create cache directory: {}", parent.display()))?;
    }

    let header = KgIndexHeader {
        format_version: KGINDEX_FORMAT_VERSION,
        graph_fingerprint: crate::fingerprint::content_fingerprint(raw.as_bytes()),
    }
    .render();
    let content = format!("{header}\n{}\n", lines.join("\n"));
    // Publish through a temp file so a crashed rebuild never leaves a partial
    // offset table that later looks valid.
    let tmp = index_path.with_file_name(format!(
        ".{}.tmp.{}",
        index_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "kgindex".to_owned()),
        std::process::id()
    ));
    let result = fs::write(&tmp, content)
        .with_context(|| format!("failed to write kgindex file: {}", tmp.display()))
        .and_then(|()| {
            fs::rename(&tmp, &index_path)
                .with_context(|| format!("failed to publish kgindex: {}", index_path.display()))
        });
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

const KGINDEX_FORMAT_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
struct KgIndexHeader {
    format_version: u32,
    graph_fingerprint: String,
}

impl KgIndexHeader {
    fn render(&self) -> String {
        format!(
            "# kgindex v{} {}",
            self.format_version, self.graph_fingerprint
        )
    }

    fn parse(line: &str) -> Option<Self> {
        let rest = line.strip_prefix("# kgindex v")?;
        let (version, fingerprint) = rest.split_once(' ')?;
        Some(Self {
            format_version: version.parse().ok()?,
            graph_fingerprint: fingerprint.trim().to_owned(),
        })
    }

    fn matches(&self, current_fingerprint: &str) -> bool {
        self.format_version == KGINDEX_FORMAT_VERSION
            && self.graph_fingerprint == current_fingerprint
    }
}

fn graph_fingerprint(graph_path: &Path) -> Result<String> {
    let bytes = fs::read(graph_path)
        .with_context(|| format!("failed to read graph file: {}", graph_path.display()))?;
    Ok(crate::fingerprint::content_fingerprint(&bytes))
}

fn read_index_header(index_path: &Path) -> Result<Option<KgIndexHeader>> {
    let raw = fs::read_to_string(index_path)
        .with_context(|| format!("failed to read kgindex: {}", index_path.display()))?;
    Ok(raw.lines().next().and_then(KgIndexHeader::parse))
}

fn parse_node_id_from_header(line: &str) -> Option<String> {
    let rest = line.strip_prefix("@ ")?;
    let rest = rest.trim();
    let first_colon = rest.find(':')?;
    let type_token = rest[..first_colon].trim();
    let node_token = rest[first_colon + 1..].trim();
    if node_token.is_empty() {
        return None;
    }
    if node_token.contains(':') {
        return Some(node_token.to_owned());
    }

    let prefix = crate::validate::TYPE_TO_PREFIX
        .iter()
        .find(|(typ, prefix)| {
            *prefix == type_token
                || *typ == type_token
                || crate::validate::canonical_type_code_for(typ)
                    .is_some_and(|code| code == type_token)
        })
        .map(|(_, prefix)| *prefix);

    match prefix {
        Some(prefix) => Some(format!("{prefix}:{node_token}")),
        None => Some(node_token.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::{kgindex_path, lookup_node_line, rebuild_kgindex};

    fn fingerprint(path: &std::path::Path) -> String {
        crate::fingerprint::content_fingerprint(&std::fs::read(path).expect("read graph"))
    }

    #[test]
    fn rebuild_kgindex_indexes_node_headers_only() {
        let dir = tempfile::tempdir().expect("tempdir");
        let graph_path = dir.path().join("fridge.kg");
        std::fs::write(
            &graph_path,
            "@ K:concept:refrigerator\nN Lodowka\nD Desc\n@ P:process:cooling\nN Cooling\nD Desc\n",
        )
        .expect("write graph");

        rebuild_kgindex(&graph_path).expect("build index");
        let index_path = kgindex_path(&graph_path).expect("kgindex path");
        let raw = std::fs::read_to_string(index_path).expect("read index");
        assert!(raw.contains("concept:refrigerator 1"));
        assert!(raw.contains("process:cooling 4"));
    }

    #[test]
    fn lookup_node_line_reads_existing_entry() {
        let dir = tempfile::tempdir().expect("tempdir");
        let graph_path = dir.path().join("fridge.kg");
        std::fs::write(
            &graph_path,
            "@ K:concept:refrigerator\nN Lodowka\nD Desc\n@ P:process:cooling\nN Cooling\nD Desc\n",
        )
        .expect("write graph");
        rebuild_kgindex(&graph_path).expect("build index");
        let fingerprint = fingerprint(&graph_path);

        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &fingerprint),
            Some(1)
        );
        assert_eq!(
            lookup_node_line(&graph_path, "process:cooling", &fingerprint),
            Some(4)
        );
        assert_eq!(
            lookup_node_line(&graph_path, "concept:missing", &fingerprint),
            None
        );
    }

    #[test]
    fn rebuild_kgindex_keeps_full_id_for_legacy_header_shape() {
        let dir = tempfile::tempdir().expect("tempdir");
        let graph_path = dir.path().join("legacy.kg");
        std::fs::write(
            &graph_path,
            "@ concept:refrigerator\nN Lodowka\nD Desc\n@ process:cooling\nN Cooling\nD Desc\n",
        )
        .expect("write graph");

        rebuild_kgindex(&graph_path).expect("build index");
        let fingerprint = fingerprint(&graph_path);
        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &fingerprint),
            Some(1)
        );
        assert_eq!(
            lookup_node_line(&graph_path, "process:cooling", &fingerprint),
            Some(4)
        );
    }

    #[test]
    fn stale_kgindex_is_not_used_and_is_rebuilt_on_refresh() {
        use super::ensure_kgindex_fresh;

        let dir = tempfile::tempdir().expect("tempdir");
        let graph_path = dir.path().join("stale.kg");
        std::fs::write(&graph_path, "@ K:concept:refrigerator\nN Lodowka\nD Desc\n")
            .expect("write graph");
        rebuild_kgindex(&graph_path).expect("build index");
        let first = fingerprint(&graph_path);
        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &first),
            Some(1)
        );

        std::fs::write(
            &graph_path,
            "@ K:concept:added\nN Added\nD Desc\n@ K:concept:refrigerator\nN Lodowka\nD Desc\n",
        )
        .expect("rewrite graph");
        let second = fingerprint(&graph_path);

        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &second),
            None,
            "offsets from another graph version must not be used"
        );
        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &first),
            Some(1),
            "a caller holding snapshot A may still use the index built for A"
        );

        ensure_kgindex_fresh(&graph_path).expect("refresh index");
        assert_eq!(
            lookup_node_line(&graph_path, "concept:refrigerator", &second),
            Some(4)
        );
        let raw = std::fs::read_to_string(kgindex_path(&graph_path).expect("index path"))
            .expect("read index");
        assert!(raw.starts_with("# kgindex v2 "), "unexpected header: {raw}");
    }
}
