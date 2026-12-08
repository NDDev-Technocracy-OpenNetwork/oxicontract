//! Integration tests for structured and text tracing output.

#![cfg(feature = "tracing")]

use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use oxipii::{
    CompiledRedactor, PersonalDataContract, REDACTED,
    tracing::{RedactingJsonFormat, RedactingMakeWriter},
};
use serde_json::{Value, json};
use tracing_subscriber::{fmt::MakeWriter, prelude::*};

#[derive(Clone, Default)]
struct Output(Arc<Mutex<Vec<u8>>>);

impl Output {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl MakeWriter<'_> for Output {
    type Writer = Self;

    fn make_writer(&self) -> Self::Writer {
        self.clone()
    }
}

fn redactor() -> CompiledRedactor {
    let contract =
        PersonalDataContract::from_toml(include_str!("fixtures/personal-data.toml")).unwrap();
    CompiledRedactor::from_contract(&contract).unwrap()
}

#[test]
fn writer_buffers_chunks_flushes_and_redacts_through_a_real_subscriber() {
    let output = Output::default();
    let factory = RedactingMakeWriter::new(output.clone(), redactor());
    {
        let mut writer = factory.make_writer();
        writer.write_all(b"reader@exam").unwrap();
        assert!(output.text().is_empty());
        writer.write_all(b"ple.org\n").unwrap();
        writer.write_all(b"Bearer de").unwrap();
        writer.write_all(b"mo").unwrap();
        writer.flush().unwrap();
        writer.write_all(b"\n+12025550").unwrap();
        writer.write_all(b"123").unwrap();
    }
    assert_eq!(output.text(), "<email>\nBearer <redacted>\n<phone>");

    let output = Output::default();
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .without_time()
            .with_ansi(false)
            .with_writer(RedactingMakeWriter::new(output.clone(), redactor())),
    );
    tracing::subscriber::with_default(subscriber, || {
        tracing::info!("reader@example.org called +12025550123 with eyJdemo.aWQ.signature");
    });
    let text = output.text();
    assert!(
        text.contains("<email> called <phone> with <jwt>"),
        "{text:?}"
    );
}

#[test]
fn formatter_redacts_event_fields_and_explicit_parent_span_attributes() {
    let output = Output::default();
    let format = RedactingJsonFormat::new(redactor());
    let subscriber = tracing_subscriber::registry().with(
        tracing_subscriber::fmt::layer()
            .fmt_fields(format.span_fields())
            .event_format(format)
            .with_writer(output.clone()),
    );
    tracing::subscriber::with_default(subscriber, || {
        let parent = tracing::info_span!(
            "request",
            request_id = "req-123",
            user = 123,
            contact = tracing::field::Empty,
            readerEmail = "span@example.org"
        );
        parent.record("contact", "+12025550123");
        let child =
            tracing::info_span!(parent: &parent, "export", cursor = "next", access_token = 29);
        tracing::info!(
            parent: &child,
            readerEmail = "reader@example.org",
            organization_id = 42,
            access_token = "unused",
            user = true,
            isbn = "ISBN 978-0-306-40615-7",
            note = "eyJdemo.aWQ.signature",
            "Bearer demo-value reader@example.org +12025550123",
        );
    });

    let text = output.text();
    assert_eq!(text.lines().count(), 1);
    let event: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(event["level"], "INFO");
    assert_eq!(event["message"], "Bearer <redacted> <email> <phone>");
    assert_eq!(
        event["fields"],
        json!({
            "readerEmail": REDACTED, "organization_id": 42, "access_token": REDACTED,
            "user": REDACTED, "isbn": "ISBN 978-0-306-40615-7", "note": "<jwt>"
        })
    );
    assert_eq!(
        event["spans"],
        json!([
            {"name": "request", "fields": {
                "request_id": "req-123", "user": REDACTED, "readerEmail": REDACTED, "contact": "<phone>"
            }},
            {"name": "export", "fields": {"cursor": "next", "access_token": REDACTED}}
        ])
    );
}
