// Pure translation text rules: provider-independent language detection, translation results and
// eligibility. Kept apart from the network workers so a client can share them without the transport.
pub use crate::language::Language;
pub use crate::translation_languages::{SourcePolicy, TargetLanguage};

pub const DEEPL_KEY_LIMIT: usize = 256;

pub fn valid_deepl_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= DEEPL_KEY_LIMIT && key.bytes().all(|b| b.is_ascii_graphic())
}

pub fn source_language(code: &str) -> Option<String> {
    let code = code.split(['-', '_']).next()?.to_ascii_lowercase();
    if !(2..=3).contains(&code.len()) || !code.bytes().all(|b| b.is_ascii_lowercase()) {
        return None;
    }
    let codes = [
        ("eng", "en"),
        ("rus", "ru"),
        ("spa", "es"),
        ("por", "pt"),
        ("ita", "it"),
        ("fra", "fr"),
        ("deu", "de"),
        ("ukr", "uk"),
        ("ara", "ar"),
        ("jpn", "ja"),
        ("cmn", "zh"),
        ("heb", "he"),
        ("pol", "pl"),
        ("kor", "ko"),
        ("nob", "nb"),
        ("dan", "da"),
        ("swe", "sv"),
        ("fin", "fi"),
        ("tur", "tr"),
        ("nld", "nl"),
        ("hun", "hu"),
        ("ces", "cs"),
        ("ell", "el"),
        ("bul", "bg"),
        ("bel", "be"),
        ("ron", "ro"),
        ("slv", "sl"),
        ("hrv", "hr"),
        ("srp", "sr"),
        ("mkd", "mk"),
        ("lit", "lt"),
        ("lav", "lv"),
        ("est", "et"),
        ("vie", "vi"),
        ("hin", "hi"),
        ("ben", "bn"),
        ("kat", "ka"),
        ("yid", "yi"),
        ("amh", "am"),
        ("jav", "jv"),
        ("mar", "mr"),
        ("kan", "kn"),
        ("tam", "ta"),
        ("urd", "ur"),
        ("tha", "th"),
        ("guj", "gu"),
        ("uzb", "uz"),
        ("pan", "pa"),
        ("aze", "az"),
        ("ind", "id"),
        ("tel", "te"),
        ("pes", "fa"),
        ("mal", "ml"),
        ("ori", "or"),
        ("mya", "my"),
        ("nep", "ne"),
        ("sin", "si"),
        ("khm", "km"),
        ("tuk", "tk"),
        ("aka", "ak"),
        ("zul", "zu"),
        ("sna", "sn"),
        ("afr", "af"),
        ("lat", "la"),
        ("slk", "sk"),
        ("cat", "ca"),
        ("tgl", "tl"),
        ("hye", "hy"),
        ("cym", "cy"),
        ("epo", "eo"),
        ("iw", "he"),
    ];
    Some(
        codes
            .iter()
            .find(|(from, _)| *from == code)
            .map_or(code.as_str(), |(_, to)| *to)
            .to_ascii_uppercase(),
    )
}

pub fn detect_source_language(text: &str) -> Option<String> {
    let letters: String = text.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.is_empty() {
        return None;
    }
    let script = [
        ("JA", '\u{3040}', '\u{30ff}'),
        ("KO", '\u{ac00}', '\u{d7af}'),
        ("ZH", '\u{4e00}', '\u{9fff}'),
        ("AR", '\u{0600}', '\u{06ff}'),
        ("HE", '\u{0590}', '\u{05ff}'),
        ("EL", '\u{0370}', '\u{03ff}'),
        ("HI", '\u{0900}', '\u{097f}'),
        ("TH", '\u{0e00}', '\u{0e7f}'),
    ];
    for (code, from, to) in script {
        if letters.chars().any(|c| (from..=to).contains(&c)) {
            return Some(code.into());
        }
    }
    if letters
        .chars()
        .any(|c| ('\u{0400}'..='\u{052f}').contains(&c))
    {
        return Some(
            if letters.contains(['і', 'ї', 'є', 'ґ']) {
                "UK"
            } else if letters.contains('ў') {
                "BE"
            } else {
                "RU"
            }
            .into(),
        );
    }
    // Letters used by one common language only. Chat is often typed without them, so the
    // vocabularies below still cover the plain-ASCII spelling.
    let markers = [
        ("PL", &['ą', 'ę', 'ł', 'ń', 'ś', 'ź', 'ż'][..]),
        ("CS", &['ě', 'ř', 'ů', 'ť', 'ď']),
        ("TR", &['ğ', 'ı', 'ş']),
    ];
    let lower = text.to_lowercase();
    for (code, letters) in markers {
        if lower.contains(letters) {
            return Some(code.into());
        }
    }
    let words: Vec<_> = lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .collect();
    let vocabularies = [
        (
            "EN",
            &[
                "hello", "hi", "hey", "thanks", "thank", "please", "the", "where", "what", "you",
                "your", "with", "have", "this", "there",
            ][..],
        ),
        (
            "ES",
            &[
                "hola", "gracias", "buenos", "buenas", "donde", "dónde", "quiero", "tengo",
                "estoy", "está", "estás", "ustedes", "vosotros",
            ],
        ),
        (
            "FR",
            &[
                "bonjour", "salut", "merci", "avec", "vous", "pour", "suis", "cette", "dans",
                "votre",
            ],
        ),
        (
            "DE",
            &[
                "hallo", "danke", "bitte", "nicht", "ich", "und", "haben", "mein", "deine", "ist",
            ],
        ),
        (
            "PT",
            &[
                "olá", "obrigado", "obrigada", "você", "vocês", "estou", "tenho", "quero",
            ],
        ),
        (
            "IT",
            &[
                "ciao",
                "grazie",
                "buongiorno",
                "sono",
                "dove",
                "questo",
                "voglio",
            ],
        ),
        // Frequent chat words, with and without diacritics, that are not English words.
        (
            "PL",
            &[
                "jest",
                "nie",
                "tak",
                "sie",
                "się",
                "jak",
                "czy",
                "ale",
                "mam",
                "masz",
                "gdzie",
                "co",
                "tam",
                "siema",
                "dzieki",
                "dzięki",
                "prosze",
                "proszę",
                "witam",
                "czesc",
                "cześć",
                "jestem",
                "jestes",
                "jesteś",
                "mnie",
                "ciebie",
                "tylko",
                "jeszcze",
                "teraz",
                "dobra",
                "dobrze",
                "spoko",
                "juz",
                "już",
                "moze",
                "może",
                "chce",
                "chcę",
                "wiem",
                "cos",
                "coś",
                "kto",
                "kiedy",
                "wszyscy",
                "wszystkim",
                "trzeba",
                "bardzo",
                "troche",
                "trochę",
                "mozesz",
                "możesz",
                "tez",
                "też",
                "kurwa",
            ],
        ),
        (
            "FI",
            &[
                "moi", "hei", "kiitos", "mitä", "mita", "missä", "missa", "minä", "mina", "sinä",
                "sina", "kuuluu", "joo", "olen", "onko", "tänne", "tanne", "nyt", "kyllä", "kylla",
                "kaikki", "vittu",
            ],
        ),
        (
            "NL",
            &[
                "niet", "het", "een", "jij", "waar", "bedankt", "goed", "heb", "jullie", "maar",
                "ook", "nog",
            ],
        ),
        (
            "SV",
            &[
                "jag", "inte", "och", "är", "tack", "vad", "hur", "varför", "varfor", "vill", "ska",
            ],
        ),
        (
            "DA",
            &[
                "jeg", "ikke", "hvad", "hvor", "hvordan", "også", "godt", "meget", "nogen", "noget",
            ],
        ),
        (
            "CS",
            &[
                "ahoj", "děkuji", "dekuji", "díky", "diky", "prosím", "prosim", "není", "neni",
                "jsem", "jsi", "kde", "proč", "proc", "ano", "taky", "tady", "nevím", "nevim",
            ],
        ),
        (
            "TR",
            &[
                "merhaba",
                "selam",
                "nasılsın",
                "nasilsin",
                "teşekkürler",
                "tesekkurler",
                "evet",
                "hayır",
                "hayir",
                "bir",
                "yok",
                "burada",
                "nerede",
                "tamam",
                "kanka",
            ],
        ),
    ];
    let mut best = None;
    let mut count = 0;
    for (code, vocabulary) in vocabularies {
        let score = words
            .iter()
            .filter(|word| vocabulary.contains(word))
            .count();
        if score > count {
            best = Some(code);
            count = score;
        } else if score == count {
            best = None;
        }
    }
    best.map(str::to_owned)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Translation {
    pub text: String,
    pub source_language: Option<String>,
}

impl Translation {
    /// True when this is not a real translation: the provider reports the text was already in
    /// `target`, or only case, spacing or punctuation changed. Such results are discarded.
    pub fn is_noop(&self, original: &str, target: TargetLanguage) -> bool {
        let letters = |s: &str| -> String {
            s.chars()
                .filter(|c| c.is_alphanumeric())
                .flat_map(char::to_lowercase)
                .collect()
        };
        self.source_language.as_deref() == Some(target.source_code().as_str())
            || letters(&self.text) == letters(original)
    }
}

/// Any non-command text with a letter is sent; providers detect the source language.
pub fn needs_translation(text: &str) -> bool {
    !text.trim_start().starts_with('/') && text.chars().any(char::is_alphabetic)
}
pub fn needs_english(text: &str) -> bool {
    needs_translation(text)
}
/// What happened to a translation request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Submission {
    Queued,
    /// The text needs no translation (or is too long) for this target and source policy.
    Skipped,
    /// The worker queue is full or stopped; the same request can succeed later.
    Busy,
}
