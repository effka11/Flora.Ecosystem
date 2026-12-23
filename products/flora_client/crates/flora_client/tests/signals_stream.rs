//! End-to-end tests of the transport core over a deterministic, in-memory driver.
//!
//! Every side effect is a fake implementation of the injected port; time comes from a stepping
//! [`Clock`], randomness from a fixed [`Rng`], and the transport from a scripted list of steps.
//! [`block_on`] is a hand-written executor (no async runtime) that reads `std::task::Wake` to
//! park; because every fake future completes on its first poll it never actually parks, so the
//! run is fully deterministic.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};

use flora_client::{
    AttemptOutcome, Backoff, Clock, DisconnectReason, Rng, SignalSink, SignalsRequest,
    SignalsStream, SseEvent, SseEventSink, Telemetry, TelemetryEvent, Transport, TransportError,
    TransportFailureClass, TransportStream,
};

// ---------------------------------------------------------------------------
// Deterministic executor
// ---------------------------------------------------------------------------

struct ThreadWaker(Thread);

impl Wake for ThreadWaker {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.unpark();
    }
}

fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let waker = Waker::from(Arc::new(ThreadWaker(thread::current())));
    let mut context = Context::from_waker(&waker);
    loop {
        match future.as_mut().poll(&mut context) {
            Poll::Ready(value) => return value,
            Poll::Pending => thread::park(),
        }
    }
}

// ---------------------------------------------------------------------------
// Port fakes
// ---------------------------------------------------------------------------

enum Step {
    Fail(TransportError),
    Stream(Vec<Result<Vec<u8>, TransportError>>),
}

struct ScriptedTransport {
    steps: VecDeque<Step>,
    opened: Rc<RefCell<Vec<SignalsRequest>>>,
}

fn scripted(steps: Vec<Step>) -> (ScriptedTransport, Rc<RefCell<Vec<SignalsRequest>>>) {
    let opened = Rc::new(RefCell::new(Vec::new()));
    let transport = ScriptedTransport {
        steps: steps.into(),
        opened: Rc::clone(&opened),
    };
    (transport, opened)
}

impl Transport for ScriptedTransport {
    type Stream = FakeStream;

    async fn open(&mut self, request: &SignalsRequest) -> Result<Self::Stream, TransportError> {
        self.opened.borrow_mut().push(*request);
        match self.steps.pop_front() {
            Some(Step::Fail(error)) => Err(error),
            Some(Step::Stream(chunks)) => Ok(FakeStream {
                chunks: chunks.into(),
            }),
            None => Err(TransportError::Network),
        }
    }
}

struct FakeStream {
    chunks: VecDeque<Result<Vec<u8>, TransportError>>,
}

impl TransportStream for FakeStream {
    async fn next_chunk(&mut self) -> Result<Option<Vec<u8>>, TransportError> {
        match self.chunks.pop_front() {
            None => Ok(None),
            Some(Ok(bytes)) => Ok(Some(bytes)),
            Some(Err(error)) => Err(error),
        }
    }
}

/// Clock that returns its current value and advances by `step` on every read.
struct StepClock {
    step: u64,
    now: Cell<u64>,
}

impl StepClock {
    fn new(step: u64) -> Self {
        Self {
            step,
            now: Cell::new(0),
        }
    }
}

impl Clock for StepClock {
    fn now_ms(&self) -> u64 {
        let value = self.now.get();
        self.now.set(value + self.step);
        value
    }
}

/// RNG that always returns the same value, so jitter is reproducible.
struct FixedRng(u64);

impl Rng for FixedRng {
    fn next_u64(&mut self) -> u64 {
        self.0
    }
}

/// Telemetry sink shared with the test, since the stream owns its port by value.
#[derive(Clone, Default)]
struct SharedTelemetry {
    events: Rc<RefCell<Vec<TelemetryEvent>>>,
}

impl SharedTelemetry {
    fn events(&self) -> Vec<TelemetryEvent> {
        self.events.borrow().clone()
    }
}

impl Telemetry for SharedTelemetry {
    fn capture(&self, event: TelemetryEvent) {
        self.events.borrow_mut().push(event);
    }
}

#[derive(Default)]
struct RecordingSink {
    signals: Vec<flora_client::RealtimeSignal>,
}

impl SignalSink for RecordingSink {
    fn on_signal(&mut self, signal: &flora_client::RealtimeSignal) {
        self.signals.push(signal.clone());
    }
}

#[derive(Default)]
struct RecordingEventSink {
    events: Vec<(String, String)>,
}

impl SseEventSink for RecordingEventSink {
    fn on_event(&mut self, event: &SseEvent) {
        self.events.push((event.event.clone(), event.data.clone()));
    }
}

fn expect_reconnect(outcome: AttemptOutcome) -> (u32, u64, bool) {
    match outcome {
        AttemptOutcome::Reconnect {
            attempt,
            after_ms,
            resync,
        } => (attempt, after_ms, resync),
        other => panic!("expected a reconnect, got {other:?}"),
    }
}

fn expect_fatal(outcome: AttemptOutcome) -> TransportFailureClass {
    match outcome {
        AttemptOutcome::Fatal { class } => class,
        other => panic!("expected a fatal outcome, got {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// Backoff
// ---------------------------------------------------------------------------

#[test]
fn backoff_doubles_then_saturates_at_the_cap() {
    let telemetry = SharedTelemetry::default();
    let steps = vec![
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
        Step::Fail(TransportError::Network),
    ];
    let (transport, _opened) = scripted(steps);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(1), FixedRng(0), telemetry.clone())
            .with_backoff(Backoff::new(1_000, 30_000).with_jitter_percent(0));
    let mut sink = RecordingSink::default();

    let mut delays = Vec::new();
    for index in 0..7_u32 {
        let (attempt, after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
        assert!(!resync, "a failure before any connection is not a gap");
        assert_eq!(attempt, index + 2);
        delays.push(after_ms);
    }
    assert_eq!(
        delays,
        vec![1_000, 2_000, 4_000, 8_000, 16_000, 30_000, 30_000]
    );
}

#[test]
fn backoff_jitter_is_bounded_by_the_injected_rng() {
    for (seed, expected) in [(0_u64, 750_u64), (200, 950), (500, 1_250)] {
        let telemetry = SharedTelemetry::default();
        let (transport, _opened) = scripted(vec![Step::Fail(TransportError::Network)]);
        let mut stream = SignalsStream::new(
            transport,
            StepClock::new(1),
            FixedRng(seed),
            telemetry.clone(),
        );
        let mut sink = RecordingSink::default();

        let (_attempt, after_ms, _resync) =
            expect_reconnect(block_on(stream.run_attempt(&mut sink)));
        assert_eq!(after_ms, expected, "seed {seed}");
        assert!(
            (750..=1_250).contains(&after_ms),
            "seed {seed}: {after_ms} outside raw 1000 +/- 25%"
        );
    }
}

// ---------------------------------------------------------------------------
// Reconnect, resync, telemetry
// ---------------------------------------------------------------------------

#[test]
fn reconnect_after_a_stream_gap_requests_resync() {
    let chunk = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\n".to_vec();
    let telemetry = SharedTelemetry::default();
    let (transport, opened) = scripted(vec![
        Step::Stream(vec![Ok(chunk)]),
        Step::Fail(TransportError::Network),
    ]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let (attempt, after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, after_ms, resync), (2, 750, true));
    assert_eq!(sink.signals.len(), 1);

    let (attempt, after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, after_ms, resync), (3, 1_500, true));

    let requests = opened.borrow();
    assert_eq!(requests.len(), 2, "one request per attempt");
    assert_eq!(requests[0], SignalsRequest::signals_stream());
    assert_eq!(requests[0].path(), "/api/auth/signals/stream");
    assert_eq!(requests[1], SignalsRequest::signals_stream());
}

#[test]
fn a_successful_connection_restarts_the_backoff() {
    let chunk = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\n".to_vec();
    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![
        Step::Stream(vec![Ok(chunk.clone())]),
        Step::Stream(vec![Ok(chunk)]),
    ]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    // Both outages back off from the base delay: the second would be 1500 if the sequence were
    // not reset when the stream opened.
    let (_, first, _) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    let (_, second, _) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((first, second), (750, 750));
}

#[test]
fn first_attempt_failure_does_not_request_resync() {
    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Fail(TransportError::status(503))]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(1), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let (attempt, after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, after_ms, resync), (2, 750, false));

    let events = telemetry.events();
    assert_eq!(events.len(), 2, "no connect/disconnect without a stream");
    assert!(matches!(
        &events[0],
        TelemetryEvent::Connecting { attempt: 1 }
    ));
    assert!(matches!(
        &events[1],
        TelemetryEvent::ReconnectScheduled {
            attempt: 2,
            after_ms: 750,
            resync: false
        }
    ));
}

#[test]
fn mid_stream_failure_is_retryable_and_requests_resync() {
    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Err(TransportError::Deadline)])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let (attempt, _after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, resync), (2, true));

    let events = telemetry.events();
    assert!(matches!(
        &events[0],
        TelemetryEvent::Connecting { attempt: 1 }
    ));
    assert!(matches!(
        &events[1],
        TelemetryEvent::Connected { attempt: 1 }
    ));
    assert!(matches!(
        &events[2],
        TelemetryEvent::Disconnected {
            reason: DisconnectReason::Failure,
            connected_for_ms: 5
        }
    ));
    assert!(matches!(
        &events[3],
        TelemetryEvent::ReconnectScheduled {
            attempt: 2,
            resync: true,
            ..
        }
    ));
}

#[test]
fn telemetry_records_connect_disconnect_and_reconnect_in_order() {
    let chunk = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\n".to_vec();
    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Ok(chunk)])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let _ = expect_reconnect(block_on(stream.run_attempt(&mut sink)));

    let events = telemetry.events();
    assert_eq!(
        events.len(),
        4,
        "connecting, connected, disconnected, reconnect"
    );
    assert!(matches!(
        &events[0],
        TelemetryEvent::Connecting { attempt: 1 }
    ));
    assert!(matches!(
        &events[1],
        TelemetryEvent::Connected { attempt: 1 }
    ));
    assert!(matches!(
        &events[2],
        TelemetryEvent::Disconnected {
            reason: DisconnectReason::Eof,
            connected_for_ms: 5
        }
    ));
    assert!(matches!(
        &events[3],
        TelemetryEvent::ReconnectScheduled {
            attempt: 2,
            after_ms: 750,
            resync: true
        }
    ));
}

// ---------------------------------------------------------------------------
// Failure classification through the stream
// ---------------------------------------------------------------------------

#[test]
fn permanent_failures_stop_the_stream() {
    let cases = [
        (TransportError::status(400), "permanent"),
        (TransportError::status(404), "not_found"),
        (TransportError::Protocol, "permanent"),
    ];
    for (error, expected) in cases {
        let telemetry = SharedTelemetry::default();
        let (transport, _opened) = scripted(vec![Step::Fail(error)]);
        let mut stream =
            SignalsStream::new(transport, StepClock::new(1), FixedRng(0), telemetry.clone());
        let mut sink = RecordingSink::default();

        let class = expect_fatal(block_on(stream.run_attempt(&mut sink)));
        assert_eq!(class.as_str(), expected);
        assert!(!class.is_transient());

        let events = telemetry.events();
        assert!(matches!(
            &events[0],
            TelemetryEvent::Connecting { attempt: 1 }
        ));
        assert!(matches!(
            &events[1],
            TelemetryEvent::Failed {
                class: TransportFailureClass::NotFound | TransportFailureClass::Permanent
            }
        ));
    }
}

#[test]
fn transient_statuses_reconnect() {
    for status in [408, 425, 429, 500, 503] {
        let telemetry = SharedTelemetry::default();
        let (transport, _opened) = scripted(vec![Step::Fail(TransportError::status(status))]);
        let mut stream =
            SignalsStream::new(transport, StepClock::new(1), FixedRng(0), telemetry.clone());
        let mut sink = RecordingSink::default();

        let (attempt, _after_ms, resync) =
            expect_reconnect(block_on(stream.run_attempt(&mut sink)));
        assert_eq!((attempt, resync), (2, false), "{status}");
    }
}

// ---------------------------------------------------------------------------
// SSE ordering and parsing through the stream
// ---------------------------------------------------------------------------

#[test]
fn signals_are_delivered_in_stream_order() {
    let first = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\nevent: read\ndata: {\"conversationUuid\":\"conv\",\"readerUserUuid\":\"reader\"}\n\n".to_vec();
    let second_head =
        b"event: message\ndata: {\"conversationUuid\":\"conv\",\"senderUserUuid\":\"sender\""
            .to_vec();
    let second_tail = b",\"sentAt\":\"t\",\"kind\":\"dm\"}\n\n".to_vec();

    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![
        Ok(first),
        Ok(second_head),
        Ok(second_tail),
    ])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let _ = expect_reconnect(block_on(stream.run_attempt(&mut sink)));

    assert_eq!(sink.signals.len(), 3, "three complete events");
    let flora_client::RealtimeSignal::Connected(connected) = &sink.signals[0] else {
        panic!("expected connected first, got {:?}", sink.signals[0]);
    };
    assert_eq!(connected.connection_id, "c1");
    let flora_client::RealtimeSignal::Read(read) = &sink.signals[1] else {
        panic!("expected read second, got {:?}", sink.signals[1]);
    };
    assert_eq!(read.conversation_uuid, "conv");
    assert_eq!(read.reader_user_uuid, "reader");
    let flora_client::RealtimeSignal::Message(message) = &sink.signals[2] else {
        panic!("expected message third, got {:?}", sink.signals[2]);
    };
    assert_eq!(message.sender_user_uuid, "sender");
    assert_eq!(message.sent_at, "t");
    assert_eq!(message.kind, Some(flora_client::MessageKind::Dm));
}

#[test]
fn raw_events_are_delivered_without_decoding() {
    // A host that owns the event model (the web shell keeps the TS parsers) must see every event,
    // including the ones this crate does not decode — otherwise a newer server event is silently
    // dropped between the two layers.
    let chunk = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\nevent: vendor_future\ndata: {\"any\":1}\n\n".to_vec();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Ok(chunk)])]);
    let mut stream = SignalsStream::new(
        transport,
        StepClock::new(5),
        FixedRng(0),
        SharedTelemetry::default(),
    );
    let mut sink = RecordingEventSink::default();

    let (attempt, _after_ms, resync) =
        expect_reconnect(block_on(stream.run_attempt_events(&mut sink)));
    assert_eq!((attempt, resync), (2, true));
    assert_eq!(
        sink.events,
        [
            (
                "connected".to_owned(),
                "{\"connectionId\":\"c1\"}".to_owned()
            ),
            ("vendor_future".to_owned(), "{\"any\":1}".to_owned()),
        ]
    );
}

#[test]
fn a_malformed_chunk_is_a_protocol_failure() {
    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Ok(vec![0xff, 0xfe])])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let class = expect_fatal(block_on(stream.run_attempt(&mut sink)));
    assert_eq!(class, TransportFailureClass::Permanent);
}

#[test]
fn a_multibyte_character_split_across_chunks_is_decoded() {
    // `😀` is `F0 9F 98 80`; the chunk boundary lands inside it, as a `fetch` body may split a
    // character across reads. The old per-chunk `str::from_utf8` failed the whole stream here.
    let first = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\nevent: read\ndata: {\"conversationUuid\":\"conv\xF0\x9F".to_vec();
    let second = b"\x98\x80\",\"readerUserUuid\":\"reader\"}\n\n".to_vec();

    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Ok(first), Ok(second)])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let (attempt, _after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, resync), (2, true));

    assert_eq!(sink.signals.len(), 2, "both events are decoded");
    let flora_client::RealtimeSignal::Read(read) = &sink.signals[1] else {
        panic!("expected read second, got {:?}", sink.signals[1]);
    };
    assert_eq!(read.conversation_uuid, "conv😀");
    assert_eq!(read.reader_user_uuid, "reader");
}

#[test]
fn a_stream_ending_mid_character_reconnects_instead_of_failing() {
    // A dropped connection can end the body between the lead and continuation bytes. That is a
    // truncated stream, not a malformed one: `TextDecoder { stream: true }` holds the tail and the
    // TS client reconnects without an error, so the buffered tail is dropped here as well.
    let chunk = b"event: connected\ndata: {\"connectionId\":\"c1\"}\n\nevent: read\ndata: {\"conversationUuid\":\"c\xC3".to_vec();

    let telemetry = SharedTelemetry::default();
    let (transport, _opened) = scripted(vec![Step::Stream(vec![Ok(chunk)])]);
    let mut stream =
        SignalsStream::new(transport, StepClock::new(5), FixedRng(0), telemetry.clone());
    let mut sink = RecordingSink::default();

    let (attempt, _after_ms, resync) = expect_reconnect(block_on(stream.run_attempt(&mut sink)));
    assert_eq!((attempt, resync), (2, true));
    assert_eq!(
        sink.signals.len(),
        1,
        "only the complete event is delivered"
    );
}
