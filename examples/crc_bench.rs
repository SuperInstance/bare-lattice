//! CRC-16/CCITT-FALSE throughput probe (run with and without `crc-nibble`):
//! `cargo run --release --example crc_bench`
//! `cargo run --release --features crc-nibble --example crc_bench`

use std::hint::black_box;
use std::time::Instant;

use bare_lattice::crc16_ccitt;

fn main() {
    let mode = if cfg!(feature = "crc-nibble") {
        "nibble"
    } else {
        "bitwise"
    };
    let data = [0xA5u8; 64];
    const ITERS: u32 = 2_000_000;
    // Warm up so the first timed pass is not a cold-cache outlier.
    let mut warm = 0u16;
    for _ in 0..10_000 {
        warm ^= crc16_ccitt(black_box(&data));
    }
    let start = Instant::now();
    let mut crc = 0u16;
    for _ in 0..ITERS {
        crc ^= crc16_ccitt(black_box(&data));
    }
    let elapsed = start.elapsed();
    let bytes = (ITERS as f64) * 64.0;
    let ns_per_byte = elapsed.as_nanos() as f64 / bytes;
    let mib_s = (bytes / (1024.0 * 1024.0)) / elapsed.as_secs_f64();
    println!(
        "crc_mode={mode} iters={ITERS} bytes={bytes:.0} elapsed_ns={} ns_per_byte={ns_per_byte:.3} throughput_MiB_s={mib_s:.1} crc={:04x} warm={:04x}",
        elapsed.as_nanos(),
        crc,
        warm
    );
}
