//! The node's metrics, written in Prometheus's text format on the admin port: counters, gauges and one latency
//! histogram, each an atomic, each label set fixed in the code so nothing a stranger sends can add a series.

use std::{
    fmt::Write as _,
    sync::atomic::{AtomicI64, AtomicU64, Ordering},
    time::Duration,
};

/// A number that only goes up.
#[derive(Debug, Default)]
pub struct Counter(AtomicU64);

impl Counter {
    /// Adds one.
    pub fn inc(&self) {
        self.add(1);
    }

    /// Adds `count`.
    pub fn add(&self, count: u64) {
        self.0.fetch_add(count, Ordering::Relaxed);
    }

    /// The count so far.
    pub fn get(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// A number that goes up and down.
#[derive(Debug, Default)]
pub struct Gauge(AtomicI64);

impl Gauge {
    /// Adds one.
    pub fn inc(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    /// Takes one away.
    pub fn dec(&self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }

    /// Sets the value.
    pub fn set(&self, value: i64) {
        self.0.store(value, Ordering::Relaxed);
    }

    /// The value now.
    pub fn get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

/// One up for as long as it lives: an open stream, a live link.
#[derive(Debug)]
pub struct Held<'a>(&'a Gauge);

impl<'a> Held<'a> {
    /// Counts one more on `gauge` until dropped.
    pub fn on(gauge: &'a Gauge) -> Self {
        gauge.inc();
        Self(gauge)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        self.0.dec();
    }
}

/// Counters that differ by one label, whose values are fixed.
#[derive(Debug)]
pub struct Family<const N: usize> {
    label: &'static str,
    values: [&'static str; N],
    counters: [Counter; N],
}

impl<const N: usize> Family<N> {
    /// Counters for each of `values` of `label`.
    pub fn new(label: &'static str, values: [&'static str; N]) -> Self {
        Self {
            label,
            values,
            counters: std::array::from_fn(|_| Counter::default()),
        }
    }

    /// The counter for `value`. A value not in the family is a mistake in the relay's code: it counts on the last
    /// counter rather than going uncounted.
    pub fn get(&self, value: &str) -> &Counter {
        let index = self
            .values
            .iter()
            .position(|known| *known == value)
            .unwrap_or(N.saturating_sub(1));
        &self.counters[index]
    }
}

/// How long something took, in fixed buckets.
#[derive(Debug)]
pub struct Histogram {
    bounds: &'static [f64],
    buckets: Vec<Counter>,
    count: Counter,
    sum_micros: Counter,
}

impl Histogram {
    /// A histogram with these upper bounds, in seconds, in increasing order.
    pub fn new(bounds: &'static [f64]) -> Self {
        Self {
            bounds,
            buckets: bounds.iter().map(|_| Counter::default()).collect(),
            count: Counter::default(),
            sum_micros: Counter::default(),
        }
    }

    /// Records one duration.
    pub fn observe(&self, took: Duration) {
        let seconds = took.as_secs_f64();
        if let Some(index) = self.bounds.iter().position(|bound| seconds <= *bound) {
            self.buckets[index].inc();
        }
        self.count.inc();
        self.sum_micros
            .add(u64::try_from(took.as_micros()).unwrap_or(u64::MAX));
    }
}

/// Everything the node counts.
#[derive(Debug)]
pub struct Metrics {
    /// What became of each connection to the public port.
    pub connections: Family<13>,
    /// How each link's hello ended.
    pub link_handshakes: Family<10>,
    /// Why each link closed.
    pub link_closes: Family<10>,
    /// Links held now.
    pub links: Gauge,
    /// How each attempt to open a client's stream to its home ended.
    pub streams_opened: Family<6>,
    /// Client streams spliced through this node now.
    pub streams: Gauge,
    /// Bytes carried, by direction.
    pub bytes: Family<2>,
    /// From a client's ClientHello to its home's answer.
    pub stream_open_seconds: Histogram,
    /// How each fetch of the trust bundle ended.
    pub trust_fetches: Family<5>,
    /// The seq of the bundle held, or -1.
    pub trust_seq: Gauge,
    /// When the bundle held lapses, in Unix seconds, or 0.
    pub trust_lapses_at: Gauge,
    /// Peers this node holds a connection to.
    pub peers: Gauge,
    /// How each look-up of a home at the peers ended.
    pub lookups: Family<3>,
    /// Requests peers made of this node.
    pub peer_requests: Family<4>,
    /// 1 while the node is ready for new connections.
    pub ready: Gauge,
    /// 1 once the node is draining.
    pub draining: Gauge,
}

const PREFIX: &str = "althar_relay";

impl Default for Metrics {
    fn default() -> Self {
        Self {
            connections: Family::new(
                "outcome",
                [
                    "link",
                    "home",
                    "unrecognized",
                    "silenced",
                    "no_application_protocol",
                    "limited",
                    "proxy",
                    "malformed",
                    "timeout",
                    "full",
                    "crowded",
                    "local",
                    "other",
                ],
            ),
            link_handshakes: Family::new(
                "result",
                [
                    "welcome", "protocol", "pass", "expired", "revoked", "region", "proof",
                    "trust", "busy", "failed",
                ],
            ),
            link_closes: Family::new(
                "reason",
                [
                    "closed",
                    "dead",
                    "expired",
                    "revoked",
                    "pass",
                    "displaced",
                    "misbehaved",
                    "drained",
                    "drain",
                    "other",
                ],
            ),
            links: Gauge::default(),
            streams_opened: Family::new(
                "result",
                [
                    "spliced",
                    "busy",
                    "refused",
                    "failed",
                    "unreachable",
                    "other",
                ],
            ),
            streams: Gauge::default(),
            bytes: Family::new("direction", ["to_home", "to_client"]),
            stream_open_seconds: Histogram::new(&[
                0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0,
            ]),
            trust_fetches: Family::new(
                "result",
                ["accepted", "stale", "early", "rejected", "failed"],
            ),
            trust_seq: Gauge::default(),
            trust_lapses_at: Gauge::default(),
            peers: Gauge::default(),
            lookups: Family::new("result", ["found", "not_found", "skipped"]),
            peer_requests: Family::new("kind", ["announce", "lookup", "connect", "other"]),
            ready: Gauge::default(),
            draining: Gauge::default(),
        }
    }
}

impl Metrics {
    /// Every metric, in Prometheus's text exposition format.
    pub fn render(&self) -> String {
        let mut out = String::new();
        family(
            &mut out,
            "connections_total",
            "Connections to the public port, by what became of them.",
            &self.connections,
        );
        family(
            &mut out,
            "link_handshakes_total",
            "Link hellos, by how they ended.",
            &self.link_handshakes,
        );
        family(
            &mut out,
            "link_closes_total",
            "Links closed, by why.",
            &self.link_closes,
        );
        gauge(&mut out, "links", "Links held now.", &self.links);
        family(
            &mut out,
            "streams_opened_total",
            "Attempts to open a client's stream to its home, by result.",
            &self.streams_opened,
        );
        gauge(
            &mut out,
            "streams",
            "Client streams spliced through this node now.",
            &self.streams,
        );
        family(
            &mut out,
            "stream_bytes_total",
            "Bytes carried for clients, by direction.",
            &self.bytes,
        );
        histogram(
            &mut out,
            "stream_open_seconds",
            "From a client's ClientHello to its home's answer.",
            &self.stream_open_seconds,
        );
        family(
            &mut out,
            "trust_fetches_total",
            "Fetches of the trust bundle, by result.",
            &self.trust_fetches,
        );
        gauge(
            &mut out,
            "trust_seq",
            "The seq of the trust bundle held, or -1.",
            &self.trust_seq,
        );
        gauge(
            &mut out,
            "trust_lapses_at_seconds",
            "When the trust bundle held lapses, in Unix seconds.",
            &self.trust_lapses_at,
        );
        gauge(
            &mut out,
            "peers",
            "Peers this node holds a connection to.",
            &self.peers,
        );
        family(
            &mut out,
            "peer_lookups_total",
            "Look-ups of a home at the peers, by result.",
            &self.lookups,
        );
        family(
            &mut out,
            "peer_requests_total",
            "Requests from peers, by kind.",
            &self.peer_requests,
        );
        gauge(
            &mut out,
            "ready",
            "1 while the node is ready for new connections.",
            &self.ready,
        );
        gauge(
            &mut out,
            "draining",
            "1 once the node is draining.",
            &self.draining,
        );
        out
    }
}

fn header(out: &mut String, name: &str, help: &str, kind: &str) {
    let _ = writeln!(out, "# HELP {PREFIX}_{name} {help}");
    let _ = writeln!(out, "# TYPE {PREFIX}_{name} {kind}");
}

fn family<const N: usize>(out: &mut String, name: &str, help: &str, family: &Family<N>) {
    header(out, name, help, "counter");
    for (value, counter) in family.values.iter().zip(&family.counters) {
        let _ = writeln!(
            out,
            "{PREFIX}_{name}{{{}=\"{value}\"}} {}",
            family.label,
            counter.get()
        );
    }
}

fn gauge(out: &mut String, name: &str, help: &str, gauge: &Gauge) {
    header(out, name, help, "gauge");
    let _ = writeln!(out, "{PREFIX}_{name} {}", gauge.get());
}

fn histogram(out: &mut String, name: &str, help: &str, histogram: &Histogram) {
    header(out, name, help, "histogram");
    let mut cumulative = 0;
    for (bound, bucket) in histogram.bounds.iter().zip(&histogram.buckets) {
        cumulative += bucket.get();
        let _ = writeln!(out, "{PREFIX}_{name}_bucket{{le=\"{bound}\"}} {cumulative}");
    }
    let count = histogram.count.get();
    let _ = writeln!(out, "{PREFIX}_{name}_bucket{{le=\"+Inf\"}} {count}");
    let sum = histogram.sum_micros.get() as f64 / 1e6;
    let _ = writeln!(out, "{PREFIX}_{name}_sum {sum}");
    let _ = writeln!(out, "{PREFIX}_{name}_count {count}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_prometheus_text() {
        let metrics = Metrics::default();
        metrics.connections.get("home").add(3);
        metrics.connections.get("not a value").inc();
        metrics.links.set(2);
        {
            let _held = Held::on(&metrics.streams);
            assert_eq!(metrics.streams.get(), 1);
        }
        metrics
            .stream_open_seconds
            .observe(Duration::from_millis(30));
        metrics.stream_open_seconds.observe(Duration::from_secs(60));
        let text = metrics.render();
        for line in [
            "# TYPE althar_relay_connections_total counter",
            "althar_relay_connections_total{outcome=\"home\"} 3",
            "althar_relay_connections_total{outcome=\"other\"} 1",
            "althar_relay_links 2",
            "althar_relay_streams 0",
            "althar_relay_stream_open_seconds_bucket{le=\"0.025\"} 0",
            "althar_relay_stream_open_seconds_bucket{le=\"0.05\"} 1",
            "althar_relay_stream_open_seconds_bucket{le=\"10\"} 1",
            "althar_relay_stream_open_seconds_bucket{le=\"+Inf\"} 2",
            "althar_relay_stream_open_seconds_sum 60.03",
            "althar_relay_stream_open_seconds_count 2",
            "althar_relay_link_handshakes_total{result=\"trust\"} 0",
        ] {
            assert!(
                text.lines().any(|written| written == line),
                "{line}\n{text}"
            );
        }
        // Every sample line is a name, optional labels and a number.
        for line in text.lines().filter(|line| !line.starts_with('#')) {
            let Some((name, value)) = line.rsplit_once(' ') else {
                panic!("{line}");
            };
            assert!(
                name.starts_with("althar_relay_") && value.parse::<f64>().is_ok(),
                "{line}"
            );
        }
    }
}
