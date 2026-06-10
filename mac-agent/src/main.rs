use clap::Parser;
use mac_agent::metrics::MetricsEngine;
use protocol::Packet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::{Mutex, RwLock};
use tokio::time;

#[derive(Parser, Debug)]
#[command(author, version, about = "HyperHID Mac Agent — Phase 2 network probe")]
struct Args {
    /// Port to listen on
    #[arg(short, long, default_value_t = 45888)]
    port: u16,

    /// Bind address (use 0.0.0.0 for all interfaces)
    #[arg(short, long, default_value = "0.0.0.0")]
    bind: String,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    
    let bind_addr = format!("{}:{}", args.bind, args.port);
    let socket = Arc::new(
        UdpSocket::bind(&bind_addr)
            .await
            .map_err(|e| format!("Failed to bind to {}: {}", bind_addr, e))?
    );
    println!("HyperHID Mac Agent (Phase 2) listening on {}", bind_addr);

    // CSV logging setup
    fs::create_dir_all("logs").map_err(|e| format!("Failed to create logs directory: {}", e))?;
    let csv_file = Arc::new(Mutex::new({
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open("logs/rtt.csv")
            .map_err(|e| format!("Failed to open logs/rtt.csv: {}", e))?;
        
        // Write header if the file is new/empty
        if f.metadata()?.len() == 0 {
            writeln!(f, "timestamp,p50_us,p95_us,p99_us,min_us,max_us,jitter_us,loss,received,ooo,samples")?;
        }
        f
    }));

    let engine = Arc::new(Mutex::new(MetricsEngine::new(2000)));
    let active_sender: Arc<RwLock<Option<SocketAddr>>> = Arc::new(RwLock::new(None));

    // ─── Task 1: UDP Receiver ───
    let socket_recv = socket.clone();
    let engine_recv = engine.clone();
    let sender_recv = active_sender.clone();

    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        loop {
            match socket_recv.recv_from(&mut buf).await {
                Ok((len, addr)) => {
                    // Update active sender on first contact or address change
                    {
                        let current = *sender_recv.read().await;
                        if current != Some(addr) {
                            *sender_recv.write().await = Some(addr);
                            println!("Discovered Windows Agent at: {}", addr);
                        }
                    }

                    match Packet::deserialize(&buf[..len]) {
                        Ok(packet) => {
                            let mut eng = engine_recv.lock().await;
                            match packet {
                                Packet::Mouse(m) => {
                                    eng.record_mouse_packet(m.seq);
                                }
                                Packet::PingResponse { timestamp_us } => {
                                    let now = SystemTime::now()
                                        .duration_since(UNIX_EPOCH)
                                        .unwrap_or_default()
                                        .as_micros() as u64;
                                    let rtt_us = now.saturating_sub(timestamp_us);
                                    eng.record_rtt(rtt_us);
                                }
                                Packet::PingRequest { .. } => {
                                    // Mac agent initiates pings; receiving a request
                                    // is unexpected in Phase 2 — silently ignore
                                }
                            }
                        }
                        Err(_) => {
                            // Malformed packet — silently drop
                        }
                    }
                }
                Err(e) => {
                    eprintln!("[ERROR] recv_from failed: {}", e);
                }
            }
        }
    });

    // ─── Task 2: Ping Sender (100 Hz) ───
    let socket_ping = socket.clone();
    let sender_ping = active_sender.clone();
    tokio::spawn(async move {
        let mut ping_interval = time::interval(Duration::from_millis(10)); // 100 Hz
        loop {
            ping_interval.tick().await;
            if let Some(target) = *sender_ping.read().await {
                let now = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_micros() as u64;
                let ping = Packet::PingRequest { timestamp_us: now };
                if let Ok(bytes) = ping.serialize() {
                    if let Err(e) = socket_ping.send_to(&bytes, target).await {
                        eprintln!("[WARN] Failed to send ping: {}", e);
                    }
                }
            }
        }
    });

    // ─── Task 3: Metrics Reporter (1 Hz) ───
    let csv_file_ref = csv_file.clone();
    let mut report_interval = time::interval(Duration::from_secs(1));
    
    loop {
        report_interval.tick().await;
        
        let summary = {
            let mut eng = engine.lock().await;
            eng.take_summary()
        };

        // Print to console
        if summary.rtt_sample_count > 0 {
            println!(
                "RTT: [P50: {}us | P95: {}us | P99: {}us | Min: {}us | Max: {}us] Jitter: {:.2}us | Loss: {} | Rx: {} | OOO: {} | Samples: {}",
                summary.p50_rtt_us,
                summary.p95_rtt_us,
                summary.p99_rtt_us,
                summary.min_rtt_us,
                summary.max_rtt_us,
                summary.jitter_us,
                summary.packets_lost,
                summary.packets_received,
                summary.out_of_order_packets,
                summary.rtt_sample_count,
            );
        } else if summary.packets_received > 0 {
            println!(
                "RTT: [no ping responses yet] | Rx: {} | Loss: {}",
                summary.packets_received,
                summary.packets_lost,
            );
        } else {
            println!("Waiting for Windows Agent connection...");
        }

        // Append to CSV (only if we have data)
        if summary.packets_received > 0 || summary.rtt_sample_count > 0 {
            let now_sec = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();

            let mut csv = csv_file_ref.lock().await;
            if let Err(e) = writeln!(
                csv,
                "{},{},{},{},{},{},{:.2},{},{},{},{}",
                now_sec,
                summary.p50_rtt_us,
                summary.p95_rtt_us,
                summary.p99_rtt_us,
                summary.min_rtt_us,
                summary.max_rtt_us,
                summary.jitter_us,
                summary.packets_lost,
                summary.packets_received,
                summary.out_of_order_packets,
                summary.rtt_sample_count,
            ) {
                eprintln!("[ERROR] Failed to write CSV: {}", e);
            }
            // Flush after each write to prevent data loss on crash (H3)
            if let Err(e) = csv.flush() {
                eprintln!("[ERROR] Failed to flush CSV: {}", e);
            }
        }
    }
}
