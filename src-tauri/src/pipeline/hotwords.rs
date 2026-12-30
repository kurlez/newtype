//! Hot-word replacement before the LLM. Aliases and regex run on the transcript.
//! Canonical spellings with no alias are prompt-only.

use std::borrow::Cow;

use pinyin::ToPinyin;
use serde::{Deserialize, Serialize};

use super::ModuleStatus;

pub fn status() -> ModuleStatus {
    ModuleStatus {
        name: "hotwords",
        status: "ready",
        note: "Terms are sent as a cloud speech hint and listed in the rewrite prompt. Alias and regex replacement still run before the model.",
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Hotword {
    pub canonical: String,
    pub aliases: Vec<String>,
    /// Regular expression replaced with `canonical`. Empty means unused.
    pub pattern: String,
}

impl Default for Hotword {
    fn default() -> Self {
        Self {
            canonical: String::new(),
            aliases: Vec::new(),
            pattern: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotwordError {
    pub message: String,
}

impl std::fmt::Display for HotwordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

pub fn validate(words: &[Hotword]) -> Result<(), HotwordError> {
    for word in words {
        let canonical = word.canonical.trim();
        if canonical.is_empty() && (!word.aliases.is_empty() || !word.pattern.trim().is_empty()) {
            return Err(HotwordError {
                message: "A hot word needs the spelling that should be inserted.".into(),
            });
        }
        if word.pattern.trim().chars().count() > 200 {
            return Err(HotwordError {
                message: "Hot-word patterns are limited to 200 characters.".into(),
            });
        }
        if !word.pattern.trim().is_empty() {
            regex::Regex::new(word.pattern.trim()).map_err(|err| HotwordError {
                message: format!("Could not compile hot-word pattern: {err}"),
            })?;
        }
        for alias in &word.aliases {
            if alias.trim().is_empty() {
                return Err(HotwordError {
                    message: format!("\"{canonical}\" has an empty mishearing."),
                });
            }
        }
    }
    Ok(())
}

/// Longest aliases first, then each user regex once. Replacements are literal.
pub fn apply(text: &str, words: &[Hotword]) -> String {
    let mut current = Cow::Borrowed(text);
    for rule in replacements(words) {
        rule.apply_to(&mut current);
    }
    current.into_owned()
}

struct Replacement<'a> {
    pattern: regex::Regex,
    canonical: &'a str,
    keep_boundaries: bool,
}

impl Replacement<'_> {
    fn apply_to(&self, text: &mut Cow<'_, str>) {
        let changed = if self.keep_boundaries {
            self.pattern.replace_all(text, |caps: &regex::Captures| {
                format!("{}{}{}", &caps[1], self.canonical, &caps[3])
            })
        } else {
            self.pattern
                .replace_all(text, regex::NoExpand(self.canonical))
        };
        if let Cow::Owned(value) = changed {
            *text = Cow::Owned(value);
        }
    }
}

// Compile on demand so dictation never holds the whole dictionary of regexes.
fn replacements(words: &[Hotword]) -> impl Iterator<Item = Replacement<'_>> {
    let mut aliases = Vec::new();
    for word in words {
        let canonical = word.canonical.trim();
        if canonical.is_empty() {
            continue;
        }
        for alias in &word.aliases {
            let alias = alias.trim();
            if !alias.is_empty() {
                aliases.push((alias.chars().count(), alias, canonical));
            }
        }
    }
    aliases.sort_by_key(|(len, _, _)| std::cmp::Reverse(*len));

    let aliases = aliases.into_iter().filter_map(|(_, alias, canonical)| {
        Some(Replacement {
            pattern: regex::Regex::new(&alias_pattern(alias)).ok()?,
            canonical,
            keep_boundaries: alias.is_ascii(),
        })
    });
    let patterns = words.iter().filter_map(|word| {
        let pattern = word.pattern.trim();
        let canonical = word.canonical.trim();
        if pattern.is_empty() || canonical.is_empty() {
            return None;
        }
        Some(Replacement {
            pattern: regex::Regex::new(pattern).ok()?,
            canonical,
            keep_boundaries: false,
        })
    });
    aliases.chain(patterns)
}

/// Character budget for the speech-model prompt. Groq rejects anything over
/// 896 characters. OpenAI asks for well under 224 tokens, so 800 characters
/// stays inside that. Other providers use the same conservative cap.
pub fn asr_prompt_limit(provider: &str) -> usize {
    match provider {
        "groq" => 896,
        _ => 800,
    }
}

/// Terms that fit in `max_chars`, newest first, each term kept whole.
///
/// A term longer than the whole budget is skipped. Once the next term would
/// cross the budget, the rest are left out. The separator is `, `.
/// Returns `(prompt, kept, offered)`.
pub fn asr_prompt_budget(words: &[Hotword], max_chars: usize) -> (String, usize, usize) {
    let offered = words
        .iter()
        .filter(|word| !word.canonical.trim().is_empty())
        .count();
    let mut chosen: Vec<&str> = Vec::new();
    let mut used = 0usize;
    for word in words.iter().rev() {
        let term = word.canonical.trim();
        if term.is_empty() {
            continue;
        }
        let len = term.chars().count();
        if len > max_chars {
            continue;
        }
        let extra = if chosen.is_empty() { len } else { len + 2 };
        if used + extra > max_chars {
            break;
        }
        chosen.push(term);
        used += extra;
    }
    let kept = chosen.len();
    (chosen.join(", "), kept, offered)
}

pub fn asr_prompt(words: &[Hotword], max_chars: usize) -> String {
    asr_prompt_budget(words, max_chars).0
}

/// Native hotwords for one provider, newest terms first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NativeHotwords {
    pub terms: Vec<String>,
    pub offered: usize,
    pub kept: usize,
    pub limit: usize,
}

/// Volcengine `bigmodel_nostream` accepts 5000 direct hotwords. A term is
/// never cut. DashScope Qwen-Audio accepts 2000; Paraformer accepts 500.
/// A term that breaks that provider's own length rule is skipped.
pub fn native_hotwords(words: &[Hotword], limit: usize, fits: impl Fn(&str) -> bool) -> NativeHotwords {
    let mut terms = Vec::new();
    let mut offered = 0usize;
    for word in words.iter().rev() {
        let term = word.canonical.trim();
        if term.is_empty() {
            continue;
        }
        offered += 1;
        if terms.len() >= limit || !fits(term) {
            continue;
        }
        terms.push(term.to_string());
    }
    let kept = terms.len();
    NativeHotwords {
        terms,
        offered,
        kept,
        limit,
    }
}

/// DashScope hotword text rule: 15 characters when any character is not
/// ASCII, otherwise at most 7 words.
pub fn dashscope_term_ok(term: &str) -> bool {
    if term.chars().any(|ch| !ch.is_ascii()) {
        term.chars().count() <= 15
    } else {
        term.split_whitespace().filter(|part| !part.is_empty()).count() <= 7
    }
}

pub fn dashscope_hotword_limit(model: &str) -> usize {
    if model.trim().starts_with("paraformer") {
        500
    } else {
        2000
    }
}

/// Spellings passed to a cloud speech model as a hint. Alias replacement
/// still runs after recognition, before the rewrite.
pub fn asr_hint(words: &[Hotword]) -> String {
    asr_prompt(words, asr_prompt_limit("openai"))
}

pub fn export_json(words: &[Hotword]) -> Result<String, String> {
    let terms: Vec<serde_json::Value> = words
        .iter()
        .map(|word| {
            serde_json::json!({
                "term": word.canonical,
                "replacements": word.aliases,
                "pattern": word.pattern,
            })
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({
        "version": 1,
        "terms": terms,
    }))
    .map_err(|err| err.to_string())
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DictionaryHit {
    pub applied: Vec<String>,
    pub possible: Vec<String>,
}

/// Analyze each raw transcript against each word independently. Compile a word's
/// rules once for the whole batch, then release them before the next word.
pub fn analyze_history<'a>(
    rows: impl IntoIterator<Item = &'a str>,
    words: &[Hotword],
) -> Vec<DictionaryHit> {
    if words.is_empty() {
        return rows.into_iter().map(|_| DictionaryHit::default()).collect();
    }
    let rows: Vec<_> = rows.into_iter().map(Transcript::new).collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let mut hits = vec![DictionaryHit::default(); rows.len()];
    for word in words {
        let canonical = word.canonical.trim();
        if canonical.is_empty() {
            continue;
        }
        let rules: Vec<_> = replacements(std::slice::from_ref(word)).collect();
        let targets: Vec<_> = std::iter::once(canonical)
            .chain(word.aliases.iter().map(|alias| alias.trim()))
            .map(Spelling::new)
            .collect();
        for (row, hit) in rows.iter().zip(&mut hits) {
            let mut current = Cow::Borrowed(row.raw);
            for rule in &rules {
                rule.apply_to(&mut current);
            }
            if current != row.raw {
                if !hit.applied.iter().any(|item| item == canonical) {
                    hit.applied.push(canonical.to_string());
                }
            } else if hit.possible.len() < 6
                && !hit.possible.iter().any(|item| item == canonical)
                && !row.lower.contains(&targets[0].lower)
                && targets
                    .iter()
                    .any(|target| target.len >= 2 && row.phonetic_close(target))
            {
                hit.possible.push(canonical.to_string());
            }
        }
    }
    hits
}

struct Spelling<'a> {
    text: &'a str,
    lower: String,
    pinyin: String,
    len: usize,
}

impl<'a> Spelling<'a> {
    fn new(text: &'a str) -> Self {
        let mut pinyin = String::with_capacity(text.len());
        for ch in text.chars() {
            append_pinyin(&mut pinyin, ch);
        }
        Self {
            text,
            lower: text.to_lowercase(),
            pinyin,
            len: text.chars().count(),
        }
    }
}

struct Transcript<'a> {
    raw: &'a str,
    lower: String,
    pinyin: String,
    // Byte offsets into both strings at each character boundary, including the end.
    offsets: Vec<(usize, usize)>,
    tokens: Vec<Spelling<'a>>,
}

impl<'a> Transcript<'a> {
    fn new(raw: &'a str) -> Self {
        let mut pinyin = String::with_capacity(raw.len());
        let mut offsets = Vec::with_capacity(raw.chars().count() + 1);
        for (index, ch) in raw.char_indices() {
            offsets.push((index, pinyin.len()));
            append_pinyin(&mut pinyin, ch);
        }
        offsets.push((raw.len(), pinyin.len()));
        Self {
            raw,
            lower: raw.to_lowercase(),
            pinyin,
            offsets,
            tokens: tokens(raw),
        }
    }

    fn phonetic_close(&self, target: &Spelling<'_>) -> bool {
        let py_len = target.pinyin.chars().count();
        if py_len >= 3 && self.pinyin == target.pinyin && !self.lower.contains(&target.lower) {
            return true;
        }
        if py_len >= 4 && close_edit(&self.pinyin, &target.pinyin, allowed(py_len)) {
            return true;
        }
        let ascii = target.text.is_ascii();
        for offsets in self.offsets.windows(target.len + 1) {
            let (start, py_start) = offsets[0];
            let (end, py_end) = offsets[target.len];
            let window = &self.raw[start..end];
            if window.eq_ignore_ascii_case(target.text) {
                continue;
            }
            if py_len >= 3 && self.pinyin[py_start..py_end] == target.pinyin {
                return true;
            }
            // Equal-length windows can be one edit apart only by substitution.
            if !ascii
                && window
                    .chars()
                    .zip(target.text.chars())
                    .filter(|(a, b)| a != b)
                    .take(2)
                    .count()
                    == 1
            {
                return true;
            }
        }
        if ascii && target.len < 4 {
            return false;
        }
        for token in &self.tokens {
            if token.text.eq_ignore_ascii_case(target.text) {
                continue;
            }
            let limit = allowed(target.len.max(token.len));
            if close_edit(&token.lower, &target.lower, limit) {
                return true;
            }
            if py_len >= 3 && token.pinyin == target.pinyin && token.pinyin != target.lower {
                return true;
            }
        }
        false
    }
}

fn allowed(len: usize) -> usize {
    if len <= 4 {
        1
    } else if len <= 8 {
        2
    } else {
        3
    }
}

fn tokens(raw: &str) -> Vec<Spelling<'_>> {
    let mut tokens = Vec::new();
    let mut start = 0;
    let mut cjk = false;
    for (index, ch) in raw.char_indices() {
        let this_cjk = is_cjk(ch);
        let keep = ch.is_ascii_alphanumeric() || this_cjk;
        if start < index && (!keep || this_cjk != cjk) {
            tokens.push(Spelling::new(&raw[start..index]));
            start = index;
        }
        if !keep {
            start = index + ch.len_utf8();
        }
        cjk = this_cjk;
    }
    if start < raw.len() {
        tokens.push(Spelling::new(&raw[start..]));
    }
    tokens
}

fn is_cjk(ch: char) -> bool {
    matches!(ch,
        '\u{3400}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}'
    )
}

fn append_pinyin(out: &mut String, ch: char) {
    if let Some(py) = ch.to_pinyin() {
        out.push_str(py.plain());
    } else if ch.is_ascii_alphanumeric() {
        out.push(ch.to_ascii_lowercase());
    }
}

// Only nonzero distances within the threshold are considered near misses.
fn close_edit(left: &str, right: &str, limit: usize) -> bool {
    if left == right
        || left.len().abs_diff(right.len()) > 4 * limit
        || left.chars().count().abs_diff(right.chars().count()) > limit
    {
        return false;
    }
    let right: Vec<char> = right.chars().collect();
    let mut previous: Vec<usize> = (0..=right.len()).collect();
    let mut current = vec![limit + 1; right.len() + 1];
    for (i, left_ch) in left.chars().enumerate() {
        // A match within the limit cannot stray farther than that many
        // columns from the diagonal. Fence off stale cells from the prior row.
        let row = i + 1;
        let start = row.saturating_sub(limit).max(1);
        let end = (row + limit).min(right.len());
        current[start - 1] = if start == 1 { row } else { limit + 1 };
        if end < right.len() {
            current[end + 1] = limit + 1;
        }
        let mut best = current[start - 1];
        for col in start..=end {
            let cost = usize::from(left_ch != right[col - 1]);
            current[col] = (previous[col] + 1)
                .min(current[col - 1] + 1)
                .min(previous[col - 1] + cost);
            best = best.min(current[col]);
        }
        if best > limit {
            return false;
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[right.len()] <= limit
}

/// Merge imported terms into the existing list. The same spelling (case-sensitive,
/// after trimming) keeps one entry and unions aliases.
pub fn merge(existing: &[Hotword], incoming: &[Hotword]) -> Vec<Hotword> {
    let mut out = Vec::new();
    for word in existing.iter().chain(incoming.iter()) {
        let canonical = word.canonical.trim();
        if canonical.is_empty() {
            continue;
        }
        if let Some(slot) = out.iter_mut().find(|item: &&mut Hotword| item.canonical == canonical) {
            for alias in &word.aliases {
                let alias = alias.trim();
                if !alias.is_empty() && !slot.aliases.iter().any(|have| have == alias) {
                    slot.aliases.push(alias.to_string());
                }
            }
            if slot.pattern.trim().is_empty() && !word.pattern.trim().is_empty() {
                slot.pattern = word.pattern.trim().to_string();
            }
        } else {
            out.push(Hotword {
                canonical: canonical.to_string(),
                aliases: word
                    .aliases
                    .iter()
                    .map(|alias| alias.trim().to_string())
                    .filter(|alias| !alias.is_empty())
                    .collect(),
                pattern: word.pattern.trim().to_string(),
            });
        }
    }
    out
}

pub fn import_any(body: &str) -> Result<Vec<Hotword>, HotwordError> {
    let trimmed = body.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        return import_json(trimmed);
    }
    import_lines(trimmed)
}

fn import_lines(body: &str) -> Result<Vec<Hotword>, HotwordError> {
    let mut words = Vec::new();
    for (index, line) in body.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        match parse_line(line) {
            Ok(Some(word)) => words.push(word),
            Ok(None) => {}
            Err(err) => {
                return Err(HotwordError {
                    message: format!("Line {}: {}", index + 1, err.message),
                });
            }
        }
    }
    validate(&words)?;
    Ok(words)
}

fn parse_line(line: &str) -> Result<Option<Hotword>, HotwordError> {
    let (term, rest) = match split_first_comma(line) {
        Some(pair) => pair,
        None => {
            return Ok(Some(Hotword {
                canonical: line.to_string(),
                aliases: Vec::new(),
                pattern: String::new(),
            }));
        }
    };
    if is_header(&term, &rest) {
        return Ok(None);
    }
    if term.is_empty() {
        return Err(HotwordError {
            message: "A line needs a term before the comma.".into(),
        });
    }
    let aliases = rest
        .split('|')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    Ok(Some(Hotword {
        canonical: term,
        aliases,
        pattern: String::new(),
    }))
}

fn split_first_comma(line: &str) -> Option<(String, String)> {
    let (left, right) = line.split_once(',')?;
    Some((unquote(left.trim()), unquote(right.trim())))
}

fn unquote(value: &str) -> String {
    let value = value.trim();
    if value.len() >= 2 && value.starts_with('"') && value.ends_with('"') {
        value[1..value.len() - 1].replace("\"\"", "\"").trim().to_string()
    } else {
        value.to_string()
    }
}

fn is_header(term: &str, rest: &str) -> bool {
    term.eq_ignore_ascii_case("term")
        && (rest.eq_ignore_ascii_case("replacements")
            || rest.eq_ignore_ascii_case("replacement")
            || rest.eq_ignore_ascii_case("aliases")
            || rest.eq_ignore_ascii_case("repl1|repl2"))
}

pub fn import_json(body: &str) -> Result<Vec<Hotword>, HotwordError> {
    let parsed: serde_json::Value = serde_json::from_str(body.trim()).map_err(|err| HotwordError {
        message: format!("Dictionary file is not JSON: {err}"),
    })?;
    let list = if let Some(terms) = parsed.get("terms").and_then(|value| value.as_array()) {
        terms
    } else if let Some(terms) = parsed.as_array() {
        terms
    } else {
        return Err(HotwordError {
            message: "Dictionary file needs a terms array.".into(),
        });
    };
    let mut words = Vec::new();
    for item in list {
        let canonical = string_field(item, &["term", "canonical"]);
        let aliases = string_list(item, &["replacements", "aliases"]);
        let pattern = string_field(item, &["pattern"]);
        if canonical.trim().is_empty() && aliases.is_empty() && pattern.trim().is_empty() {
            continue;
        }
        words.push(Hotword {
            canonical,
            aliases,
            pattern,
        });
    }
    validate(&words)?;
    Ok(words)
}

fn string_field(item: &serde_json::Value, keys: &[&str]) -> String {
    for key in keys {
        if let Some(value) = item.get(*key).and_then(|value| value.as_str()) {
            return value.trim().to_string();
        }
    }
    String::new()
}

fn string_list(item: &serde_json::Value, keys: &[&str]) -> Vec<String> {
    for key in keys {
        if let Some(value) = item.get(*key) {
            if let Some(text) = value.as_str() {
                return text
                    .split(',')
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_string)
                    .collect();
            }
            if let Some(list) = value.as_array() {
                return list
                    .iter()
                    .filter_map(|part| part.as_str())
                    .map(str::trim)
                    .filter(|part| !part.is_empty())
                    .map(str::to_string)
                    .collect();
            }
        }
    }
    Vec::new()
}

pub fn prompt_block(words: &[Hotword]) -> String {
    let mut lines = Vec::new();
    for word in words {
        let canonical = word.canonical.trim();
        if canonical.is_empty() {
            continue;
        }
        let mut heard: Vec<String> = word
            .aliases
            .iter()
            .map(|alias| alias.trim())
            .filter(|alias| !alias.is_empty())
            .map(str::to_string)
            .collect();
        if !word.pattern.trim().is_empty() {
            heard.push(format!("/{}", word.pattern.trim()));
        }
        if heard.is_empty() {
            lines.push(format!("- {canonical}"));
        } else {
            lines.push(format!("- {} → {canonical}", heard.join(" / ")));
        }
    }
    if lines.is_empty() {
        "无".to_string()
    } else {
        lines.join("\n")
    }
}

fn alias_pattern(alias: &str) -> String {
    let parts: Vec<String> = alias
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .map(regex::escape)
        .collect();
    let body = parts.join(r"\s+");
    if alias.is_ascii() {
        // The regex crate has no look-around. Keep the characters on either side.
        format!(r"(?i)(^|[^A-Za-z0-9_])({body})($|[^A-Za-z0-9_])")
    } else {
        format!(r"(?i){body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(canonical: &str, aliases: &[&str], pattern: &str) -> Hotword {
        Hotword {
            canonical: canonical.to_string(),
            aliases: aliases.iter().map(|alias| (*alias).to_string()).collect(),
            pattern: pattern.to_string(),
        }
    }

    #[test]
    fn longest_alias_wins_and_ascii_respects_boundaries() {
        let words = vec![
            word("X", &["cloud"], ""),
            word("Claude Code", &["cloud code", "扣的 code"], ""),
            word("API", &["api"], ""),
        ];
        assert_eq!(
            apply("帮我用 cloud code 写一个脚本", &words),
            "帮我用 Claude Code 写一个脚本"
        );
        assert_eq!(apply("扣的 code 可以", &words), "Claude Code 可以");
        assert_eq!(apply("the API is ready", &words), "the API is ready");
        assert_eq!(apply("RAPID", &words), "RAPID");
        assert_eq!(apply("xxxAPIxxx", &words), "xxxAPIxxx");
    }

    #[test]
    fn regex_replacement_is_literal() {
        let words = vec![word("GPT 4.5", &[], r"GPT\s*四点五")];
        assert_eq!(
            apply("价格是 GPT四点五 美元", &words),
            "价格是 GPT 4.5 美元"
        );
        let dollars = vec![word("$1", &[], "bucks")];
        assert_eq!(apply("5 bucks", &dollars), "5 $1");
    }

    #[test]
    fn invalid_pattern_is_rejected_and_prompt_lists_spellings() {
        let bad = vec![word("Token", &[], "(")];
        assert!(validate(&bad).is_err());
        let words = vec![
            word("Token", &[], ""),
            word("Claude Code", &["cloud code"], ""),
        ];
        let block = prompt_block(&words);
        assert!(block.contains("- Token"));
        assert!(block.contains("cloud code → Claude Code"));
        assert!(validate(&words).is_ok());
        assert_eq!(asr_hint(&words), "Claude Code, Token");
    }

    #[test]
    fn dictionary_json_round_trips_and_rejects_a_bad_pattern() {
        let words = vec![word("Claude Code", &["cloud code", "扣的 code"], "")];
        let json = export_json(&words).unwrap();
        assert!(json.contains("\"term\""));
        assert!(json.contains("replacements"));
        let loaded = import_json(&json).unwrap();
        assert_eq!(loaded, words);
        let legacy = r#"[{"canonical":"API","aliases":"a p i","pattern":""}]"#;
        let from_legacy = import_json(legacy).unwrap();
        assert_eq!(from_legacy[0].canonical, "API");
        assert_eq!(from_legacy[0].aliases, vec!["a p i".to_string()]);
        assert!(import_json(r#"{"terms":[{"term":"X","pattern":"("}]}"#).is_err());
        assert!(import_json("not json").is_err());
    }

    #[test]
    fn import_merges_json_lines_and_csv_without_case_insensitive_collisions() {
        let existing = vec![word("Zorblax", &["zor"], "")];
        let json = r#"{"version":1,"terms":[{"term":"Zorblax","replacements":["zorblx"],"pattern":""},{"term":"Fnordix","replacements":[],"pattern":""}]}"#;
        let from_json = import_any(json).unwrap();
        let merged = merge(&existing, &from_json);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].canonical, "Zorblax");
        assert_eq!(merged[0].aliases, vec!["zor".to_string(), "zorblx".to_string()]);
        assert_eq!(merged[1].canonical, "Fnordix");

        let lines = "QuuxWidget\nZorblax,zor|extra\nzorblax\nterm,replacements\n";
        let from_lines = import_any(lines).unwrap();
        assert_eq!(from_lines[0].canonical, "QuuxWidget");
        assert!(from_lines[0].aliases.is_empty());
        assert_eq!(from_lines[1].aliases, vec!["zor".to_string(), "extra".to_string()]);
        assert_eq!(from_lines[2].canonical, "zorblax");
        let again = merge(&merged, &from_lines);
        assert!(again.iter().any(|item| item.canonical == "Zorblax"));
        assert!(again.iter().any(|item| item.canonical == "zorblax"));
        assert_eq!(again.iter().filter(|item| item.canonical == "Zorblax").count(), 1);
        let zorblax = again.iter().find(|item| item.canonical == "Zorblax").unwrap();
        assert!(zorblax.aliases.iter().any(|alias| alias == "extra"));
        assert_eq!(zorblax.aliases.iter().filter(|alias| *alias == "zor").count(), 1);
    }

    #[test]
    fn dictionary_hits_mark_an_applied_alias_and_a_near_miss() {
        let words = vec![
            word("QuuxWidget", &["quux widget"], ""),
            word("Fnordix", &[], ""),
            word("中文", &[], ""),
        ];
        let hits = analyze_history(
            [
                "please use quux widget today",
                "please use QuuxWiget today",
                "这是中闻测试",
            ],
            &words,
        );
        let hit = &hits[0];
        assert_eq!(hit.applied, vec!["QuuxWidget".to_string()]);
        assert!(!hit.possible.iter().any(|item| item == "QuuxWidget"));

        let miss = &hits[1];
        assert!(miss.applied.is_empty());
        assert!(miss.possible.iter().any(|item| item == "QuuxWidget"));

        let homophone = &hits[2];
        assert!(homophone.possible.iter().any(|item| item == "中文"));
        assert!(homophone.applied.is_empty());
    }

    #[test]
    fn near_misses_require_a_nonzero_distance_within_the_limit() {
        assert!(!close_edit("same", "same", 2));
        assert!(close_edit("abcde", "abcd", 1));
        assert!(close_edit("abcd", "abcde", 1));
        assert!(close_edit("🙂项目A", "项目A", 1));
        assert!(close_edit("ab中文cd", "中文cde", 3));
        assert!(!close_edit("ab中文cd", "中文cde", 2));
        assert!(!close_edit("unrelated", "different", 3));
    }

    #[test]
    fn history_checks_each_word_against_the_original_transcript() {
        let words = [
            word("Beta", &["alpha", "beta"], ""),
            word("Gamma", &["Beta"], ""),
            word("$1", &[], r"al(pha)"),
            word("Beta", &["alpha"], ""),
        ];
        let hits = analyze_history(["alpha!", "Beta", "alphabet", ""], &words);
        assert_eq!(hits[0].applied, ["Beta", "$1"]);
        assert_eq!(hits[1].applied, ["Gamma"]);
        assert_eq!(hits[2].applied, ["$1"]);
        assert_eq!(hits[3], DictionaryHit::default());
        assert_eq!(analyze_history(["alpha"], &[]), [DictionaryHit::default()]);
        assert!(analyze_history([], &words).is_empty());
    }

    #[test]
    fn history_keeps_unicode_windows_and_caps_only_possible_hits() {
        let words = [
            word("中文", &[], ""),
            word("中文", &[], ""),
            word("中甲", &[], ""),
            word("中乙", &[], ""),
            word("中丙", &[], ""),
            word("中丁", &[], ""),
            word("中戊", &[], ""),
            word("中己", &[], ""),
            word("Project", &["proj"], ""),
        ];
        let hits = analyze_history(["🌍中闻，proj", "中文"], &words);
        assert_eq!(
            hits[0].possible,
            ["中文", "中甲", "中乙", "中丙", "中丁", "中戊"]
        );
        assert_eq!(hits[0].applied, ["Project"]);
        assert!(!hits[1].possible.iter().any(|item| item == "中文"));

        // Two substitutions. Only the pinyin of the window matches.
        let hits = analyze_history(["请看🙂忠闻！"], &[word("中文", &[], "")]);
        assert_eq!(hits[0].possible, ["中文"]);
    }

    #[test]
    fn asr_prompt_keeps_whole_terms_inside_each_provider_budget() {
        assert_eq!(asr_prompt_limit("groq"), 896);
        assert_eq!(asr_prompt_limit("openai"), 800);
        assert_eq!(asr_prompt_limit("dashscope"), 800);

        let words = vec![
            word("Zorblax", &[], ""),
            word("青岚计划", &["qinglan"], ""),
            word("Fnordix", &[], ""),
            word("VERYLONGMADEUPTERMTHATSHOULDNOTBESPLIT", &[], ""),
        ];
        assert_eq!(asr_prompt(&words, 12), "Fnordix");
        let wider = asr_prompt(&words, 20);
        assert_eq!(wider, "Fnordix, 青岚计划");
        assert_eq!(wider.chars().count(), 13);
        assert!(!wider.contains("Zorblax"));
        assert!(!wider.contains("VERYLONG"));

        let (groq, kept, offered) = asr_prompt_budget(&words, asr_prompt_limit("groq"));
        assert!(groq.chars().count() <= 896);
        assert_eq!(offered, 4);
        assert_eq!(kept, 4);
        assert_eq!(
            groq,
            "VERYLONGMADEUPTERMTHATSHOULDNOTBESPLIT, Fnordix, 青岚计划, Zorblax"
        );
        for part in groq.split(", ") {
            assert!(words.iter().any(|word| word.canonical == part));
        }

        let huge = "甲".repeat(900);
        let over = vec![word("Zorblax", &[], ""), word(&huge, &[], "")];
        let (skipped, kept, offered) = asr_prompt_budget(&over, asr_prompt_limit("groq"));
        assert_eq!(offered, 2);
        assert_eq!(kept, 1);
        assert_eq!(skipped, "Zorblax");
        assert!(!skipped.contains('甲'));

        let mut many = Vec::new();
        for n in 0..80 {
            many.push(word(&format!("词{n:02}Zorblax"), &[], ""));
        }
        let packed = asr_prompt(&many, asr_prompt_limit("groq"));
        assert!(packed.chars().count() <= 896);
        let parts: Vec<_> = packed.split(", ").collect();
        assert!(parts.len() < 80);
        assert_eq!(parts[0], "词79Zorblax");
        assert!(parts.iter().all(|part| {
            many.iter().any(|word| word.canonical == *part) && !part.is_empty()
        }));

        let block = prompt_block(&words);
        assert!(block.contains("VERYLONGMADEUPTERMTHATSHOULDNOTBESPLIT"));
        assert!(block.contains("青岚计划"));
        assert!(block.contains("Zorblax"));
    }

    #[test]
    fn native_hotwords_keep_whole_terms_and_respect_provider_caps() {
        let long_zh = "甲".repeat(16);
        let long_en = "alpha bravo charlie delta echo foxtrot golf hotel";
        let words = vec![
            word("Zorblax", &[], ""),
            word("青岚计划", &[], ""),
            word(&long_zh, &[], ""),
            word("Fnordix", &[], ""),
            word(long_en, &[], ""),
        ];
        let volc = native_hotwords(&words, 5000, |_| true);
        assert_eq!(volc.limit, 5000);
        assert_eq!(volc.offered, 5);
        assert_eq!(volc.kept, 5);
        assert_eq!(volc.terms[0], long_en);
        assert_eq!(volc.terms[1], "Fnordix");
        assert!(volc.terms.iter().any(|term| term == "青岚计划"));
        assert!(volc.terms.iter().any(|term| term == &long_zh));

        let dash = native_hotwords(&words, dashscope_hotword_limit("qwen-audio-3.1-asr-flash"), dashscope_term_ok);
        assert_eq!(dash.limit, 2000);
        assert_eq!(dash.offered, 5);
        assert_eq!(dash.terms, vec!["Fnordix".to_string(), "青岚计划".to_string(), "Zorblax".to_string()]);
        assert!(!dash.terms.iter().any(|term| term.contains('甲')));
        assert!(!dash.terms.iter().any(|term| term.contains("alpha")));
        assert_eq!(dashscope_hotword_limit("paraformer-v2"), 500);

        let mut many = Vec::new();
        for n in 0..6 {
            many.push(word(&format!("Term{n}"), &[], ""));
        }
        let capped = native_hotwords(&many, 2, |_| true);
        assert_eq!(capped.terms, vec!["Term5".to_string(), "Term4".to_string()]);
        assert_eq!(capped.offered, 6);
        assert_eq!(capped.kept, 2);
    }
}
