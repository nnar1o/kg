//! Filter modal draft/validation and pure option helpers.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use kg::output::FindMode;
use kg::search::{MatchMode, SearchOptions, SortKey};

use super::input::TextEdit;

pub const MAX_EXCLUSIONS: usize = 20;
pub const MAX_EXCLUSION_BYTES: usize = 256;

// Exact filter field Tab order (design 12C).
pub const FIELD_TYPES: usize = 0;
pub const FIELD_DOMAIN: usize = 1;
pub const FIELD_PROVENANCE: usize = 2;
pub const FIELD_MIN_IMPORTANCE: usize = 3;
pub const FIELD_MIN_CONFIDENCE: usize = 4;
pub const FIELD_VALID_AT: usize = 5;
pub const FIELD_EXCLUSIONS: usize = 6;
pub const FIELD_INCLUDE_FEATURES: usize = 7;
pub const FIELD_INCLUDE_METADATA: usize = 8;
pub const FIELD_SORT: usize = 9;
pub const FIELD_PAGE_SIZE: usize = 10;
pub const FIELD_APPLY: usize = 11;
pub const FIELD_CANCEL: usize = 12;
pub const FIELD_RESET: usize = 13;
pub const FIELD_COUNT: usize = 14;

pub fn field_name(field: usize) -> &'static str {
    match field {
        FIELD_TYPES => "types",
        FIELD_DOMAIN => "domain",
        FIELD_PROVENANCE => "provenance",
        FIELD_MIN_IMPORTANCE => "min importance",
        FIELD_MIN_CONFIDENCE => "min confidence",
        FIELD_VALID_AT => "valid at (UTC)",
        FIELD_EXCLUSIONS => "exclusions",
        FIELD_INCLUDE_FEATURES => "include features",
        FIELD_INCLUDE_METADATA => "include metadata",
        FIELD_SORT => "sort",
        FIELD_PAGE_SIZE => "page size",
        FIELD_APPLY => "Apply",
        FIELD_CANCEL => "Cancel",
        FIELD_RESET => "Reset",
        _ => "?",
    }
}

pub fn sort_keys() -> [SortKey; 5] {
    [
        SortKey::Score,
        SortKey::Importance,
        SortKey::Confidence,
        SortKey::CreatedAt,
        SortKey::Connections,
    ]
}

pub fn sort_label(sort: SortKey) -> &'static str {
    match sort {
        SortKey::Score => "score",
        SortKey::Importance => "importance",
        SortKey::Confidence => "confidence",
        SortKey::CreatedAt => "created-at",
        SortKey::Connections => "connections",
    }
}

pub fn mode_label(mode: FindMode) -> &'static str {
    match mode {
        FindMode::Fuzzy => "Fuzzy",
        FindMode::Bm25 => "BM25",
        FindMode::Hybrid => "Hybrid",
    }
}

pub fn next_mode(mode: FindMode) -> FindMode {
    match mode {
        FindMode::Hybrid => FindMode::Bm25,
        FindMode::Bm25 => FindMode::Fuzzy,
        FindMode::Fuzzy => FindMode::Hybrid,
    }
}

pub fn next_match(mode: MatchMode) -> MatchMode {
    match mode {
        MatchMode::Ranked => MatchMode::Any,
        MatchMode::Any => MatchMode::All,
        MatchMode::All => MatchMode::Agent,
        MatchMode::Agent => MatchMode::Phrase,
        MatchMode::Phrase => MatchMode::ExactId,
        MatchMode::ExactId => MatchMode::Ranked,
    }
}

pub fn match_label(mode: MatchMode) -> &'static str {
    match mode {
        MatchMode::Ranked => "Ranked",
        MatchMode::Any => "Any",
        MatchMode::All => "All",
        MatchMode::Agent => "Agent",
        MatchMode::Phrase => "Phrase",
        MatchMode::ExactId => "ExactId",
    }
}

/// Strict YYYY-MM-DDTHH:MM:SSZ validation (same shape as stored timestamps).
pub fn valid_utc_timestamp(value: &str) -> bool {
    let b = value.as_bytes();
    if b.len() != 20 {
        return false;
    }
    let digit = |i: usize| b.get(i).is_some_and(|c| c.is_ascii_digit());
    if !(digit(0)
        && digit(1)
        && digit(2)
        && digit(3)
        && b[4] == b'-'
        && digit(5)
        && digit(6)
        && b[7] == b'-'
        && digit(8)
        && digit(9)
        && b[10] == b'T'
        && digit(11)
        && digit(12)
        && b[13] == b':'
        && digit(14)
        && digit(15)
        && b[16] == b':'
        && digit(17)
        && digit(18)
        && b[19] == b'Z')
    {
        return false;
    }
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    let hour: u32 = value[11..13].parse().unwrap_or(0);
    let minute: u32 = value[14..16].parse().unwrap_or(0);
    let second: u32 = value[17..19].parse().unwrap_or(0);
    (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 59
}

fn parse_optional_finite(text: &str, field: &str) -> Result<Option<f64>, String> {
    let t = text.trim();
    if t.is_empty() {
        return Ok(None);
    }
    let v: f64 = t
        .parse()
        .map_err(|_| format!("{field}: invalid number '{t}'"))?;
    if !v.is_finite() {
        return Err(format!("{field}: must be finite"));
    }
    Ok(Some(v))
}

#[derive(Debug, Clone)]
pub struct FilterDraft {
    pub all_types: Vec<String>,
    pub selected_types: Vec<String>,
    pub type_cursor: usize,
    pub domain: TextEdit,
    pub provenance: TextEdit,
    pub min_importance: TextEdit,
    pub min_confidence: TextEdit,
    pub valid_at: TextEdit,
    pub exclusions: Vec<TextEdit>,
    pub exclusion_cursor: usize,
    pub include_features: bool,
    pub include_metadata: bool,
    pub sort: SortKey,
    pub page_size: TextEdit,
    pub field: usize,
    pub error: Option<String>,
    pub baseline: SearchOptions,
}

impl FilterDraft {
    pub fn from_options(
        options: &SearchOptions,
        all_types: &[String],
        baseline: &SearchOptions,
    ) -> Self {
        let fmt = |v: Option<f64>| TextEdit::new(v.map(|x| x.to_string()).unwrap_or_default());
        let mut exclusions: Vec<TextEdit> = options
            .exclude
            .iter()
            .map(|e| TextEdit::new(e.clone()))
            .collect();
        if exclusions.is_empty() {
            exclusions.push(TextEdit::default());
        }
        Self {
            all_types: all_types.to_vec(),
            selected_types: options.filters.types.clone(),
            type_cursor: 0,
            domain: TextEdit::new(options.filters.domain.clone().unwrap_or_default()),
            provenance: TextEdit::new(options.filters.provenance.clone().unwrap_or_default()),
            min_importance: fmt(options.filters.min_importance),
            min_confidence: fmt(options.filters.min_confidence),
            valid_at: TextEdit::new(options.filters.valid_at.clone().unwrap_or_default()),
            exclusions,
            exclusion_cursor: 0,
            include_features: options.include_features,
            include_metadata: options.include_metadata,
            sort: options.sort,
            page_size: TextEdit::new(options.limit.to_string()),
            field: FIELD_TYPES,
            error: None,
            baseline: baseline.clone(),
        }
    }

    pub fn reset(&mut self) {
        let baseline = self.baseline.clone();
        let all_types = self.all_types.clone();
        *self = Self::from_options(&baseline, &all_types, &baseline);
    }

    fn text_field_mut(&mut self) -> Option<&mut TextEdit> {
        match self.field {
            FIELD_DOMAIN => Some(&mut self.domain),
            FIELD_PROVENANCE => Some(&mut self.provenance),
            FIELD_MIN_IMPORTANCE => Some(&mut self.min_importance),
            FIELD_MIN_CONFIDENCE => Some(&mut self.min_confidence),
            FIELD_VALID_AT => Some(&mut self.valid_at),
            FIELD_PAGE_SIZE => Some(&mut self.page_size),
            FIELD_EXCLUSIONS => {
                if self.exclusions.is_empty() {
                    self.exclusions.push(TextEdit::default());
                }
                let idx = self.exclusion_cursor.min(self.exclusions.len() - 1);
                Some(&mut self.exclusions[idx])
            }
            _ => None,
        }
    }

    #[allow(dead_code)]
    pub fn focused_text(&self) -> Option<&TextEdit> {
        match self.field {
            FIELD_DOMAIN => Some(&self.domain),
            FIELD_PROVENANCE => Some(&self.provenance),
            FIELD_MIN_IMPORTANCE => Some(&self.min_importance),
            FIELD_MIN_CONFIDENCE => Some(&self.min_confidence),
            FIELD_VALID_AT => Some(&self.valid_at),
            FIELD_PAGE_SIZE => Some(&self.page_size),
            FIELD_EXCLUSIONS => self
                .exclusions
                .get(self.exclusion_cursor)
                .or_else(|| self.exclusions.first()),
            _ => None,
        }
    }

    fn cycle_sort(&mut self, delta: i32) {
        let keys = sort_keys();
        let cur = keys.iter().position(|k| *k == self.sort).unwrap_or(0) as i32;
        let next = (cur + delta).rem_euclid(keys.len() as i32) as usize;
        self.sort = keys[next];
    }

    fn toggle_type_at_cursor(&mut self) {
        let Some(t) = self.all_types.get(self.type_cursor).cloned() else {
            return;
        };
        if let Some(pos) = self.selected_types.iter().position(|x| x == &t) {
            self.selected_types.remove(pos);
        } else {
            self.selected_types.push(t);
        }
    }

    /// Handle a key inside the modal (global keys already intercepted).
    /// Returns Some(true)=Apply when Enter on Apply, Some(false)=Cancel.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<bool> {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Tab => {
                self.field = (self.field + 1) % FIELD_COUNT;
                None
            }
            KeyCode::BackTab => {
                self.field = (self.field + FIELD_COUNT - 1) % FIELD_COUNT;
                None
            }
            KeyCode::Enter => match self.field {
                FIELD_APPLY => Some(true),
                FIELD_CANCEL => Some(false),
                FIELD_RESET => {
                    self.reset();
                    None
                }
                FIELD_TYPES => {
                    self.toggle_type_at_cursor();
                    None
                }
                FIELD_INCLUDE_FEATURES => {
                    self.include_features = !self.include_features;
                    None
                }
                FIELD_INCLUDE_METADATA => {
                    self.include_metadata = !self.include_metadata;
                    None
                }
                FIELD_SORT => {
                    self.cycle_sort(1);
                    None
                }
                _ => None,
            },
            KeyCode::Char('d') if ctrl && self.field == FIELD_EXCLUSIONS => {
                if !self.exclusions.is_empty() {
                    let idx = self.exclusion_cursor.min(self.exclusions.len() - 1);
                    self.exclusions.remove(idx);
                    if self.exclusions.is_empty() {
                        self.exclusions.push(TextEdit::default());
                        self.exclusion_cursor = 0;
                    } else if self.exclusion_cursor > 0 {
                        self.exclusion_cursor -= 1;
                    }
                }
                None
            }
            KeyCode::Insert if self.field == FIELD_EXCLUSIONS => {
                if self.exclusions.len() < MAX_EXCLUSIONS {
                    self.exclusions.push(TextEdit::default());
                    self.exclusion_cursor = self.exclusions.len() - 1;
                } else {
                    self.error = Some(format!("max {MAX_EXCLUSIONS} exclusions"));
                }
                None
            }
            KeyCode::Up => {
                match self.field {
                    FIELD_TYPES => {
                        self.type_cursor = self.type_cursor.saturating_sub(1);
                    }
                    FIELD_EXCLUSIONS if self.exclusion_cursor > 0 => {
                        self.exclusion_cursor -= 1;
                    }
                    _ => {}
                }
                None
            }
            KeyCode::Down => {
                match self.field {
                    FIELD_TYPES => {
                        if self.type_cursor + 1 < self.all_types.len() {
                            self.type_cursor += 1;
                        }
                    }
                    FIELD_EXCLUSIONS if self.exclusion_cursor + 1 < self.exclusions.len() => {
                        self.exclusion_cursor += 1;
                    }
                    _ => {}
                }
                None
            }
            KeyCode::Left => {
                match self.field {
                    FIELD_SORT => self.cycle_sort(-1),
                    FIELD_INCLUDE_FEATURES => self.include_features = !self.include_features,
                    FIELD_INCLUDE_METADATA => self.include_metadata = !self.include_metadata,
                    _ => {
                        if let Some(f) = self.text_field_mut() {
                            f.move_left();
                        }
                    }
                }
                None
            }
            KeyCode::Right => {
                match self.field {
                    FIELD_SORT => self.cycle_sort(1),
                    FIELD_INCLUDE_FEATURES => self.include_features = !self.include_features,
                    FIELD_INCLUDE_METADATA => self.include_metadata = !self.include_metadata,
                    _ => {
                        if let Some(f) = self.text_field_mut() {
                            f.move_right();
                        }
                    }
                }
                None
            }
            KeyCode::Char(' ') if self.field == FIELD_TYPES => {
                self.toggle_type_at_cursor();
                None
            }
            KeyCode::Char(' ') if self.field == FIELD_SORT => {
                self.cycle_sort(1);
                None
            }
            KeyCode::Char(' ')
                if matches!(self.field, FIELD_INCLUDE_FEATURES | FIELD_INCLUDE_METADATA) =>
            {
                if self.field == FIELD_INCLUDE_FEATURES {
                    self.include_features = !self.include_features;
                } else {
                    self.include_metadata = !self.include_metadata;
                }
                None
            }
            KeyCode::Backspace => {
                if let Some(f) = self.text_field_mut() {
                    f.backspace();
                }
                None
            }
            KeyCode::Delete => {
                if let Some(f) = self.text_field_mut() {
                    f.delete();
                }
                None
            }
            KeyCode::Home => {
                if let Some(f) = self.text_field_mut() {
                    f.home();
                }
                None
            }
            KeyCode::End => {
                if let Some(f) = self.text_field_mut() {
                    f.end();
                }
                None
            }
            KeyCode::Char(ch) if !ctrl && !key.modifiers.contains(KeyModifiers::ALT) => {
                let max = if self.field == FIELD_EXCLUSIONS {
                    MAX_EXCLUSION_BYTES
                } else {
                    MAX_DRAFT_LIMIT
                };
                if let Some(f) = self.text_field_mut() {
                    if !f.insert(&ch.to_string(), max) {
                        self.error = Some("input too long".to_owned());
                    } else {
                        self.error = None;
                    }
                }
                None
            }
            _ => None,
        }
    }

    pub fn insert_text(&mut self, raw: &str) {
        let clean: String = raw
            .chars()
            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
            .collect();
        let max = if self.field == FIELD_EXCLUSIONS {
            MAX_EXCLUSION_BYTES
        } else {
            MAX_DRAFT_LIMIT
        };
        if let Some(f) = self.text_field_mut()
            && !f.insert(&clean, max)
        {
            self.error = Some("input too long".to_owned());
        }
    }

    /// Validate and build new shared options; Err keeps modal open in caller.
    pub fn apply_to(&self, base: &SearchOptions) -> Result<SearchOptions, String> {
        let min_importance = parse_optional_finite(&self.min_importance.text, "min importance")?;
        let min_confidence = parse_optional_finite(&self.min_confidence.text, "min confidence")?;
        let valid_at_raw = self.valid_at.text.trim().to_owned();
        let valid_at = if valid_at_raw.is_empty() {
            None
        } else if valid_utc_timestamp(&valid_at_raw) {
            Some(valid_at_raw)
        } else {
            return Err("valid at: expected YYYY-MM-DDTHH:MM:SSZ".to_owned());
        };
        let page_size: usize = self
            .page_size
            .text
            .trim()
            .parse()
            .map_err(|_| "page size: invalid number".to_owned())?;
        if !(1..=1000).contains(&page_size) {
            return Err("page size: expected 1..=1000".to_owned());
        }
        let exclude: Vec<String> = self
            .exclusions
            .iter()
            .map(|e| e.text.trim().to_owned())
            .filter(|e| !e.is_empty())
            .collect();
        if exclude.len() > MAX_EXCLUSIONS {
            return Err(format!("exclusions: max {MAX_EXCLUSIONS}"));
        }
        if exclude.iter().any(|e| e.len() > MAX_EXCLUSION_BYTES) {
            return Err(format!("exclusion exceeds {MAX_EXCLUSION_BYTES} bytes"));
        }
        let none_if_empty = |s: &TextEdit| {
            let t = s.text.trim().to_owned();
            if t.is_empty() { None } else { Some(t) }
        };
        let mut out = base.clone();
        out.filters.types = self.selected_types.clone();
        out.filters.domain = none_if_empty(&self.domain);
        out.filters.provenance = none_if_empty(&self.provenance);
        out.filters.min_importance = min_importance;
        out.filters.min_confidence = min_confidence;
        out.filters.valid_at = valid_at;
        out.exclude = exclude;
        out.include_features = self.include_features;
        out.include_metadata = self.include_metadata;
        out.sort = self.sort;
        out.limit = page_size;
        Ok(out)
    }
}

pub const MAX_DRAFT_LIMIT: usize = 4096;

/// Short human filter summary for the status header.
pub fn filter_summary(options: &SearchOptions) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !options.filters.types.is_empty() {
        parts.push(format!("type={}", options.filters.types.join(",")));
    }
    if let Some(d) = &options.filters.domain {
        parts.push(format!("domain={d}"));
    }
    if let Some(p) = &options.filters.provenance {
        parts.push(format!("prov={p}"));
    }
    if let Some(v) = options.filters.min_importance {
        parts.push(format!("imp>={v}"));
    }
    if let Some(v) = options.filters.min_confidence {
        parts.push(format!("conf>={v}"));
    }
    if let Some(v) = &options.filters.valid_at {
        parts.push(format!("at={v}"));
    }
    if !options.exclude.is_empty() {
        parts.push(format!("exclude={}", options.exclude.len()));
    }
    if parts.is_empty() {
        "no filters".to_owned()
    } else {
        parts.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft() -> FilterDraft {
        let opts = SearchOptions::default();
        FilterDraft::from_options(
            &opts,
            &["Concept".to_owned(), "Feature".to_owned()],
            &opts.clone(),
        )
    }

    #[test]
    fn valid_at_strict_shape() {
        assert!(valid_utc_timestamp("2026-01-02T00:00:00Z"));
        assert!(!valid_utc_timestamp("2026-01-02"));
        assert!(!valid_utc_timestamp("2026-13-02T00:00:00Z"));
        assert!(!valid_utc_timestamp("2026-01-02T25:00:00Z"));
    }

    #[test]
    fn apply_invalid_keeps_error_and_no_partial_options() {
        let mut d = draft();
        d.valid_at.set("not-a-date".to_owned());
        let base = SearchOptions::default();
        let err = d.apply_to(&base).unwrap_err();
        assert!(err.contains("valid at"));
        assert_eq!(base.limit, 5);
    }

    #[test]
    fn apply_valid_builds_shared_options_preserving_mode_and_match() {
        let mut d = draft();
        d.domain.set("tech".to_owned());
        d.page_size.set("20".to_owned());
        d.exclusions[0].set("spam".to_owned());
        d.selected_types.push("Concept".to_owned());
        let base = SearchOptions {
            mode: FindMode::Bm25,
            match_mode: MatchMode::All,
            ..Default::default()
        };
        let out = d.apply_to(&base).unwrap();
        assert_eq!(out.filters.domain.as_deref(), Some("tech"));
        assert_eq!(out.limit, 20);
        assert_eq!(out.exclude, vec!["spam".to_owned()]);
        assert!(matches!(out.mode, FindMode::Bm25));
        assert_eq!(out.match_mode, MatchMode::All);
    }

    #[test]
    fn page_size_bounds_validated() {
        let mut d = draft();
        d.page_size.set("0".to_owned());
        assert!(d.apply_to(&SearchOptions::default()).is_err());
        d.page_size.set("1001".to_owned());
        assert!(d.apply_to(&SearchOptions::default()).is_err());
        d.page_size.set("1000".to_owned());
        assert!(d.apply_to(&SearchOptions::default()).is_ok());
    }

    #[test]
    fn empty_exclusions_omitted_on_apply() {
        let d = draft();
        let out = d.apply_to(&SearchOptions::default()).unwrap();
        assert!(out.exclude.is_empty());
    }

    #[test]
    fn reset_restores_baseline_draft() {
        let mut d = draft();
        d.domain.set("changed".to_owned());
        d.reset();
        assert_eq!(d.domain.text, "");
    }

    #[test]
    fn mode_and_match_cycles() {
        assert!(matches!(next_mode(FindMode::Hybrid), FindMode::Bm25));
        assert!(matches!(next_mode(FindMode::Bm25), FindMode::Fuzzy));
        assert!(matches!(next_mode(FindMode::Fuzzy), FindMode::Hybrid));
        assert_eq!(next_match(MatchMode::Ranked), MatchMode::Any);
        assert_eq!(next_match(MatchMode::ExactId), MatchMode::Ranked);
    }
}
