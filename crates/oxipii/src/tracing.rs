//! Redaction adapters for tracing subscribers.

use std::{
    fmt,
    io::{self, Write},
    sync::Arc,
};

use serde_json::{Map, Value, json};
use tracing::{
    Event, Metadata, Subscriber,
    field::{Field, Visit},
    span::Record,
};
use tracing_subscriber::{
    field::RecordFields,
    fmt::{
        FmtContext, FormattedFields, MakeWriter,
        format::{FormatEvent, FormatFields, Writer},
    },
    registry::LookupSpan,
};

use crate::{CompiledRedactor, REDACTED};

/// Wraps a writer factory and applies text rules before forwarding an entire line.
///
/// This works with text or preformatted output. Use [RedactingJsonFormat] to redact
/// structured fields by key before formatting.
#[derive(Clone, Debug)]
pub struct RedactingMakeWriter<W> {
    inner: W,
    redactor: Arc<CompiledRedactor>,
}

impl<W> RedactingMakeWriter<W> {
    /// Wraps the underlying writer factory.
    pub fn new(inner: W, redactor: impl Into<Arc<CompiledRedactor>>) -> Self {
        Self {
            inner,
            redactor: redactor.into(),
        }
    }

    fn wrap<T: Write>(&self, writer: T) -> RedactingWriter<T> {
        RedactingWriter {
            writer,
            redactor: Arc::clone(&self.redactor),
            pending: Vec::new(),
            failed: false,
        }
    }
}

impl<'a, W: MakeWriter<'a>> MakeWriter<'a> for RedactingMakeWriter<W> {
    type Writer = RedactingWriter<W::Writer>;

    fn make_writer(&'a self) -> Self::Writer {
        self.wrap(self.inner.make_writer())
    }

    fn make_writer_for(&'a self, metadata: &Metadata<'_>) -> Self::Writer {
        self.wrap(self.inner.make_writer_for(metadata))
    }
}

/// Buffers partial lines before applying text rules.
///
/// Writing a newline, flushing, or dropping the writer ends a record. Invalid UTF-8 is
/// replaced lossily before scrubbing. Call [Write::flush] to observe I/O errors for the
/// last partial record.
pub struct RedactingWriter<W: Write> {
    writer: W,
    redactor: Arc<CompiledRedactor>,
    pending: Vec<u8>,
    failed: bool,
}

impl<W: Write> RedactingWriter<W> {
    fn emit(&mut self, newline: bool) -> io::Result<()> {
        let text = String::from_utf8_lossy(&self.pending);
        let mut cleaned = self.redactor.scrub_text(&text);
        if newline {
            cleaned.push('\n');
        }
        self.pending.clear();
        let result = self.writer.write_all(cleaned.as_bytes());
        self.failed = result.is_err();
        result
    }

    fn check_writer(&self) -> io::Result<()> {
        if self.failed {
            Err(io::Error::other(
                "a previous write to the redacting writer failed",
            ))
        } else {
            Ok(())
        }
    }
}

impl<W: Write> Write for RedactingWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.check_writer()?;
        let newline = bytes.iter().position(|&byte| byte == b'\n');
        let end = newline.unwrap_or(bytes.len());
        self.pending.extend_from_slice(&bytes[..end]);
        if newline.is_some() {
            self.emit(true)?;
            return Ok(end + 1);
        }
        Ok(end)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.check_writer()?;
        if !self.pending.is_empty() {
            self.emit(false)?;
        }
        let result = self.writer.flush();
        self.failed = result.is_err();
        result
    }
}

impl<W: Write> Drop for RedactingWriter<W> {
    fn drop(&mut self) {
        let _ = self.flush();
    }
}

/// Formats one JSON line per event, including fields from its root-to-leaf span scope.
///
/// Install [Self::span_fields] with `fmt_fields` when installing this value with
/// `event_format`. Both formatters scrub values when tracing records them.
///
/// ```rust
/// # use oxipii::PersonalDataContract;
/// # fn subscriber(contract: &PersonalDataContract) -> Result<(), oxipii::Error> {
/// use oxipii::tracing::RedactingJsonFormat;
/// use tracing_subscriber::prelude::*;
///
/// let format = RedactingJsonFormat::new(contract.validate()?.redactor());
/// let subscriber = tracing_subscriber::registry().with(
///     tracing_subscriber::fmt::layer()
///         .fmt_fields(format.span_fields())
///         .event_format(format)
///         .with_writer(std::io::stderr),
/// );
/// tracing::subscriber::with_default(subscriber, || tracing::info!("operation completed"));
/// # Ok(())
/// # }
/// ```
#[derive(Clone, Debug)]
pub struct RedactingJsonFormat {
    redactor: Arc<CompiledRedactor>,
}

impl RedactingJsonFormat {
    /// Creates a JSON formatter using the supplied key and text rules.
    #[must_use]
    pub fn new(redactor: impl Into<Arc<CompiledRedactor>>) -> Self {
        Self {
            redactor: redactor.into(),
        }
    }

    /// Returns the companion field formatter for storing scrubbed span attributes.
    #[must_use]
    pub fn span_fields(&self) -> RedactingSpanFields {
        RedactingSpanFields {
            redactor: Arc::clone(&self.redactor),
        }
    }
}

impl<S> FormatEvent<S, RedactingSpanFields> for RedactingJsonFormat
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, RedactingSpanFields>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let mut visitor = Fields::new(&self.redactor);
        event.record(&mut visitor);
        let message = visitor.values.remove("message").unwrap_or(Value::Null);
        let mut spans = Vec::new();
        if let Some(scope) = ctx.event_scope() {
            for span in scope.from_root() {
                let extensions = span.extensions();
                let fields = match extensions.get::<FormattedFields<RedactingSpanFields>>() {
                    Some(formatted) => {
                        serde_json::from_str::<Value>(&formatted.fields).map_err(|_| fmt::Error)?
                    }
                    None => Value::Object(Map::new()),
                };
                spans.push(json!({
                    "name": self.redactor.scrub_text(span.name()),
                    "fields": fields,
                }));
            }
        }
        let record = json!({
            "level": event.metadata().level().as_str(),
            "target": self.redactor.scrub_text(event.metadata().target()),
            "message": message,
            "fields": visitor.values,
            "spans": spans,
        });
        let line = serde_json::to_string(&record).map_err(|_| fmt::Error)?;
        writeln!(writer, "{line}")
    }
}

impl<'writer> FormatFields<'writer> for RedactingSpanFields {
    fn format_fields<R: RecordFields>(
        &self,
        mut writer: Writer<'writer>,
        source: R,
    ) -> fmt::Result {
        let mut fields = Fields::new(&self.redactor);
        source.record(&mut fields);
        let out = serde_json::to_string(&fields.values).map_err(|_| fmt::Error)?;
        writer.write_str(&out)
    }

    fn add_fields(
        &self,
        current: &'writer mut FormattedFields<Self>,
        source: &Record<'_>,
    ) -> fmt::Result {
        let mut fields = Fields {
            values: serde_json::from_str(&current.fields).map_err(|_| fmt::Error)?,
            redactor: &self.redactor,
        };
        source.record(&mut fields);
        current.fields = serde_json::to_string(&fields.values).map_err(|_| fmt::Error)?;
        Ok(())
    }
}

/// Stores redacted structured attributes on spans for [RedactingJsonFormat].
#[derive(Clone, Debug)]
pub struct RedactingSpanFields {
    redactor: Arc<CompiledRedactor>,
}

struct Fields<'a> {
    values: Map<String, Value>,
    redactor: &'a CompiledRedactor,
}

impl<'a> Fields<'a> {
    fn new(redactor: &'a CompiledRedactor) -> Self {
        Self {
            values: Map::new(),
            redactor,
        }
    }

    fn insert(&mut self, field: &Field, value: impl FnOnce(&CompiledRedactor) -> Value) {
        let value = if self.redactor.is_forbidden_key(field.name()) {
            Value::String(REDACTED.into())
        } else {
            value(self.redactor)
        };
        self.values.insert(field.name().into(), value);
    }
}

impl Visit for Fields<'_> {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.insert(field, |redactor| Value::String(redactor.scrub_text(value)));
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, |_| Value::from(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, |_| Value::from(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, |_| Value::from(value));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, |_| Value::from(value));
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.insert(field, |redactor| {
            Value::String(redactor.scrub_text(&format!("{value:?}")))
        });
    }
}
