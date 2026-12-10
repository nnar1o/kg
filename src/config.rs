#![allow(dead_code, unused_variables)]

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Deserializer, de};

#[derive(Debug, Default, Deserialize)]
pub struct KgConfig {
    #[serde(default)]
    pub backend: Option<String>,
    #[serde(default)]
    pub graph_dir: Option<PathBuf>,
    #[serde(default)]
    pub graph_dirs: Vec<PathBuf>,
    #[serde(default, deserialize_with = "deserialize_user_short_uid")]
    pub user_short_uid: Option<String>,
    #[serde(default)]
    pub graphs: HashMap<String, PathBuf>,
    #[serde(default)]
    pub default_graph: Option<String>,
}

impl KgConfig {
    pub fn discover(start: &Path) -> Result<Option<(PathBuf, Self)>> {
        for dir in start.ancestors() {
            let path = dir.join(".kg.toml");
            if path.exists() {
                let config = Self::load(&path)?;
                return Ok(Some((path, config)));
            }
        }
        Ok(None)
    }

    fn load(path: &Path) -> Result<Self> {
        let raw = fs::read_to_string(path)
            .with_context(|| format!("failed to read config: {}", path.display()))?;
        toml::from_str(&raw).with_context(|| format!("invalid config TOML: {}", path.display()))
    }

    pub fn graph_dirs(&self, config_path: &Path) -> Vec<PathBuf> {
        let base = config_path.parent().unwrap_or_else(|| Path::new("."));
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        if let Some(dir) = self.graph_dir.as_ref() {
            let resolved = resolve_path(base, dir);
            if seen.insert(resolved.clone()) {
                out.push(resolved);
            }
        }
        for dir in &self.graph_dirs {
            let resolved = resolve_path(base, dir);
            if seen.insert(resolved.clone()) {
                out.push(resolved);
            }
        }
        out
    }

    pub fn graph_path(&self, config_path: &Path, name: &str) -> Option<PathBuf> {
        let base = config_path.parent().unwrap_or_else(|| Path::new("."));
        self.graphs.get(name).map(|path| resolve_path(base, path))
    }

    /// Get default graph name from config or environment
    /// Priority: KG_DEFAULT_GRAPH env > config.default_graph
    pub fn default_graph(&self, cwd: &Path) -> Option<String> {
        // Check env var first
        let env_default = std::env::var("KG_DEFAULT_GRAPH").ok();
        if let Some(graph) = env_default {
            return Some(graph);
        }
        // Then config
        self.default_graph.clone()
    }
}

/// Get default graph name - checks env var and config
pub fn resolve_default_graph(cwd: &Path) -> Option<String> {
    match KgConfig::discover(cwd) {
        Ok(Some((_, cfg))) => cfg.default_graph(cwd),
        _ => None,
    }
}

/// Resolve the MCP server's immutable instance default graph.
///
/// Priority, highest first: an explicit startup flag, then `KG_DEFAULT_GRAPH`,
/// then `default_graph` from the nearest ancestor `.kg.toml` (relative to the
/// server's startup working directory). The config is only read when neither
/// the flag nor the env var supplies a value, so an env-only setup works with
/// no `.kg.toml` at all and a malformed config cannot break a flag/env launch.
///
/// A supplied blank or invalid value is an error, never a fallback to the next
/// source. Names follow the same convention as MCP graph selection elsewhere:
/// letters, digits, `_`, `-` and `.`, excluding `.` and `..`.
pub fn resolve_mcp_default_graph(
    flag_graph: Option<&str>,
    env_graph: Option<&str>,
    cwd: &Path,
) -> Result<Option<String>> {
    if let Some(raw) = flag_graph {
        return validate_default_graph_name("--graph", raw).map(Some);
    }
    if let Some(raw) = env_graph {
        return validate_default_graph_name("KG_DEFAULT_GRAPH", raw).map(Some);
    }
    match KgConfig::discover(cwd)? {
        Some((path, config)) => match config.default_graph {
            Some(raw) => {
                let source = format!("default_graph in {}", path.display());
                validate_default_graph_name(&source, &raw).map(Some)
            }
            None => Ok(None),
        },
        None => Ok(None),
    }
}

fn validate_default_graph_name(source: &str, raw: &str) -> Result<String> {
    let name = raw.trim();
    if name.is_empty() {
        bail!("{source}: graph name must not be blank");
    }
    let valid = name != "."
        && name != ".."
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    if !valid {
        bail!(
            "{source}: invalid graph name {name:?} \
             (allowed characters: letters, digits, '_', '-', '.')"
        );
    }
    Ok(name.to_owned())
}

fn home_or_cwd(cwd: &Path) -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| cwd.to_path_buf())
}

pub fn ensure_user_short_uid(cwd: &Path) -> String {
    let env_uid = std::env::var("KG_USER_SHORT_UID").ok();
    resolve_user_short_uid_with_env(cwd, env_uid.as_deref())
}

fn resolve_user_short_uid_with_env(cwd: &Path, env_uid: Option<&str>) -> String {
    if let Some(uid) = env_uid.and_then(normalize_user_short_uid) {
        return uid;
    }

    match KgConfig::discover(cwd) {
        Ok(Some((config_path, cfg))) => {
            if let Some(uid) = cfg
                .user_short_uid
                .as_deref()
                .and_then(normalize_user_short_uid)
            {
                return uid;
            }
            let generated = generate_user_short_uid();
            let _ = persist_user_short_uid(&config_path, &generated);
            generated
        }
        Ok(None) | Err(_) => {
            let generated = generate_user_short_uid();
            let config_path = home_or_cwd(cwd).join(".kg.toml");
            let _ = persist_user_short_uid(&config_path, &generated);
            generated
        }
    }
}

fn resolve_path(base: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn deserialize_user_short_uid<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Option::<String>::deserialize(deserializer)?;
    match value {
        Some(value) => normalize_user_short_uid(&value).map(Some).ok_or_else(|| {
            de::Error::custom("user_short_uid must be 1..=16 chars [a-zA-Z0-9_-] (or unset)")
        }),
        None => Ok(None),
    }
}

fn normalize_user_short_uid(value: &str) -> Option<String> {
    let trimmed = value.trim();
    let len = trimmed.chars().count();
    if len == 0 || len > 16 {
        return None;
    }
    if trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

fn generate_user_short_uid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut value = nanos;
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while value > 0 {
        out.push(alphabet[(value % 36) as usize] as char);
        value /= 36;
    }
    if out.is_empty() {
        out.push('0');
    }
    out.reverse();
    let mut uid: String = out.into_iter().collect();
    if uid.len() > 8 {
        uid = uid.split_off(uid.len() - 8);
    } else if uid.len() < 8 {
        uid = format!("{:0>8}", uid);
    }
    uid
}

fn persist_user_short_uid(config_path: &Path, uid: &str) -> Result<()> {
    let mut raw = if config_path.exists() {
        fs::read_to_string(config_path)
            .with_context(|| format!("failed to read config: {}", config_path.display()))?
    } else {
        String::new()
    };

    let mut replaced = false;
    let mut lines = Vec::new();
    for line in raw.lines() {
        if line.trim_start().starts_with("user_short_uid") {
            lines.push(format!("user_short_uid = \"{}\"", uid));
            replaced = true;
        } else {
            lines.push(line.to_string());
        }
    }
    if !replaced {
        if !raw.is_empty() && !raw.ends_with('\n') {
            raw.push('\n');
        }
        raw.push_str(&format!("user_short_uid = \"{}\"\n", uid));
    } else {
        raw = format!("{}\n", lines.join("\n"));
    }

    fs::write(config_path, raw)
        .with_context(|| format!("failed to write config: {}", config_path.display()))
}

#[cfg(test)]
mod tests {
    use super::{
        KgConfig, normalize_user_short_uid, resolve_mcp_default_graph,
        resolve_user_short_uid_with_env,
    };
    use std::path::{Path, PathBuf};

    fn write_config(dir: &Path, contents: &str) {
        std::fs::write(dir.join(".kg.toml"), contents).expect("write config");
    }

    #[test]
    fn mcp_default_graph_priority_flag_over_env_over_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_config(dir.path(), "default_graph = \"config_g\"\n");

        assert_eq!(
            resolve_mcp_default_graph(Some("flag_g"), Some("env_g"), dir.path()).expect("resolve"),
            Some("flag_g".to_owned())
        );
        assert_eq!(
            resolve_mcp_default_graph(None, Some("env_g"), dir.path()).expect("resolve"),
            Some("env_g".to_owned())
        );
        assert_eq!(
            resolve_mcp_default_graph(None, None, dir.path()).expect("resolve"),
            Some("config_g".to_owned())
        );
    }

    #[test]
    fn mcp_default_graph_env_works_without_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        let nested = dir.path().join("a").join("b");
        std::fs::create_dir_all(&nested).expect("nested dirs");

        assert_eq!(
            resolve_mcp_default_graph(None, Some("env_only"), &nested).expect("resolve"),
            Some("env_only".to_owned())
        );
    }

    #[test]
    fn mcp_default_graph_uses_nearest_ancestor_config() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_config(dir.path(), "default_graph = \"root_g\"\n");
        let project = dir.path().join("project");
        let deep = project.join("src").join("deep");
        std::fs::create_dir_all(&deep).expect("deep dirs");
        write_config(&project, "default_graph = \"project_g\"\n");

        assert_eq!(
            resolve_mcp_default_graph(None, None, &deep).expect("resolve"),
            Some("project_g".to_owned()),
            "nested project config shadows the ancestor config"
        );
        assert_eq!(
            resolve_mcp_default_graph(None, None, dir.path()).expect("resolve"),
            Some("root_g".to_owned()),
            "startup in the outer directory still sees its own config"
        );
    }

    #[test]
    fn mcp_default_graph_home_host_vs_nested_project() {
        let home = tempfile::tempdir().expect("home");
        write_config(home.path(), "default_graph = \"host\"\n");
        let project = home.path().join("work").join("eyg");
        let sub = project.join("sub");
        std::fs::create_dir_all(&sub).expect("project dirs");
        write_config(&project, "default_graph = \"eyg\"\n");

        assert_eq!(
            resolve_mcp_default_graph(None, None, home.path()).expect("resolve"),
            Some("host".to_owned())
        );
        assert_eq!(
            resolve_mcp_default_graph(None, None, &sub).expect("resolve"),
            Some("eyg".to_owned())
        );
    }

    #[test]
    fn mcp_default_graph_none_when_unconfigured() {
        let dir = tempfile::tempdir().expect("tempdir");
        let plain = dir.path().join("plain");
        std::fs::create_dir_all(&plain).expect("plain dir");
        assert_eq!(
            resolve_mcp_default_graph(None, None, &plain).expect("resolve"),
            None
        );

        write_config(dir.path(), "backend = \"json\"\n");
        assert_eq!(
            resolve_mcp_default_graph(None, None, dir.path()).expect("resolve"),
            None,
            "a config without default_graph means no default, not an error"
        );
    }

    #[test]
    fn mcp_default_graph_trims_surrounding_whitespace() {
        let dir = tempfile::tempdir().expect("tempdir");
        assert_eq!(
            resolve_mcp_default_graph(Some("  host\t"), None, dir.path()).expect("resolve"),
            Some("host".to_owned())
        );
    }

    #[test]
    fn mcp_default_graph_rejects_blank_values_without_fallback() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_config(dir.path(), "default_graph = \"config_g\"\n");

        for (flag, env) in [
            (Some("   "), Some("env_g")),
            (Some(""), None),
            (None, Some("  ")),
            (None, Some("")),
        ] {
            let err = resolve_mcp_default_graph(flag, env, dir.path())
                .expect_err("blank explicit default must be rejected, not skipped");
            assert!(err.to_string().contains("blank"), "{err}");
        }

        let blank = tempfile::tempdir().expect("tempdir");
        write_config(blank.path(), "default_graph = \" \"\n");
        let err = resolve_mcp_default_graph(None, None, blank.path())
            .expect_err("blank config default must be rejected");
        assert!(err.to_string().contains("blank"), "{err}");
    }

    #[test]
    fn mcp_default_graph_rejects_invalid_names_without_fallback() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_config(dir.path(), "default_graph = \"config_g\"\n");

        for invalid in ["bad name", "bad/name", "..", ".", "bad\\name", "g*"] {
            assert!(
                resolve_mcp_default_graph(Some(invalid), Some("env_g"), dir.path()).is_err(),
                "invalid flag value {invalid:?} must be rejected"
            );
            assert!(
                resolve_mcp_default_graph(None, Some(invalid), dir.path()).is_err(),
                "invalid env value {invalid:?} must be rejected"
            );
        }

        let bad = tempfile::tempdir().expect("tempdir");
        write_config(bad.path(), "default_graph = \"bad name\"\n");
        assert!(resolve_mcp_default_graph(None, None, bad.path()).is_err());
    }

    #[test]
    fn mcp_default_graph_config_errors_only_when_consulted() {
        let dir = tempfile::tempdir().expect("tempdir");
        write_config(dir.path(), "default_graph = [\n");

        assert!(
            resolve_mcp_default_graph(None, None, dir.path()).is_err(),
            "malformed config is a startup error when consulted"
        );
        assert_eq!(
            resolve_mcp_default_graph(Some("flag_g"), None, dir.path()).expect("flag wins"),
            Some("flag_g".to_owned()),
            "config must not be read when the flag supplies the default"
        );
        assert_eq!(
            resolve_mcp_default_graph(None, Some("env_g"), dir.path()).expect("env wins"),
            Some("env_g".to_owned()),
            "config must not be read when the env supplies the default"
        );
    }

    #[test]
    fn mcp_default_graph_unreadable_config_errors_when_consulted() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join(".kg.toml")).expect("config-shaped directory");

        assert!(resolve_mcp_default_graph(None, None, dir.path()).is_err());
        assert_eq!(
            resolve_mcp_default_graph(None, Some("env_g"), dir.path()).expect("env wins"),
            Some("env_g".to_owned())
        );
    }

    #[test]
    fn user_short_uid_accepts_valid_value() {
        let config: KgConfig = toml::from_str("user_short_uid = \"dev_01\"\n").expect("config");
        assert_eq!(config.user_short_uid.as_deref(), Some("dev_01"));
    }

    #[test]
    fn user_short_uid_rejects_invalid_value() {
        let err = toml::from_str::<KgConfig>("user_short_uid = \"bad uid\"\n")
            .expect_err("invalid config");
        assert!(err.to_string().contains("user_short_uid must be"));
    }

    #[test]
    fn normalize_user_short_uid_enforces_shape() {
        assert_eq!(normalize_user_short_uid(" u-1 "), Some("u-1".to_string()));
        assert_eq!(normalize_user_short_uid(""), None);
        assert_eq!(normalize_user_short_uid("bad uid"), None);
    }

    #[test]
    fn ensure_user_short_uid_persists_when_missing() {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::write(dir.path().join(".kg.toml"), "backend = \"json\"\n").expect("write config");

        let uid = resolve_user_short_uid_with_env(dir.path(), None);
        assert!(uid.len() <= 16);

        let saved = std::fs::read_to_string(dir.path().join(".kg.toml")).expect("read config");
        assert!(saved.contains("user_short_uid = \""));
    }

    #[test]
    fn graph_dirs_resolve_relative_paths_and_deduplicate() {
        let config: KgConfig = toml::from_str(
            "graph_dir = \"graphs\"\ngraph_dirs = [\"graphs\", \"extra\", \"/tmp/kg\"]\n",
        )
        .expect("config");

        let config_path = PathBuf::from("/workspace/project/.kg.toml");
        let dirs = config.graph_dirs(&config_path);

        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/workspace/project/graphs"),
                PathBuf::from("/workspace/project/extra"),
                PathBuf::from("/tmp/kg"),
            ]
        );
    }
}
