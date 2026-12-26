use rand::Rng;

const LOWERCASE: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const UPPERCASE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &[u8] = b"0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*()-_=+[]{};:,.<>?";

/// Diceware 风格词表（256 词，短小无歧义）。4 词 ≈ 32 bits 熵，6 词 ≈ 48 bits。
const WORDS: &[&str] = &[
    "apple", "arrow", "autumn", "badge", "baker", "basin", "beach", "beacon", "berry", "blade",
    "blaze", "bloom", "breeze", "brick", "bridge", "brook", "brush", "bubble", "bucket", "cabin",
    "cable", "camel", "candle", "canoe", "canyon", "castle", "cedar", "chain", "chair", "chalk",
    "charm", "cherry", "cider", "civic", "cliff", "cloud", "clover", "cobalt", "cocoa", "comet",
    "copper", "coral", "couch", "coyote", "crane", "creek", "crown", "crystal", "curtain", "daisy",
    "dancer", "dandelion", "dawn", "delta", "denim", "desert", "diamond", "dolphin", "donut", "dragon",
    "dream", "drift", "dune", "eagle", "ember", "falcon", "feather", "fern", "fiddle", "fjord",
    "flame", "flint", "flora", "forest", "fossil", "fountain", "fox", "frost", "galaxy", "garden",
    "garlic", "gem", "ginger", "glacier", "glider", "globe", "goblin", "gossamer", "granite", "grape",
    "grass", "gravel", "guitar", "gull", "harbor", "harvest", "hazel", "heather", "helix", "heron",
    "hill", "hollow", "honey", "horizon", "hornet", "hurricane", "iceberg", "igloo", "iris", "island",
    "ivory", "jade", "jasmine", "jelly", "jewel", "jungle", "kayak", "kettle", "kindle", "kiwi",
    "ladder", "lagoon", "lantern", "larch", "laurel", "lava", "leaf", "legend", "lemon", "light",
    "lily", "linen", "locket", "lotus", "lunar", "lyric", "magic", "magnet", "maple", "marble",
    "marina", "meadow", "melody", "mercury", "meteor", "mirror", "mist", "monarch", "moon", "mosaic",
    "moss", "mountain", "mystic", "nebula", "nectar", "nest", "night", "noble", "north", "novel",
    "oasis", "ocean", "olive", "onyx", "opaque", "opium", "orange", "orbit", "orchid", "otter",
    "oyster", "paddle", "panda", "pane", "paper", "parade", "pastel", "peach", "pearl", "pebble",
    "pepper", "petal", "phantom", "phoenix", "piano", "pigeon", "pillar", "pine", "pixel", "planet",
    "plasma", "plume", "poetry", "polar", "pony", "porch", "prism", "puddle", "pumpkin", "puzzle",
    "quartz", "quill", "rabbit", "radar", "rainbow", "raven", "reef", "relic", "rhino", "ribbon",
    "ridge", "river", "rocket", "robin", "rose", "ruby", "rustic", "saddle", "saffron", "sage",
    "sail", "sapphire", "saturn", "scarf", "season", "shadow", "shark", "shell", "sierra", "silver",
    "sky", "slate", "snow", "solar", "sonic", "spark", "sparrow", "sphere", "spice", "spring",
    "star", "storm", "stream", "summit", "sunset", "swan", "tiger", "timber", "topaz", "tornado",
    "trail", "treasure", "tulip", "tundra", "turtle", "twilight", "umbrella", "valley", "vapor", "velvet",
    "violet", "voyage", "walnut", "water", "wave", "willow", "winter", "wizard", "wonder", "wood",
    "yarn", "yellow", "yonder", "zebra", "zenith", "zephyr", "zero",
];

/// 易混淆字符：I/l/i/1/O/0
const AMBIGUOUS: [u8; 6] = [b'I', b'l', b'i', b'1', b'O', b'0'];

pub fn generate_password(
    length: usize,
    use_lower: bool,
    use_upper: bool,
    use_digits: bool,
    use_symbols: bool,
    exclude_ambiguous: bool,
) -> String {
    let filter = |cs: &[u8]| -> Vec<u8> {
        if !exclude_ambiguous {
            return cs.to_vec();
        }
        cs.iter().copied().filter(|&c| !AMBIGUOUS.contains(&c)).collect()
    };
    let mut charsets: Vec<Vec<u8>> = Vec::new();
    for (on, cs) in [use_lower, use_upper, use_digits, use_symbols]
        .iter()
        .zip([LOWERCASE, UPPERCASE, DIGITS, SYMBOLS])
    {
        if *on {
            let f = filter(cs);
            if !f.is_empty() {
                charsets.push(f);
            }
        }
    }
    if charsets.is_empty() {
        charsets.push(LOWERCASE.to_vec());
    }

    let n = length.max(charsets.len());
    let all: Vec<u8> = charsets.iter().flat_map(|cs| cs.iter().copied()).collect();
    let mut rng = rand::thread_rng();
    let mut result: Vec<u8> = Vec::with_capacity(n);

    for cs in &charsets {
        result.push(cs[rng.gen_range(0..cs.len())]);
    }
    for _ in charsets.len()..n {
        result.push(all[rng.gen_range(0..all.len())]);
    }
    for i in (1..result.len()).rev() {
        let j = rng.gen_range(0..=i);
        result.swap(i, j);
    }
    String::from_utf8(result).unwrap()
}

/// 生成可读短语密码（Diceware 风格）：words 个词用连字符连接。
pub fn generate_passphrase(words: usize) -> String {
    let n = words.clamp(2, 10);
    let mut rng = rand::thread_rng();
    let mut picked: Vec<&str> = Vec::with_capacity(n);
    for _ in 0..n {
        picked.push(WORDS[rng.gen_range(0..WORDS.len())]);
    }
    picked.join("-")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn respects_length() {
        for len in [4usize, 8, 16, 32] {
            let p = generate_password(len, true, true, true, true, false);
            assert_eq!(p.len(), len);
        }
    }

    #[test]
    fn includes_each_selected_charset() {
        let p = generate_password(20, true, true, true, true, false);
        assert!(p.chars().any(|c| c.is_ascii_lowercase()));
        assert!(p.chars().any(|c| c.is_ascii_uppercase()));
        assert!(p.chars().any(|c| c.is_ascii_digit()));
        assert!(p.chars().any(|c| !c.is_alphanumeric()));
    }

    #[test]
    fn excludes_unselected_charsets() {
        let p = generate_password(12, true, false, false, false, false);
        assert!(p.chars().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn excludes_ambiguous_chars() {
        let p = generate_password(40, true, true, true, true, true);
        assert!(!p.chars().any(|c| "Iil1O0".contains(c)));
        assert!(p.len() == 40);
    }

    #[test]
    fn empty_selection_defaults_to_lower() {
        let p = generate_password(8, false, false, false, false, false);
        assert_eq!(p.len(), 8);
        assert!(p.chars().all(|c| c.is_ascii_lowercase()));
    }

    #[test]
    fn length_never_below_charset_count() {
        let p = generate_password(2, true, true, true, true, false);
        assert!(p.len() >= 4);
    }

    #[test]
    fn passphrase_has_expected_word_count() {
        for n in [2usize, 4, 6] {
            let p = generate_passphrase(n);
            assert_eq!(p.split('-').count(), n);
            assert!(p.chars().all(|c| c.is_ascii_lowercase() || c == '-'));
        }
    }

    #[test]
    fn passphrase_clamps_range() {
        let p = generate_passphrase(100);
        assert!(p.split('-').count() <= 10);
    }
}
