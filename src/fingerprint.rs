/// Deterministic content fingerprints used to tie derived caches to the exact
/// graph bytes they were built from.
///
/// FNV-1a is used instead of `DefaultHasher` because cache identity must not
/// change between Rust releases.
pub(crate) fn content_fingerprint(bytes: &[u8]) -> String {
    format!("{:016x}", fnv1a64(bytes))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::content_fingerprint;

    #[test]
    fn fingerprint_is_stable_and_content_dependent() {
        assert_eq!(content_fingerprint(b"graph"), content_fingerprint(b"graph"));
        assert_ne!(
            content_fingerprint(b"graph"),
            content_fingerprint(b"graph ")
        );
        assert_eq!(content_fingerprint(b"").len(), 16);
    }
}
