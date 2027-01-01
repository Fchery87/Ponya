//! Bounded, streaming sanitization for untrusted provider output.
//! Redaction happens before content reaches events, summaries or diagnostics.

pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
pub const MAX_EVENT_BYTES: usize = 16 * 1024;
pub const MAX_SUMMARY_BYTES: usize = 4 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sanitized {
    pub text: String,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedLine {
    pub text: String,
    pub truncated: bool,
    pub malformed: bool,
}

impl SanitizedLine {
    fn diagnostic(text: &str, truncated: bool, malformed: bool) -> Self {
        Self {
            text: text.to_owned(),
            truncated,
            malformed,
        }
    }
}

/// Sanitize a prompt, event or diagnostic with the 16 KiB event bound.
pub fn sanitize_event(input: &str) -> Sanitized {
    sanitize_text(input, MAX_EVENT_BYTES)
}

/// Sanitize a summary or title with the 4 KiB summary bound.
pub fn sanitize_summary(input: &str) -> Sanitized {
    sanitize_text(input, MAX_SUMMARY_BYTES)
}

/// Sanitize and bound one text field. Secrets are removed before truncation.
pub fn sanitize_text(input: &str, limit: usize) -> Sanitized {
    let cleaned: String = input
        .chars()
        .map(|c| match c {
            '\n' | '\t' | '\r' => c,
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let redacted = redact_private_key_blocks(&cleaned);
    let redacted = if redacted.contains('\n') {
        redacted
            .split_inclusive('\n')
            .map(|line| {
                let (body, newline) = match line.strip_suffix('\n') {
                    Some(body) => (body, "\n"),
                    None => (line, ""),
                };
                format!("{}{}", redact_line(body), newline)
            })
            .collect::<String>()
    } else {
        redact_line(&redacted)
    };
    truncate_utf8(&redacted, limit)
}

pub fn sanitize_tool_name(input: &str) -> Sanitized {
    sanitize_text(input, 128)
}

fn truncate_utf8(input: &str, limit: usize) -> Sanitized {
    if input.len() <= limit {
        return Sanitized {
            text: input.to_owned(),
            truncated: false,
        };
    }
    const SUFFIX: &str = "\n[truncated]";
    let suffix = if limit >= SUFFIX.len() { SUFFIX } else { "" };
    let keep = limit.saturating_sub(suffix.len());
    let mut end = keep.min(input.len());
    while !input.is_char_boundary(end) {
        end -= 1;
    }
    let mut text = String::with_capacity(limit);
    text.push_str(&input[..end]);
    text.push_str(suffix);
    Sanitized {
        text,
        truncated: true,
    }
}

fn redact_private_key_blocks(input: &str) -> String {
    let mut remaining = input;
    let mut output = String::new();
    while let Some(begin) = remaining.find("-----BEGIN") {
        let after_begin = &remaining[begin..];
        let header_end = after_begin.find("-----").and_then(|first| {
            after_begin[first + 5..]
                .find("-----")
                .map(|second| first + 5 + second + 5)
        });
        let Some(header_end) = header_end else { break };
        let header = &after_begin[..header_end];
        if !header.contains("PRIVATE KEY") {
            output.push_str(&remaining[..begin + header_end]);
            remaining = &remaining[begin + header_end..];
            continue;
        }
        output.push_str(&remaining[..begin]);
        output.push_str("[REDACTED PRIVATE KEY]");
        let after_header = &after_begin[header_end..];
        if let Some(end_marker) = after_header.find("-----END ") {
            let end_tail = &after_header[end_marker..];
            if let Some(end) = end_tail.find("-----").and_then(|first| {
                end_tail[first + 5..]
                    .find("-----")
                    .map(|second| first + 5 + second + 5)
            }) {
                remaining = &after_header[end_marker + end..];
                continue;
            }
        }
        // An unterminated private key block is redacted through the end.
        remaining = "";
    }
    output.push_str(remaining);
    output
}

fn redact_line(line: &str) -> String {
    let lower = line.to_ascii_lowercase();
    if let Some(auth) = lower.find("authorization") {
        let after = &line[auth + "authorization".len()..];
        if let Some(colon) = after.find(':') {
            let prefix_end = auth + "authorization".len() + colon + 1;
            return format!("{} [REDACTED]", &line[..prefix_end]);
        }
    }
    let mut output = String::with_capacity(line.len());
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let lower_rest = &lower[i..];
        if lower_rest.starts_with("bearer ") {
            output.push_str(&line[i..i + "bearer ".len()]);
            let mut value_start = i + "bearer ".len();
            while value_start < line.len() && line.as_bytes()[value_start].is_ascii_whitespace() {
                output.push(' ');
                value_start += 1;
            }
            let value_end = token_end(line, value_start, false);
            output.push_str("[REDACTED]");
            i = value_end;
            continue;
        }
        if let Some(value_offset) = sensitive_assignment(rest, lower_rest) {
            output.push_str(&line[i..i + value_offset]);
            let mut cursor = i + value_offset;
            let quote = line
                .as_bytes()
                .get(cursor)
                .copied()
                .filter(|b| *b == b'"' || *b == b'\'');
            if let Some(q) = quote {
                output.push(q as char);
                cursor += 1;
            }
            let end = if matches!(line.as_bytes().get(cursor), Some(b'{' | b'[')) {
                line.len()
            } else {
                token_end(line, cursor, true)
            };
            output.push_str("[REDACTED]");
            if let Some(q) = quote {
                if line.as_bytes().get(end) == Some(&q) {
                    output.push(q as char);
                    i = end + 1;
                    continue;
                }
            }
            i = end;
            continue;
        }
        if let Some(token_len) = provider_token(rest) {
            output.push_str("[REDACTED]");
            i += token_len;
            continue;
        }
        let ch = rest.chars().next().unwrap_or('\0');
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

/// Returns the byte offset where the secret value begins within `rest`.
fn sensitive_assignment(rest: &str, lower: &str) -> Option<usize> {
    const KEYS: [&str; 12] = [
        "api_key",
        "apikey",
        "api-key",
        "access_token",
        "refresh_token",
        "client_secret",
        "password",
        "passwd",
        "token",
        "authorization",
        "secret",
        "private_key",
    ];
    let lower_bytes = lower.as_bytes();
    let mut offset = 0;
    if matches!(lower_bytes.first(), Some(b'"' | b'\'')) {
        offset = 1;
    }
    let tail = &lower[offset..];
    let key = KEYS.iter().find(|key| tail.starts_with(*key))?;
    let mut end = offset + key.len();
    if lower_bytes
        .get(end)
        .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
    {
        return None;
    }
    if let Some(first) = lower_bytes.first().filter(|b| matches!(b, b'"' | b'\'')) {
        if lower_bytes.get(end) != Some(first) {
            return None;
        }
        end += 1;
    }
    let bytes = rest.as_bytes();
    let mut cursor = end;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    if !matches!(bytes.get(cursor), Some(b':' | b'=')) {
        return None;
    }
    cursor += 1;
    while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
        cursor += 1;
    }
    Some(cursor)
}

fn token_end(line: &str, start: usize, structured: bool) -> usize {
    let bytes = line.as_bytes();
    let mut cursor = start;
    let mut quote: Option<u8> = None;
    while cursor < bytes.len() {
        let b = bytes[cursor];
        if let Some(q) = quote {
            if b == q {
                return cursor;
            }
        } else if b == b'"' || b == b'\'' {
            quote = Some(b);
        } else if b.is_ascii_whitespace() || matches!(b, b',' | b';' | b'}' | b']') {
            return cursor;
        } else if !structured && matches!(b, b'<' | b'>') {
            return cursor;
        }
        cursor += 1;
    }
    cursor
}

fn provider_token(rest: &str) -> Option<usize> {
    const PREFIXES: [&str; 13] = [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "github_pat_",
        "sk_live_",
        "sk_test_",
        "sk-",
        "AKIA",
        "AIza",
        "xoxb-",
        "xoxp-",
        "glpat-",
    ];
    let bytes = rest.as_bytes();
    let matched = PREFIXES
        .iter()
        .find(|prefix| rest.starts_with(**prefix))
        .map(|p| p.len())
        .or_else(|| {
            if rest.starts_with("eyJ") && rest.len() >= 20 && rest.contains('.') {
                Some(0)
            } else {
                None
            }
        })?;
    let mut end = matched;
    while end < bytes.len()
        && (bytes[end].is_ascii_alphanumeric()
            || matches!(bytes[end], b'_' | b'-' | b'.' | b'/' | b'+' | b'='))
    {
        end += 1;
    }
    if end.saturating_sub(matched) >= 10 && end > 12 {
        Some(end)
    } else {
        None
    }
}

/// Newline-framed decoder for adapter input. It buffers split UTF-8 and split
/// credentials, bounds each frame to 1 MiB, and never emits raw malformed bytes.
#[derive(Debug, Default)]
pub struct StreamSanitizer {
    buffer: Vec<u8>,
    overflow: bool,
    in_private_key: bool,
}

impl StreamSanitizer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<SanitizedLine> {
        self.buffer.extend_from_slice(chunk);
        let mut lines = Vec::new();
        loop {
            if let Some(pos) = self.buffer.iter().position(|b| *b == b'\n') {
                let mut line = self.buffer.drain(..=pos).collect::<Vec<_>>();
                if line.last() == Some(&b'\n') {
                    line.pop();
                }
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                if self.overflow || line.len() > MAX_FRAME_BYTES {
                    self.overflow = false;
                    self.in_private_key = false;
                    lines.push(SanitizedLine::diagnostic(
                        "[unparsed: frame exceeded 1 MiB]",
                        true,
                        true,
                    ));
                    continue;
                }
                if let Some(decoded) = self.process_line(&line) {
                    lines.push(decoded);
                }
            } else {
                if self.buffer.len() > MAX_FRAME_BYTES {
                    self.overflow = true;
                    self.buffer.clear();
                    self.in_private_key = false;
                }
                break;
            }
        }
        lines
    }

    pub fn finish(&mut self) -> Vec<SanitizedLine> {
        let mut lines = Vec::new();
        if self.overflow {
            self.overflow = false;
            self.buffer.clear();
            lines.push(SanitizedLine::diagnostic(
                "[unparsed: frame exceeded 1 MiB]",
                true,
                true,
            ));
            return lines;
        }
        if !self.buffer.is_empty() {
            let line = std::mem::take(&mut self.buffer);
            if let Some(decoded) = self.process_line(&line) {
                lines.push(decoded);
            }
        }
        lines
    }

    fn process_line(&mut self, bytes: &[u8]) -> Option<SanitizedLine> {
        let Ok(line) = std::str::from_utf8(bytes) else {
            return Some(SanitizedLine::diagnostic(
                "[unparsed: invalid UTF-8]",
                false,
                true,
            ));
        };
        let begin = line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----");
        if self.in_private_key {
            if line.contains("-----END ") && line.contains("PRIVATE KEY-----") {
                self.in_private_key = false;
            }
            return None;
        }
        if begin {
            self.in_private_key =
                !(line.contains("-----END ") && line.contains("PRIVATE KEY-----"));
            return Some(SanitizedLine::diagnostic(
                "[REDACTED PRIVATE KEY]",
                false,
                false,
            ));
        }
        let sanitized = sanitize_event(line);
        Some(SanitizedLine {
            text: sanitized.text,
            truncated: sanitized.truncated,
            malformed: false,
        })
    }
}
