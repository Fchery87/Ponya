//! Ticket 03: redaction, frame bounds and malformed-input isolation.

use ponya_core::sanitize::{
    sanitize_event, sanitize_summary, sanitize_text, sanitize_tool_name, StreamSanitizer,
    MAX_EVENT_BYTES, MAX_FRAME_BYTES, MAX_SUMMARY_BYTES,
};

#[test]
fn redacts_headers_assignments_provider_tokens_and_private_keys() {
    let raw = "Authorization: Bearer eyJhbGciOiJIUzI1NiJ9.abcdefghijklmnop\n\
               api_key=\"sk-live-1234567890abcdef\" password: hunter2 token=ghp_1234567890abcdef\n\
               -----BEGIN OPENSSH PRIVATE KEY-----\n\
               b3BlbnNzaC1rZXktdjEAAAAABG5vbmU\n\
               -----END OPENSSH PRIVATE KEY-----\n\
               healthy line after";
    let sanitized = sanitize_event(raw);
    assert!(!sanitized.text.contains("eyJhbGciOiJIUzI1NiJ9"));
    assert!(!sanitized.text.contains("sk-live-1234567890abcdef"));
    assert!(!sanitized.text.contains("hunter2"));
    assert!(!sanitized.text.contains("ghp_1234567890abcdef"));
    assert!(!sanitized.text.contains("b3BlbnNzaC1rZXktdjE"));
    assert!(sanitized.text.contains("[REDACTED]"));
    assert!(sanitized.text.contains("REDACTED PRIVATE KEY"));
    assert!(sanitized.text.contains("healthy line after"));
    assert!(!sanitized.truncated);
}

#[test]
fn redacts_tools_titles_and_prompts_with_the_same_boundary() {
    let raw = "Read src/lib.rs with token=secret-value-123456 and ghp_abcdefghijklmnopqrstuvwxyz";
    for sanitized in [
        sanitize_event(raw),
        sanitize_summary(raw),
        sanitize_tool_name(raw),
    ] {
        assert!(!sanitized.text.contains("secret-value-123456"));
        assert!(!sanitized.text.contains("ghp_abcdefghijklmnopqrstuvwxyz"));
        assert!(sanitized.text.contains("[REDACTED]"));
    }
    let quoted = sanitize_summary(r#"{"password":{"value":"hunter2"}}"#);
    assert!(quoted.text.contains("[REDACTED]"));
    assert!(!quoted.text.contains("hunter2"));
    let custom = sanitize_text("access_token=abc123&next=value", 1024);
    assert!(custom.text.contains("access_token=[REDACTED]"));
    assert_eq!(custom.text.split("[REDACTED]").count(), 2);
}

#[test]
fn stream_buffers_split_utf8_and_split_credentials_then_continues_healthy_output() {
    let mut stream = StreamSanitizer::new();
    assert!(stream
        .push(b"Authorization: Bearer ghp_1234567890")
        .is_empty());
    let lines = stream.push(b"abcdef\ncaf\xc3");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "Authorization: [REDACTED]");
    assert!(!lines[0].malformed);
    let lines = stream.push(b"\xa9 and more\nnext healthy\n");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "café and more");
    assert_eq!(lines[1].text, "next healthy");
    assert!(lines.iter().all(|line| !line.malformed && !line.truncated));
}

#[test]
fn stream_redacts_private_keys_across_lines_without_stalling_other_output() {
    let mut stream = StreamSanitizer::new();
    let lines = stream.push(b"before\n-----BEGIN RSA PRIVATE KEY-----\nbody secret\n");
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].text, "before");
    assert_eq!(lines[1].text, "[REDACTED PRIVATE KEY]");
    let lines = stream.push(b"more private material\n-----END RSA PRIVATE KEY-----\nafter\n");
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].text, "after");
    assert!(lines
        .iter()
        .all(|line| !line.text.contains("private material")));
}

#[test]
fn rejects_binary_frames_and_bounds_oversized_input_without_raw_content() {
    let mut stream = StreamSanitizer::new();
    let lines = stream.push(b"ok\xff\xfe\nhealthy\n");
    assert_eq!(lines.len(), 2);
    assert!(lines[0].malformed);
    assert!(lines[0].text.contains("invalid UTF-8"));
    assert!(!lines[1].malformed);
    assert_eq!(lines[1].text, "healthy");

    let mut oversized = StreamSanitizer::new();
    let mut chunk = vec![b'x'; MAX_FRAME_BYTES + 128];
    chunk.push(b'\n');
    let lines = oversized.push(&chunk);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].malformed && lines[0].truncated);
    assert!(lines[0].text.contains("frame exceeded 1 MiB"));
    assert!(lines[0].text.len() < 128);
    assert!(oversized.push(b"later healthy\n")[0].text == "later healthy");
}

#[test]
fn event_and_summary_limits_hold_for_multibyte_text_and_report_truncation() {
    let event = sanitize_event(&"é".repeat(MAX_EVENT_BYTES));
    assert!(event.truncated);
    assert!(event.text.len() <= MAX_EVENT_BYTES);
    assert!(event.text.ends_with("[truncated]"));

    let summary = sanitize_summary(&"z".repeat(MAX_SUMMARY_BYTES + 1));
    assert!(summary.truncated);
    assert!(summary.text.len() <= MAX_SUMMARY_BYTES);
    assert!(summary.text.ends_with("[truncated]"));

    let exact = sanitize_event(&"a".repeat(MAX_EVENT_BYTES));
    assert!(!exact.truncated);
    assert_eq!(exact.text.len(), MAX_EVENT_BYTES);
    let over_event = sanitize_event(&"a".repeat(MAX_EVENT_BYTES + 1));
    assert!(over_event.truncated);
    assert!(over_event.text.len() <= MAX_EVENT_BYTES);
    let exact_summary = sanitize_summary(&"b".repeat(MAX_SUMMARY_BYTES));
    assert!(!exact_summary.truncated);
    assert_eq!(exact_summary.text.len(), MAX_SUMMARY_BYTES);
    let mut frame = StreamSanitizer::new();
    let under = frame.push(&[vec![b'x'; MAX_FRAME_BYTES - 1], vec![b'\n']].concat());
    assert!(
        !under[0].malformed,
        "a frame just under 1 MiB is still parseable"
    );
    assert!(
        under[0].truncated,
        "the event bound still applies inside a valid frame"
    );
    let over = frame.push(&[vec![b'x'; MAX_FRAME_BYTES + 1], vec![b'\n']].concat());
    assert!(over[0].malformed && over[0].truncated);
    for limit in [0, 1, 7, 14, 15] {
        let tiny = sanitize_text("abcdefg", limit);
        assert!(
            tiny.text.len() <= limit,
            "limit {limit} produced {:?} ({} bytes)",
            tiny.text,
            tiny.text.len()
        );
    }
}

#[test]
fn stream_sanitizer_finish_flushes_a_final_line_and_stays_per_instance() {
    let mut first = StreamSanitizer::new();
    let mut second = StreamSanitizer::new();
    let _ = first.push(&vec![b'a'; MAX_FRAME_BYTES + 1]);
    let lines = second.push(b"healthy first\n");
    assert_eq!(lines[0].text, "healthy first");
    let mut partial = StreamSanitizer::new();
    assert!(partial.push(b"password=secret").is_empty());
    let flushed = partial.finish();
    assert_eq!(flushed.len(), 1);
    assert_eq!(flushed[0].text, "password=[REDACTED]");
    assert!(partial.finish().is_empty());
}
