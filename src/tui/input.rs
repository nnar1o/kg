//! Grapheme-aware single-line text editing and display-width helpers.
//! No external segmentation crate: clusters are base + combining marks /
//! variation selectors / emoji modifiers, ZWJ sequences and RI pairs.

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TextEdit {
    pub text: String,
    pub cursor: usize, // byte index, always on a grapheme boundary
}

fn is_combining(ch: char) -> bool {
    let c = ch as u32;
    matches!(c,
        0x0300..=0x036F | 0x0483..=0x0489 | 0x0591..=0x05BD | 0x05BF | 0x05C1..=0x05C2
        | 0x05C4..=0x05C7 | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC
        | 0x06DF..=0x06E4 | 0x06E7..=0x06E8 | 0x06EA..=0x06ED | 0x0711 | 0x0730..=0x074A
        | 0x07A6..=0x07B0 | 0x07EB..=0x07F3 | 0x0816..=0x0819 | 0x081B..=0x0823
        | 0x0825..=0x0827 | 0x0829..=0x082D | 0x0859..=0x085B | 0x08D3..=0x0902
        | 0x093A | 0x093C | 0x0941..=0x0948 | 0x094D | 0x0951..=0x0957 | 0x0962..=0x0963
        | 0x0981 | 0x09BC | 0x09C1..=0x09C4 | 0x09CD | 0x09E2..=0x09E3 | 0x0A01..=0x0A02
        | 0x0A3C | 0x0A41..=0x0A42 | 0x0A47..=0x0A48 | 0x0A4B..=0x0A4D | 0x0A51
        | 0x0A70..=0x0A71 | 0x0A75 | 0x0A81..=0x0A82 | 0x0ABC | 0x0AC1..=0x0AC5
        | 0x0AC7..=0x0AC8 | 0x0ACD | 0x0AE2..=0x0AE3 | 0x0B01 | 0x0B3C | 0x0B3F
        | 0x0B41..=0x0B44 | 0x0B4D | 0x0B56 | 0x0B62..=0x0B63 | 0x0B82 | 0x0BC0 | 0x0BCD
        | 0x0C3E..=0x0C40 | 0x0C46..=0x0C48 | 0x0C4A..=0x0C4D | 0x0C55..=0x0C56
        | 0x0C62..=0x0C63 | 0x0C81 | 0x0CBC | 0x0CBF | 0x0CC6 | 0x0CCC..=0x0CCD
        | 0x0CE2..=0x0CE3 | 0x0D01 | 0x0D41..=0x0D44 | 0x0D4D | 0x0D62..=0x0D63
        | 0x0DCA | 0x0DD2..=0x0DD4 | 0x0DD6 | 0x0E31 | 0x0E34..=0x0E3A | 0x0E47..=0x0E4E
        | 0x0EB1 | 0x0EB4..=0x0EB9 | 0x0EBB..=0x0EBC | 0x0EC8..=0x0ECD | 0x0F18..=0x0F19
        | 0x0F35 | 0x0F37 | 0x0F39 | 0x0F71..=0x0F7E | 0x0F80..=0x0F84 | 0x0F86..=0x0F87
        | 0x0F8D..=0x0F97 | 0x0F99..=0x0FBC | 0x0FC6 | 0x102D..=0x1030 | 0x1032..=0x1037
        | 0x1039..=0x103A | 0x103D..=0x103E | 0x1058..=0x1059 | 0x105E..=0x1060
        | 0x1071..=0x1074 | 0x1082 | 0x1085..=0x1086 | 0x108D | 0x109D | 0x1160..=0x11FF
        | 0x1712..=0x1714 | 0x1732..=0x1734 | 0x1752..=0x1753 | 0x1772..=0x1773
        | 0x17B4..=0x17B5 | 0x17B7..=0x17BD | 0x17C6 | 0x17C9..=0x17D3 | 0x17DD
        | 0x180B..=0x180E | 0x18A9 | 0x1920..=0x1922 | 0x1927..=0x1928 | 0x1932 | 0x1939..=0x193B
        | 0x1A17..=0x1A18 | 0x1A1B | 0x1A56 | 0x1A58..=0x1A5E | 0x1A60 | 0x1A62
        | 0x1A65..=0x1A6C | 0x1A73..=0x1A7C | 0x1A7F | 0x1AB0..=0x1ABE | 0x1B00..=0x1B03
        | 0x1B34 | 0x1B36..=0x1B3A | 0x1B3C | 0x1B42 | 0x1B6B..=0x1B73 | 0x1B80..=0x1B81
        | 0x1BA2..=0x1BA5 | 0x1BA8..=0x1BA9 | 0x1BAB | 0x1BE6 | 0x1BE8..=0x1BE9
        | 0x1BED | 0x1BEF..=0x1BF1 | 0x1C2C..=0x1C33 | 0x1C36..=0x1C37
        | 0x1CD0..=0x1CD2 | 0x1CD4..=0x1CE0 | 0x1CE2..=0x1CE8 | 0x1CED | 0x1CF4
        | 0x1CF8..=0x1CF9 | 0x1DC0..=0x1DF5 | 0x1DFC..=0x1DFF | 0x20D0..=0x20F0
        | 0x2CEF..=0x2CF1 | 0x2D7F | 0x2DE0..=0x2DFF | 0x302A..=0x302D | 0x3099..=0x309A
        | 0xA66F..=0xA672 | 0xA674..=0xA67D | 0xA69E..=0xA69F | 0xA6F0..=0xA6F1
        | 0xA802 | 0xA806 | 0xA80B | 0xA825..=0xA826 | 0xA8C4 | 0xA8E0..=0xA8F1
        | 0xA926..=0xA92D | 0xA947..=0xA951 | 0xA980..=0xA982 | 0xA9B3 | 0xA9B6..=0xA9B9
        | 0xA9BC | 0xA9E5 | 0xAA29..=0xAA2E | 0xAA31..=0xAA32 | 0xAA35..=0xAA36
        | 0xAA43 | 0xAA4C | 0xAA7C | 0xAAB0 | 0xAAB2..=0xAAB4 | 0xAAB7..=0xAAB8
        | 0xAABE..=0xAABF | 0xAAC1 | 0xAAEC..=0xAAED | 0xAAF6 | 0xABE5 | 0xABE8
        | 0xABED | 0xFB1E | 0xFE00..=0xFE0F | 0xFE20..=0xFE2F | 0x101FD | 0x102E0
        | 0x10376..=0x1037A | 0x10A01..=0x10A03 | 0x10A05..=0x10A06 | 0x10A0C..=0x10A0F
        | 0x10A38..=0x10A3A | 0x10A3F | 0x10AE5..=0x10AE6 | 0x11001 | 0x11038..=0x11046
        | 0x1107F..=0x11081 | 0x110B3..=0x110B6 | 0x110B9..=0x110BA | 0x11100..=0x11102
        | 0x11127..=0x1112B | 0x1112D..=0x11134 | 0x11173 | 0x11180..=0x11181
        | 0x111B6..=0x111BE | 0x111CA..=0x111CC | 0x1122F..=0x11231 | 0x11234
        | 0x112E3..=0x112EA | 0x11300..=0x11301 | 0x1133C | 0x11340 | 0x11366..=0x1136C
        | 0x11370..=0x11374 | 0x11438..=0x1143F | 0x11442..=0x11444 | 0x11446
        | 0x114B3..=0x114B8 | 0x114BA | 0x114BF..=0x114C0 | 0x114C2..=0x114C3
        | 0x115B2..=0x115B5 | 0x115BC..=0x115BD | 0x115BF..=0x115C0 | 0x115DC..=0x115DD
        | 0x11633..=0x1163A | 0x1163D | 0x1163F..=0x11640 | 0x116AB | 0x116AD
        | 0x116B0..=0x116B5 | 0x116B7 | 0x1171D..=0x1171F | 0x11722..=0x11725
        | 0x11727..=0x1172B | 0x11C30..=0x11C36 | 0x11C38..=0x11C3D | 0x11C3F
        | 0x11C92..=0x11CA7 | 0x11CAA..=0x11CB0 | 0x11CB2..=0x11CB3 | 0x11CB5..=0x11CB6
        | 0x16AF0..=0x16AF4 | 0x16B30..=0x16B36 | 0x16F8F..=0x16F92 | 0x1BC9D..=0x1BC9E
        | 0x1D167..=0x1D169 | 0x1D173..=0x1D182 | 0x1D185..=0x1D18B | 0x1D1AA..=0x1D1AD
        | 0x1D242..=0x1D244 | 0x1DA00..=0x1DA36 | 0x1DA3B..=0x1DA6C | 0x1DA75
        | 0x1DA84 | 0x1DA9B..=0x1DA9F | 0x1DAA1..=0x1DAAF | 0x1E8D0..=0x1E8D6
        | 0x1F3FB..=0x1F3FF)
}

fn is_regional_indicator(ch: char) -> bool {
    matches!(ch as u32, 0x1F1E6..=0x1F1FF)
}

/// Byte boundaries of grapheme-like clusters.
pub fn grapheme_boundaries(text: &str) -> Vec<usize> {
    let mut bounds = vec![0usize];
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut ri_run = 0usize;
    for i in 1..chars.len() {
        let (prev_byte, prev) = chars[i - 1];
        let (_, cur) = chars[i];
        let _ = prev_byte;
        let boundary = if (cur == '\n' && prev == '\r')
            || is_combining(cur)
            || prev == '\u{200D}'
            || cur == '\u{200D}'
        {
            false
        } else if is_regional_indicator(cur) && is_regional_indicator(prev) {
            ri_run += 1;
            ri_run.is_multiple_of(2)
        } else {
            true
        };
        if !is_regional_indicator(cur) {
            ri_run = 0;
        }
        if boundary {
            bounds.push(chars[i].0);
        }
    }
    bounds.push(text.len());
    bounds.dedup();
    bounds
}

pub fn prev_boundary(text: &str, cursor: usize) -> usize {
    grapheme_boundaries(text)
        .into_iter()
        .rfind(|b| *b < cursor)
        .unwrap_or(0)
}

pub fn next_boundary(text: &str, cursor: usize) -> usize {
    grapheme_boundaries(text)
        .into_iter()
        .find(|b| *b > cursor)
        .unwrap_or(text.len())
}

pub fn char_width(ch: char) -> usize {
    let c = ch as u32;
    if c == 0 {
        return 0;
    }
    if c < 0x20 || (0x7f..0xa0).contains(&c) {
        return 0;
    }
    if is_combining(ch) {
        return 0;
    }
    if matches!(c,
        0x1100..=0x115F | 0x2329..=0x232A | 0x2E80..=0x303E | 0x3040..=0xA4CF
        | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFE10..=0xFE19 | 0xFE30..=0xFE6F
        | 0xFF00..=0xFF60 | 0xFFE0..=0xFFE6 | 0x1F300..=0x1F64F | 0x1F900..=0x1F9FF
        | 0x1F680..=0x1F6FF | 0x20000..=0x3FFFD | 0x16FE0..=0x16FE4 | 0x1F000..=0x1F02F)
    {
        return 2;
    }
    1
}

fn cluster_width(cluster: &str) -> usize {
    cluster
        .chars()
        .map(char_width)
        .max()
        .unwrap_or(0)
        .max(if cluster.is_empty() { 0 } else { 1 })
        .min(2)
}

/// Width in terminal cells of the text before `cursor` (byte index).
pub fn width_before(text: &str, cursor: usize) -> usize {
    let bounds = grapheme_boundaries(&text[..cursor.min(text.len())]);
    bounds
        .windows(2)
        .map(|w| cluster_width(&text[w[0]..w[1]]))
        .sum()
}

#[allow(dead_code)]
pub fn text_width(text: &str) -> usize {
    width_before(text, text.len())
}

/// Visible slice of `text` in `avail` cells keeping the cursor visible.
/// Returns (visible_text, cursor_column_within_visible).
pub fn visible_slice(text: &str, cursor: usize, avail: usize) -> (String, usize) {
    if avail == 0 {
        return (String::new(), 0);
    }
    let bounds = grapheme_boundaries(text);
    let clusters: Vec<&str> = bounds.windows(2).map(|w| &text[w[0]..w[1]]).collect();
    let widths: Vec<usize> = clusters.iter().map(|c| cluster_width(c)).collect();
    let total: usize = widths.iter().sum();
    if total <= avail {
        let col = width_before(text, cursor);
        return (text.to_owned(), col);
    }
    // cursor cluster index
    let cursor = cursor.min(text.len());
    let mut cur_idx = clusters.len();
    let mut acc = 0usize;
    for (i, w) in bounds.windows(2).enumerate() {
        if w[1] > cursor {
            cur_idx = i;
            break;
        }
        acc += widths[i];
        let _ = acc;
    }
    // window of clusters fitting avail, ending at/after cursor when possible
    let mut start = cur_idx;
    let mut used = 0usize;
    while start > 0 && used + widths[start - 1] <= avail {
        start -= 1;
        used += widths[start];
    }
    if used + widths.get(cur_idx).copied().unwrap_or(0) > avail && cur_idx > start {
        // cursor beyond window: shift so cursor is last visible
        start = cur_idx;
        used = 0;
        while start > 0 && used + widths[start - 1] <= avail {
            start -= 1;
            used += widths[start];
        }
    }
    let mut end = start;
    let mut wsum = 0usize;
    while end < clusters.len() && wsum + widths[end] <= avail {
        wsum += widths[end];
        end += 1;
    }
    if cur_idx >= end {
        // ensure cursor visible: prefer window ending at cursor
        end = (cur_idx + 1).min(clusters.len());
        wsum = widths[end - 1..end].iter().sum();
        start = end;
        while start > 0 && wsum + widths[start - 1] <= avail {
            start -= 1;
            wsum += widths[start];
        }
    }
    let visible: String = clusters[start..end].concat();
    let col: usize = widths[start..cur_idx.min(end)].iter().sum();
    (visible, col)
}

/// Wrap a logical line to terminal width (by grapheme clusters).
pub fn wrap_line(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return vec![text.to_owned()];
    }
    if text.is_empty() {
        return vec![String::new()];
    }
    let bounds = grapheme_boundaries(text);
    let mut lines = Vec::new();
    let mut cur = String::new();
    let mut cur_w = 0usize;
    for w in bounds.windows(2) {
        let cluster = &text[w[0]..w[1]];
        let cw = cluster_width(cluster);
        if cur_w + cw > width && !cur.is_empty() {
            lines.push(std::mem::take(&mut cur));
            cur_w = 0;
        }
        cur.push_str(cluster);
        cur_w += cw;
    }
    if !cur.is_empty() || lines.is_empty() {
        lines.push(cur);
    }
    lines
}

impl TextEdit {
    pub fn new(text: String) -> Self {
        let cursor = text.len();
        Self { text, cursor }
    }
    #[allow(dead_code)]
    pub fn set(&mut self, text: String) {
        self.text = text;
        self.cursor = self.text.len();
    }
    /// Insert at cursor; returns false (no change) if max_bytes would be exceeded.
    pub fn insert(&mut self, s: &str, max_bytes: usize) -> bool {
        if self.text.len() + s.len() > max_bytes {
            return false;
        }
        self.text.insert_str(self.cursor, s);
        self.cursor += s.len();
        true
    }
    pub fn backspace(&mut self) -> bool {
        if self.cursor == 0 {
            return false;
        }
        let prev = prev_boundary(&self.text, self.cursor);
        self.text.drain(prev..self.cursor);
        self.cursor = prev;
        true
    }
    pub fn delete(&mut self) -> bool {
        if self.cursor >= self.text.len() {
            return false;
        }
        let next = next_boundary(&self.text, self.cursor);
        self.text.drain(self.cursor..next);
        true
    }
    pub fn move_left(&mut self) {
        self.cursor = prev_boundary(&self.text, self.cursor);
    }
    pub fn move_right(&mut self) {
        self.cursor = next_boundary(&self.text, self.cursor);
    }
    pub fn home(&mut self) {
        self.cursor = 0;
    }
    pub fn end(&mut self) {
        self.cursor = self.text.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decomposed_unicode_backspace_removes_cluster() {
        let mut e = TextEdit::new("cafe\u{0301}".to_owned());
        assert!(e.backspace());
        assert_eq!(e.text, "caf");
    }

    #[test]
    fn zwj_emoji_is_one_cluster() {
        let mut e = TextEdit::new("a👨‍👩‍👧b".to_owned());
        e.cursor = "a👨‍👩‍👧".len();
        e.move_left();
        assert_eq!(e.cursor, 1);
        e.move_right();
        assert_eq!(e.cursor, "a👨‍👩‍👧".len());
        assert!(e.backspace());
        assert_eq!(e.text, "ab");
    }

    #[test]
    fn flag_pair_is_one_cluster() {
        let flag = "🇫🇷";
        assert_eq!(grapheme_boundaries(flag), vec![0, flag.len()]);
    }

    #[test]
    fn width_and_visible_slice_follow_cjk_cursor() {
        let text = "你好世界abc";
        assert_eq!(text_width(text), 2 * 4 + 3);
        let (vis, col) = visible_slice(text, text.len(), 5);
        assert!(text_width(&vis) <= 5);
        assert!(col < 5 || col <= 5);
        assert!(vis.ends_with('c'));
    }

    #[test]
    fn insert_respects_byte_bound() {
        let mut e = TextEdit::new("ab".to_owned());
        assert!(!e.insert("cd", 3));
        assert_eq!(e.text, "ab");
        assert!(e.insert("c", 3));
    }

    #[test]
    fn wrap_long_unicode_line() {
        let lines = wrap_line("你好世界你好世界", 4);
        assert_eq!(lines.len(), 4);
        assert!(lines.iter().all(|l| text_width(l) <= 4));
    }
}
