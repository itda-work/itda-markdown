//! Go `filepath.Match`(유닉스). 틀린 꼴이면 맞지 않은 것으로 본다 — chroma 의 꼴은 모두 옳다.

/// `name` 전체가 `pattern` 에 맞는가.
pub(crate) fn matches(pattern: &str, name: &str) -> bool {
    let (mut pattern, mut name) = (pattern, name);
    'pattern: while !pattern.is_empty() {
        let (star, chunk, rest) = scan_chunk(pattern);
        pattern = rest;
        if star && chunk.is_empty() {
            return !name.contains('/');
        }
        if let Some(t) = match_chunk(chunk, name)
            && (t.is_empty() || !pattern.is_empty())
        {
            name = t;
            continue;
        }
        if star {
            for (i, c) in name.char_indices() {
                if c == '/' {
                    break;
                }
                // Go 판은 바이트마다 건너뛰지만, 글자 가운데에서 시작해 맞는 꼴은 chroma 에 없다
                if let Some(t) = match_chunk(chunk, &name[i + c.len_utf8()..]) {
                    if pattern.is_empty() && !t.is_empty() {
                        continue;
                    }
                    name = t;
                    continue 'pattern;
                }
            }
        }
        return false;
    }
    name.is_empty()
}

fn scan_chunk(pattern: &str) -> (bool, &str, &str) {
    let trimmed = pattern.trim_start_matches('*');
    let star = trimmed.len() < pattern.len();
    let bytes = trimmed.as_bytes();
    let mut in_range = false;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            b'[' => in_range = true,
            b']' => in_range = false,
            b'*' if !in_range => return (star, &trimmed[..i], &trimmed[i..]),
            _ => {}
        }
        i += 1;
    }
    (star, trimmed, "")
}

fn match_chunk<'a>(chunk: &str, s: &'a str) -> Option<&'a str> {
    let mut chunk = chunk.chars();
    let mut s = s.chars();
    while let Some(c) = chunk.next() {
        match c {
            '[' => {
                let r = s.next()?;
                let mut rest = chunk.as_str();
                let negated = rest.starts_with('^');
                if negated {
                    rest = &rest[1..];
                }
                let mut found = false;
                let mut count = 0;
                loop {
                    if rest.starts_with(']') && count > 0 {
                        rest = &rest[1..];
                        break;
                    }
                    let (lo, tail) = range_char(rest)?;
                    let (mut hi, mut tail) = (lo, tail);
                    if let Some(after) = tail.strip_prefix('-') {
                        (hi, tail) = range_char(after)?;
                    }
                    found |= lo <= r && r <= hi;
                    count += 1;
                    rest = tail;
                }
                if found == negated {
                    return None;
                }
                chunk = rest.chars();
            }
            '?' => {
                if s.next()? == '/' {
                    return None;
                }
            }
            '\\' => {
                if s.next()? != chunk.next()? {
                    return None;
                }
            }
            c => {
                if s.next()? != c {
                    return None;
                }
            }
        }
    }
    Some(s.as_str())
}

fn range_char(s: &str) -> Option<(char, &str)> {
    let mut chars = s.chars();
    let c = match chars.next()? {
        '-' | ']' => return None,
        '\\' => chars.next()?,
        c => c,
    };
    (!chars.as_str().is_empty()).then_some((c, chars.as_str()))
}
