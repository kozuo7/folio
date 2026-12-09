use rand::Rng;

/// Unambiguous lowercase alphabet (no 0/o, 1/l/i) so IDs survive being read aloud or retyped.
const ALPHABET: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";

/// Generate a short stable ID such as `a-k7q2mx` (assignment), `t-…` (task), `e-…` (event),
/// `c-…` (course). IDs are assigned once at insert and never change.
pub fn new_id(prefix: char) -> String {
    let mut rng = rand::thread_rng();
    let body: String = (0..6)
        .map(|_| ALPHABET[rng.gen_range(0..ALPHABET.len())] as char)
        .collect();
    format!("{prefix}-{body}")
}

/// Turn a term name like "Fall 2026" into a stable slug like `fall-2026`.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !dash && !out.is_empty() {
            out.push('-');
            dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slugs() {
        assert_eq!(slugify("Fall 2026"), "fall-2026");
        assert_eq!(slugify("  Summer — 2027 (II) "), "summer-2027-ii");
    }
    #[test]
    fn ids_shape() {
        let id = new_id('a');
        assert_eq!(id.len(), 8);
        assert!(id.starts_with("a-"));
    }
}
