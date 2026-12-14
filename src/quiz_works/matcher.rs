use std::borrow::Cow;

use crate::quiz_works::types::ParenSpan;

const HALF_KANA_TABLE: [char; 56] = [
    'ヲ', 'ァ', 'ィ', 'ゥ', 'ェ', 'ォ', 'ャ', 'ュ', 'ョ', 'ッ', 'ー', 'ア', 'イ', 'ウ', 'エ', 'オ',
    'カ', 'キ', 'ク', 'ケ', 'コ', 'サ', 'シ', 'ス', 'セ', 'ソ', 'タ', 'チ', 'ツ', 'テ', 'ト', 'ナ',
    'ニ', 'ヌ', 'ネ', 'ノ', 'ハ', 'ヒ', 'フ', 'ヘ', 'ホ', 'マ', 'ミ', 'ム', 'メ', 'モ', 'ヤ', 'ユ',
    'ヨ', 'ラ', 'リ', 'ル', 'レ', 'ロ', 'ワ', 'ン',
];

pub fn is_correct(input: &str, expected: &str) -> bool {
    let normalized_input = normalize_str(input);
    if normalized_input.is_empty() {
        return false;
    }

    extract_answer_candidates(expected)
        .iter()
        .any(|candidate| candidate == normalized_input.as_ref())
}

pub fn normalize_str<'a>(input: &'a str) -> Cow<'a, str> {
    if input.is_empty() {
        return Cow::Borrowed(input);
    }

    let mut out = String::with_capacity(input.len());

    for raw in input.trim().chars() {
        match raw {
            '\u{FF9E}' | '\u{3099}' => {
                if let Some(prev) = out.pop() {
                    out.push(apply_dakuten(prev).unwrap_or(prev));
                }
                continue;
            }
            '\u{FF9F}' | '\u{309A}' => {
                if let Some(prev) = out.pop() {
                    out.push(apply_handakuten(prev).unwrap_or(prev));
                }
                continue;
            }
            _ => {}
        }

        if let Some(roman) = roman_numeral_to_ascii(raw) {
            out.push_str(roman);
            continue;
        }

        let normalized = normalize_char(raw);
        if !normalized.is_alphanumeric() {
            continue;
        }

        for lower in normalized.to_lowercase() {
            out.push(lower);
        }
    }

    Cow::Owned(out)
}

fn normalize_char(c: char) -> char {
    let c = match c {
        '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
        '\u{3000}' => ' ',
        '\u{FF66}'..='\u{FF9D}' => halfwidth_kana_to_fullwidth(c),
        _ => c,
    };

    match c {
        '\u{30A1}'..='\u{30F6}' => char::from_u32(c as u32 - 0x60).unwrap_or(c),
        _ => c,
    }
}

fn halfwidth_kana_to_fullwidth(c: char) -> char {
    HALF_KANA_TABLE[(c as usize) - 0xFF66]
}

fn apply_dakuten(c: char) -> Option<char> {
    match c {
        'う' => Some('ゔ'),
        'か' | 'き' | 'く' | 'け' | 'こ' | 'さ' | 'し' | 'す' | 'せ' | 'そ' | 'た' | 'ち'
        | 'つ' | 'て' | 'と' | 'は' | 'ひ' | 'ふ' | 'へ' | 'ほ' => {
            char::from_u32(c as u32 + 1)
        }
        _ => None,
    }
}

fn apply_handakuten(c: char) -> Option<char> {
    match c {
        'は' | 'ひ' | 'ふ' | 'へ' | 'ほ' => char::from_u32(c as u32 + 2),
        _ => None,
    }
}

fn roman_numeral_to_ascii(c: char) -> Option<&'static str> {
    match c {
        'Ⅰ' | 'ⅰ' => Some("i"),
        'Ⅱ' | 'ⅱ' => Some("ii"),
        'Ⅲ' | 'ⅲ' => Some("iii"),
        'Ⅳ' | 'ⅳ' => Some("iv"),
        'Ⅴ' | 'ⅴ' => Some("v"),
        'Ⅵ' | 'ⅵ' => Some("vi"),
        'Ⅶ' | 'ⅶ' => Some("vii"),
        'Ⅷ' | 'ⅷ' => Some("viii"),
        'Ⅸ' | 'ⅸ' => Some("ix"),
        'Ⅹ' | 'ⅹ' => Some("x"),
        'Ⅺ' | 'ⅺ' => Some("xi"),
        'Ⅻ' | 'ⅻ' => Some("xii"),
        _ => None,
    }
}

fn extract_answer_candidates(expected: &str) -> Vec<String> {
    let mut candidates = Vec::new();

    for seg in split_top_level_slashes(expected) {
        push_normalized_candidate(&mut candidates, seg);

        let spans = find_removable_parens(seg);
        if spans.is_empty() {
            continue;
        }

        let mut outside = String::with_capacity(seg.len());
        let mut cursor = 0;
        for span in &spans {
            outside.push_str(&seg[cursor..span.start]);
            cursor = span.end;
        }
        outside.push_str(&seg[cursor..]);
        push_normalized_candidate(&mut candidates, &outside);

        let mut kana_inners = Vec::new();
        let mut ascii_inners = Vec::new();

        for span in &spans {
            let inner = span.inner.trim();
            if inner.is_empty() {
                continue;
            }

            if is_kana_reading(inner) {
                kana_inners.push(inner);
            } else if is_ascii_alias(inner) {
                ascii_inners.push(inner);
            } else if spans.len() == 1 {
                for part in split_top_level_slashes(inner) {
                    let part = part.trim();
                    if is_kana_reading(part) {
                        for reading in part.split(['、', ',']) {
                            push_normalized_candidate(&mut candidates, reading);
                        }
                    } else if is_ascii_alias(part) {
                        push_normalized_candidate(&mut candidates, part);
                    }
                }
            }
        }

        match kana_inners.as_slice() {
            [] => {}
            [single] => {
                for part in split_top_level_slashes(single) {
                    for reading in part.split(['、', ',']) {
                        push_normalized_candidate(&mut candidates, reading);
                    }
                }
            }
            many => {
                let joined: String = many.iter().copied().collect();
                push_normalized_candidate(&mut candidates, &joined);
            }
        }

        if let [single] = ascii_inners.as_slice() {
            for part in split_top_level_slashes(single) {
                push_normalized_candidate(&mut candidates, part);
            }
        }
    }

    candidates
}

fn push_normalized_candidate(candidates: &mut Vec<String>, text: &str) {
    let normalized = normalize_str(text);
    if !normalized.is_empty() && !candidates.iter().any(|c| c == normalized.as_ref()) {
        candidates.push(normalized.into_owned());
    }
}

fn split_top_level_slashes(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut start = 0usize;
    let mut prev: Option<char> = None;

    let mut iter = s.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        match ch {
            '(' | '（' => depth += 1,
            ')' | '）' => depth = depth.saturating_sub(1),
            '/' | '／' if depth == 0 => {
                let next = iter.peek().map(|&(_, c)| c);
                let is_numeric_slash = prev.is_some_and(is_ascii_or_fullwidth_digit)
                    && next.is_some_and(is_ascii_or_fullwidth_digit);
                if !is_numeric_slash {
                    parts.push(&s[start..idx]);
                    start = idx + ch.len_utf8();
                }
            }
            _ => {}
        }
        prev = Some(ch);
    }

    parts.push(&s[start..]);
    parts
}

fn find_removable_parens(seg: &str) -> Vec<ParenSpan<'_>> {
    let mut spans = Vec::new();
    let mut depth = 0usize;
    let mut open_byte = 0usize;
    let mut open_char = '(';
    let mut inner_start = 0usize;
    let mut prev_before_open: Option<char> = None;
    let mut prev: Option<char> = None;

    let mut iter = seg.char_indices().peekable();
    while let Some((idx, ch)) = iter.next() {
        match ch {
            '(' | '（' => {
                if depth == 0 {
                    open_byte = idx;
                    open_char = ch;
                    inner_start = idx + ch.len_utf8();
                    prev_before_open = prev;
                }
                depth += 1;
            }
            ')' | '）' if depth > 0 => {
                depth -= 1;
                if depth == 0 {
                    let inner = &seg[inner_start..idx];
                    let end = idx + ch.len_utf8();
                    let next_after_close = iter.peek().map(|&(_, c)| c);

                    let embedded_ascii_expr = open_char == '('
                        && (next_after_close.is_some_and(|c| c.is_ascii_alphanumeric())
                            || (prev_before_open.is_some_and(|c| c.is_ascii_alphanumeric())
                                && is_ascii_alias(inner)));

                    if !embedded_ascii_expr {
                        spans.push(ParenSpan {
                            start: open_byte,
                            end,
                            inner,
                        });
                    }
                }
            }
            _ => {}
        }
        prev = Some(ch);
    }

    spans
}

fn is_ascii_or_fullwidth_digit(c: char) -> bool {
    c.is_ascii_digit() || ('０'..='９').contains(&c)
}

fn is_kana_reading(s: &str) -> bool {
    let mut has_kana = false;
    for c in s.chars() {
        let is_kana = matches!(
            c,
            '\u{3041}'..='\u{3096}'
                | '\u{3099}'..='\u{309E}'
                | '\u{30A1}'..='\u{30FA}'
                | '\u{30FC}'..='\u{30FE}'
                | '\u{FF66}'..='\u{FF9F}'
        );
        if is_kana {
            has_kana = true;
            continue;
        }
        if c.is_whitespace() || matches!(c, '・' | '･' | '、' | ',' | '/' | '／' | 'ー' | 'ｰ')
        {
            continue;
        }
        return false;
    }
    has_kana
}

fn is_ascii_alias(s: &str) -> bool {
    let mut has_alnum = false;
    for c in s.chars() {
        let c = match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            _ => c,
        };
        if c.is_ascii_alphanumeric() {
            has_alnum = true;
            continue;
        }
        if c.is_ascii_whitespace() || matches!(c, '-' | '.' | '\'' | '&' | '/' | '／') {
            continue;
        }
        return false;
    }
    has_alnum
}
