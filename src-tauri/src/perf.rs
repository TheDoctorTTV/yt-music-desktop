//! How the app is running (only with a Debug page: debug builds, or once
//! it's turned on): CPU, memory, disk I/O and
//! video memory for the app and the web view processes it starts
//! (WebKitWebProcess for each window, WebKitNetworkProcess), and the GPU.
//!
//!   every 5 s ─► sample ─► "perf" event ─► Debug page's Performance card
//!                       └► every 30 s a "Perf:" line in the log
//!
//! Linux reads /proc: `stat` (CPU time), `status` (memory, threads), `io`
//! (bytes read and written on disk), `fdinfo` (`drm-memory-*`, video memory
//! for AMD and Intel). NVIDIA's driver doesn't fill those in, so its numbers
//! come from `nvidia-smi` (per-process video memory, GPU use). Other
//! systems get no samples.

#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::Regex;
use serde::Serialize;
use tauri::{AppHandle, Emitter};

const EVERY: Duration = Duration::from_secs(5);
const LOG_EVERY: u32 = 6; // samples: a log line every 30 s

/// One process: the app itself or a web view helper.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Proc {
    pub pid: u32,
    pub name: String,
    /// Of one CPU core (100 = one core busy).
    pub cpu: f64,
    pub ram_mb: f64,
    pub threads: u32,
    /// Disk I/O since the last sample.
    pub read_kbs: f64,
    pub write_kbs: f64,
    /// Video memory, when the driver says (None: unknown).
    pub vram_mb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Gpu {
    pub name: String,
    /// The whole GPU's use, %, and its memory (all apps).
    pub busy: Option<f64>,
    pub used_mb: Option<f64>,
    pub total_mb: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Sample {
    pub procs: Vec<Proc>,
    pub cpu: f64,
    pub ram_mb: f64,
    pub vram_mb: Option<f64>,
    pub read_kbs: f64,
    pub write_kbs: f64,
    pub threads: u32,
    pub gpu: Option<Gpu>,
    /// System memory: available / total, MB.
    pub sys_free_mb: f64,
    pub sys_total_mb: f64,
    /// Seconds since the app started.
    pub uptime: f64,
}

/// Starts sampling, if there's a Debug page (Linux). It stops by itself when
/// the page is turned off.
pub fn start(app: AppHandle) {
    if !crate::log::page_on() || !cfg!(target_os = "linux") || RUNNING.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::Builder::new()
        .name("perf".into())
        .spawn(move || run(app))
        .ok();
}

static RUNNING: AtomicBool = AtomicBool::new(false);

fn run(app: AppHandle) {
    let started = Instant::now();
    let mut last: HashMap<u32, (u64, u64, u64)> = HashMap::new(); // pid -> (cpu ticks, read, write)
    let mut last_at = Instant::now();
    let mut count = 0u32;
    // Prime the counters so the first sample has rates.
    let _ = sample(&mut last, Duration::ZERO, started);
    loop {
        std::thread::sleep(EVERY);
        if !crate::log::page_on() {
            RUNNING.store(false, Ordering::SeqCst);
            // Turned on again just now, when this still looked busy.
            start(app);
            return;
        }
        let elapsed = last_at.elapsed();
        last_at = Instant::now();
        let s = sample(&mut last, elapsed, started);
        let _ = app.emit_to("main", "perf", &s);
        if count % LOG_EVERY == 0 {
            crate::note!("{}", summary(&s));
        }
        count += 1;
    }
}

/// "Perf: CPU 12.3% (main 3.1, WebKitWebProcess 8.9…), RAM 812 MB, …"
pub fn summary(s: &Sample) -> String {
    let procs = s
        .procs
        .iter()
        .map(|p| {
            let vram = p.vram_mb.map(|v| format!(", VRAM {v:.0} MB")).unwrap_or_default();
            format!("{} {} CPU {:.1}% RAM {:.0} MB{vram}", p.name, p.pid, p.cpu, p.ram_mb)
        })
        .collect::<Vec<_>>()
        .join("; ");
    let vram = s.vram_mb.map(|v| format!(", VRAM {v:.0} MB")).unwrap_or_default();
    let gpu = s
        .gpu
        .as_ref()
        .map(|g| {
            format!(
                ", GPU {}% busy, {:.1}/{:.1} GB used (all apps)",
                g.busy.map_or("?".into(), |b| format!("{b:.0}")),
                g.used_mb.unwrap_or(0.0) / 1024.0,
                g.total_mb.unwrap_or(0.0) / 1024.0
            )
        })
        .unwrap_or_default();
    format!(
        "Perf: CPU {:.1}%, RAM {:.0} MB{vram}, disk read {:.0} KB/s write {:.0} KB/s, {} threads{gpu}, system RAM {:.1}/{:.1} GB free [{procs}]",
        s.cpu,
        s.ram_mb,
        s.read_kbs,
        s.write_kbs,
        s.threads,
        s.sys_free_mb / 1024.0,
        s.sys_total_mb / 1024.0
    )
}

// ------------------------------------------------------------------ Linux /proc

/// Linux's clock ticks per second for /proc CPU times (USER_HZ, 100).
const TICKS: f64 = 100.0;

fn read(path: &str) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The app and every process under it.
fn our_pids() -> Vec<u32> {
    let me = std::process::id();
    let mut parents: HashMap<u32, Vec<u32>> = HashMap::new();
    if let Ok(dir) = std::fs::read_dir("/proc") {
        for entry in dir.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            if let Some(ppid) = stat_fields(pid).and_then(|f| f.get(1).and_then(|v| v.parse().ok())) {
                parents.entry(ppid).or_default().push(pid);
            }
        }
    }
    let mut out = vec![me];
    let mut i = 0;
    while i < out.len() {
        if let Some(children) = parents.get(&out[i]) {
            out.extend(children.iter().copied());
        }
        i += 1;
    }
    out
}

/// /proc/<pid>/stat after the "(name)": field 0 is the state.
fn stat_fields(pid: u32) -> Option<Vec<String>> {
    let stat = read(&format!("/proc/{pid}/stat"));
    let rest = stat.rsplit_once(')')?.1;
    Some(rest.split_whitespace().map(String::from).collect())
}

fn status_value(status: &str, key: &str) -> f64 {
    status
        .lines()
        .find_map(|l| l.strip_prefix(key))
        .and_then(|v| v.split_whitespace().next())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0)
}

fn io_value(io: &str, key: &str) -> u64 {
    io.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().parse().ok()).unwrap_or(0)
}

/// Video memory from the DRM fdinfo keys (AMD, Intel, open drivers), MB.
/// Each GPU client is counted once (`drm-client-id`).
fn fdinfo_vram(pid: u32) -> Option<f64> {
    let dir = std::fs::read_dir(format!("/proc/{pid}/fdinfo")).ok()?;
    let mut clients: HashMap<String, f64> = HashMap::new();
    for entry in dir.flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        if !text.contains("drm-client-id") {
            continue;
        }
        let id = text.lines().find_map(|l| l.strip_prefix("drm-client-id:")).unwrap_or("").trim().to_string();
        let mut kib = 0.0;
        for line in text.lines() {
            let Some((key, value)) = line.split_once(':') else { continue };
            let vram_key = key.starts_with("drm-memory-vram") || key.starts_with("drm-total-local") || key == "drm-total-vram0";
            if !vram_key {
                continue;
            }
            let mut parts = value.split_whitespace();
            let n: f64 = parts.next().and_then(|v| v.parse().ok()).unwrap_or(0.0);
            kib += match parts.next() {
                Some("MiB") => n * 1024.0,
                Some("KiB") => n,
                _ => n / 1024.0,
            };
        }
        clients.insert(id, kib);
    }
    (!clients.is_empty()).then(|| clients.values().sum::<f64>() / 1024.0)
}

/// NVIDIA: per-process video memory from nvidia-smi's process table, and the
/// GPU's use and memory. None without nvidia-smi.
fn nvidia() -> Option<(HashMap<u32, f64>, Gpu)> {
    static ROW: OnceLock<Regex> = OnceLock::new();
    let row = ROW.get_or_init(|| Regex::new(r"^\|\s+\d+\s+\S+\s+\S+\s+(\d+)\s+(?:C\+G|C|G)\s+.*?\s+(\d+)MiB\s+\|").unwrap());
    let run = |args: &[&str]| {
        std::process::Command::new("nvidia-smi")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let gpu_line = run(&["--query-gpu=name,utilization.gpu,memory.used,memory.total", "--format=csv,noheader,nounits"])?;
    let mut parts = gpu_line.lines().next().unwrap_or("").split(',').map(str::trim);
    let gpu = Gpu {
        name: parts.next().unwrap_or("").to_string(),
        busy: parts.next().and_then(|v| v.parse().ok()),
        used_mb: parts.next().and_then(|v| v.parse().ok()),
        total_mb: parts.next().and_then(|v| v.parse().ok()),
    };
    let mut per = HashMap::new();
    for line in run(&[]).unwrap_or_default().lines() {
        if let Some(c) = row.captures(line) {
            if let (Ok(pid), Ok(mb)) = (c[1].parse::<u32>(), c[2].parse::<f64>()) {
                *per.entry(pid).or_insert(0.0) += mb;
            }
        }
    }
    Some((per, gpu))
}

/// AMD: the GPU's use from sysfs (gpu_busy_percent), when there is one.
fn amd_gpu() -> Option<Gpu> {
    let dir = std::fs::read_dir("/sys/class/drm").ok()?;
    for entry in dir.flatten() {
        let base = entry.path().join("device");
        let Ok(busy) = std::fs::read_to_string(base.join("gpu_busy_percent")) else { continue };
        let mb = |file: &str| std::fs::read_to_string(base.join(file)).ok().and_then(|v| v.trim().parse::<f64>().ok()).map(|b| b / 1_048_576.0);
        return Some(Gpu {
            name: "AMD".into(),
            busy: busy.trim().parse().ok(),
            used_mb: mb("mem_info_vram_used"),
            total_mb: mb("mem_info_vram_total"),
        });
    }
    None
}

fn sample(last: &mut HashMap<u32, (u64, u64, u64)>, elapsed: Duration, started: Instant) -> Sample {
    let secs = elapsed.as_secs_f64();
    let nvidia = nvidia();
    let mut s = Sample { uptime: started.elapsed().as_secs_f64(), ..Sample::default() };
    let mut seen = HashMap::new();
    for pid in our_pids() {
        let Some(fields) = stat_fields(pid) else { continue };
        // utime and stime: fields 14 and 15 of stat, 11 and 12 after the name.
        let ticks = fields.get(11).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0)
            + fields.get(12).and_then(|v| v.parse::<u64>().ok()).unwrap_or(0);
        let status = read(&format!("/proc/{pid}/status"));
        let io = read(&format!("/proc/{pid}/io"));
        let (rd, wr) = (io_value(&io, "read_bytes:"), io_value(&io, "write_bytes:"));
        let (cpu, read_kbs, write_kbs) = match last.get(&pid) {
            Some(&(t0, r0, w0)) if secs > 0.0 => (
                (ticks.saturating_sub(t0)) as f64 / TICKS / secs * 100.0,
                (rd.saturating_sub(r0)) as f64 / 1024.0 / secs,
                (wr.saturating_sub(w0)) as f64 / 1024.0 / secs,
            ),
            _ => (0.0, 0.0, 0.0),
        };
        seen.insert(pid, (ticks, rd, wr));
        let name = read(&format!("/proc/{pid}/comm")).trim().to_string();
        let vram = nvidia.as_ref().and_then(|(per, _)| per.get(&pid).copied()).or_else(|| fdinfo_vram(pid));
        let p = Proc {
            pid,
            name: if pid == std::process::id() { "app".into() } else { name },
            cpu,
            ram_mb: status_value(&status, "VmRSS:") / 1024.0,
            threads: status_value(&status, "Threads:") as u32,
            read_kbs,
            write_kbs,
            vram_mb: vram,
        };
        s.cpu += p.cpu;
        s.ram_mb += p.ram_mb;
        s.read_kbs += p.read_kbs;
        s.write_kbs += p.write_kbs;
        s.threads += p.threads;
        if let Some(v) = p.vram_mb {
            s.vram_mb = Some(s.vram_mb.unwrap_or(0.0) + v);
        }
        s.procs.push(p);
    }
    *last = seen;
    s.gpu = nvidia.map(|(_, g)| g).or_else(amd_gpu);
    let meminfo = read("/proc/meminfo");
    s.sys_free_mb = status_value(&meminfo, "MemAvailable:") / 1024.0;
    s.sys_total_mb = status_value(&meminfo, "MemTotal:") / 1024.0;
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_proc_values() {
        assert_eq!(status_value("Name:\tx\nVmRSS:\t  20480 kB\nThreads:\t12\n", "VmRSS:"), 20480.0);
        assert_eq!(io_value("rchar: 1\nread_bytes: 4096\nwrite_bytes: 8192\n", "write_bytes:"), 8192);
    }

    #[test]
    fn our_process_is_found() {
        let pids = our_pids();
        assert_eq!(pids[0], std::process::id());
        if cfg!(target_os = "linux") {
            assert!(stat_fields(std::process::id()).is_some());
        }
    }

    #[test]
    fn nvidia_rows_parse() {
        let row = Regex::new(r"^\|\s+\d+\s+\S+\s+\S+\s+(\d+)\s+(?:C\+G|C|G)\s+.*?\s+(\d+)MiB\s+\|").unwrap();
        let c = row.captures("|    0   N/A  N/A            5821      G   ...bkit2gtk-4.1/WebKitWebProcess        420MiB |").unwrap();
        assert_eq!((&c[1], &c[2]), ("5821", "420"));
        assert!(row.captures("|    0   N/A  N/A           92532    C+G   ...rack-uuid=3190708988185955192        243MiB |").is_some());
    }
}
