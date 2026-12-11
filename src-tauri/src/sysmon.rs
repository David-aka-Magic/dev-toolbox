//! System monitor: CPU, memory, disks, network, processes and GPUs.
//!
//! One background thread takes a sample every second and sends it to every window
//! that has subscribed (the System tool in the main window and/or its pop-out), so
//! two open views never double the work. With no subscribers it just sleeps.
//!
//! Sources:
//! - Windows' "% Processor Utility" counters for CPU usage: the same numbers Task
//!   Manager shows (`sysinfo` elsewhere, or if those counters are missing).
//! - `sysinfo` for the rest of the CPU details, memory, disks, network and processes.
//! - NVIDIA's NVML (nvml.dll, installed with the NVIDIA driver) for NVIDIA GPUs:
//!   usage, temperature, VRAM, power, clocks, fan.
//! - Windows' own "GPU Engine" performance counters (what Task Manager uses) for
//!   other GPUs, e.g. an AMD or Intel integrated GPU: usage and memory only.
//! Anything a machine doesn't have is simply left out.

use serde::Serialize;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use sysinfo::{Disks, Networks, ProcessRefreshKind, ProcessesToUpdate, System};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

const TICK: Duration = Duration::from_secs(1);
/// Processes are the most expensive part; refresh them every other tick.
const PROCESS_EVERY: u32 = 2;
/// Samples kept so a newly opened view can draw its graphs straight away.
const HISTORY: usize = 60;
const EVENT: &str = "sysmon://sample";

#[derive(Serialize, Clone)]
pub struct CpuInfo {
    name: String,
    physical_cores: Option<usize>,
    logical_cores: usize,
    usage: f32,
    per_core: Vec<f32>,
    freq_mhz: u64,
}

#[derive(Serialize, Clone)]
pub struct MemInfo {
    total: u64,
    used: u64,
    swap_total: u64,
    swap_used: u64,
}

#[derive(Serialize, Clone)]
pub struct DiskInfo {
    name: String,
    mount: String,
    total: u64,
    available: u64,
    kind: String,
    removable: bool,
    read_bps: u64,
    write_bps: u64,
}

#[derive(Serialize, Clone)]
pub struct NetInterface {
    name: String,
    rx_bps: u64,
    tx_bps: u64,
}

#[derive(Serialize, Clone)]
pub struct NetInfo {
    rx_bps: u64,
    tx_bps: u64,
    interfaces: Vec<NetInterface>,
}

#[derive(Serialize, Clone, Default)]
pub struct GpuInfo {
    id: String,
    name: String,
    /// "nvidia" (full stats from NVML) or "windows" (usage/memory from Windows counters)
    source: String,
    /// Windows' adapter id, used to match per-process GPU numbers.
    #[serde(skip)]
    luid: Option<String>,
    usage: Option<f32>,
    temp_c: Option<u32>,
    mem_used: Option<u64>,
    mem_total: Option<u64>,
    /// Shared system memory in use (integrated GPUs mostly use this).
    shared_used: Option<u64>,
    power_w: Option<f32>,
    power_limit_w: Option<f32>,
    clock_mhz: Option<u32>,
    mem_clock_mhz: Option<u32>,
    fan_pct: Option<u32>,
    /// Processes using this GPU the most (by VRAM, then usage).
    top: Vec<GpuProc>,
}

#[derive(Serialize, Clone)]
pub struct ProcInfo {
    pid: u32,
    name: String,
    /// Percent of the whole CPU (0–100), like Task Manager.
    cpu: f32,
    mem: u64,
    /// Disk reads + writes per second.
    disk_bps: u64,
    /// GPU use: busiest engine on the busiest GPU, percent.
    gpu: f32,
    /// Dedicated GPU memory (VRAM) in use.
    vram: u64,
}

#[derive(Serialize, Clone)]
pub struct GpuProc {
    pid: u32,
    name: String,
    usage: f32,
    vram: u64,
}

#[derive(Serialize, Clone)]
pub struct Sample {
    /// Milliseconds since 1970.
    t: u64,
    uptime_s: u64,
    cpu: CpuInfo,
    memory: MemInfo,
    disks: Vec<DiskInfo>,
    net: NetInfo,
    gpus: Vec<GpuInfo>,
    /// Only on ticks where processes were refreshed.
    processes: Option<Vec<ProcInfo>>,
}

// ---------------------------------------------------------------------------
// Subscriptions

struct Shared {
    subscribers: HashSet<String>,
    history: VecDeque<Sample>,
    started: bool,
}

fn shared() -> &'static Mutex<Shared> {
    static S: OnceLock<Mutex<Shared>> = OnceLock::new();
    S.get_or_init(|| {
        Mutex::new(Shared {
            subscribers: HashSet::new(),
            history: VecDeque::new(),
            started: false,
        })
    })
}

/// Start receiving `sysmon://sample` events in this window. Returns recent samples
/// (without process lists) so graphs can be drawn right away.
#[tauri::command]
pub fn sysmon_subscribe(app: AppHandle, window: WebviewWindow) -> Vec<Sample> {
    let mut s = shared().lock().unwrap();
    s.subscribers.insert(window.label().to_string());
    if !s.started {
        s.started = true;
        std::thread::Builder::new()
            .name("sysmon".into())
            .spawn(move || sampler_loop(app))
            .ok();
    }
    s.history.iter().cloned().collect()
}

#[tauri::command]
pub fn sysmon_unsubscribe(window: WebviewWindow) {
    shared().lock().unwrap().subscribers.remove(window.label());
}

/// End a process (the "End task" button).
#[tauri::command]
pub async fn sysmon_kill(pid: u32) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let pid = sysinfo::Pid::from_u32(pid);
        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
        let process = sys
            .process(pid)
            .ok_or_else(|| "That process has already exited.".to_string())?;
        if process.kill() {
            Ok(())
        } else {
            Err("Windows refused to end that process (it may need admin rights).".to_string())
        }
    })
    .await
    .map_err(|e| format!("Task join error: {}", e))?
}

// ---------------------------------------------------------------------------
// Sampling

/// How many processes each GPU card lists as its top users.
const GPU_TOP: usize = 8;

struct Sampler {
    sys: System,
    disks: Disks,
    networks: Networks,
    nvml: Option<nvml_wrapper::Nvml>,
    #[cfg(target_os = "windows")]
    win_gpu: Option<win_gpu::WinGpu>,
    #[cfg(target_os = "windows")]
    win_cpu: Option<win_cpu::WinCpu>,
    last: Instant,
    last_processes: Instant,
    tick: u32,
    cpu_name: String,
    physical_cores: Option<usize>,
}

/// GPU use of one process, from Windows' counters (any GPU brand).
#[derive(Default, Clone)]
pub struct ProcGpu {
    /// Busiest engine, as a percent, on the busiest GPU (Task Manager's "GPU" column).
    pub usage: f32,
    /// Dedicated GPU memory across all GPUs.
    pub vram: u64,
    /// Per GPU (by LUID): (usage %, dedicated memory).
    pub per_gpu: HashMap<String, (f32, u64)>,
}

impl Sampler {
    fn new() -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        sys.refresh_cpu_frequency();
        let cpu_name = sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default();
        let nvml = nvml_wrapper::Nvml::init().ok();
        Sampler {
            sys,
            disks: Disks::new_with_refreshed_list(),
            networks: Networks::new_with_refreshed_list(),
            #[cfg(target_os = "windows")]
            win_gpu: win_gpu::WinGpu::new(nvml.is_some()),
            #[cfg(target_os = "windows")]
            win_cpu: win_cpu::WinCpu::new(),
            nvml,
            last: Instant::now(),
            last_processes: Instant::now(),
            tick: 0,
            cpu_name,
            physical_cores: System::physical_core_count(),
        }
    }

    fn process_name(&self, pid: u32) -> String {
        self.sys
            .process(sysinfo::Pid::from_u32(pid))
            .map(|p| p.name().to_string_lossy().to_string())
            .unwrap_or_else(|| format!("PID {}", pid))
    }

    fn sample(&mut self) -> Sample {
        let elapsed = self.last.elapsed().as_secs_f64().max(0.001);
        self.last = Instant::now();
        let per_sec = |bytes: u64| (bytes as f64 / elapsed) as u64;

        // CPU
        #[cfg(target_os = "windows")]
        let utilization = self.win_cpu.as_mut().and_then(|c| c.sample());
        #[cfg(not(target_os = "windows"))]
        let utilization: Option<(f32, Vec<f32>)> = None;
        if utilization.is_none() {
            self.sys.refresh_cpu_usage();
        }
        if self.tick % 5 == 0 {
            self.sys.refresh_cpu_frequency();
        }
        let cpus = self.sys.cpus();
        let freq = if cpus.is_empty() {
            0
        } else {
            cpus.iter().map(|c| c.frequency()).sum::<u64>() / cpus.len() as u64
        };
        let (usage, per_core) = utilization.unwrap_or_else(|| {
            (
                self.sys.global_cpu_usage(),
                cpus.iter().map(|c| c.cpu_usage()).collect(),
            )
        });
        let cpu = CpuInfo {
            name: self.cpu_name.clone(),
            physical_cores: self.physical_cores,
            logical_cores: cpus.len(),
            usage,
            per_core,
            freq_mhz: freq,
        };

        // Memory
        self.sys.refresh_memory();
        let memory = MemInfo {
            total: self.sys.total_memory(),
            used: self.sys.used_memory(),
            swap_total: self.sys.total_swap(),
            swap_used: self.sys.used_swap(),
        };

        // Disks (the list is re-read now and then, for drives plugged in later)
        self.disks.refresh(self.tick % 10 == 0);
        let disks = self
            .disks
            .list()
            .iter()
            .map(|d| {
                let usage = d.usage();
                DiskInfo {
                    name: d.name().to_string_lossy().to_string(),
                    mount: d.mount_point().to_string_lossy().to_string(),
                    total: d.total_space(),
                    available: d.available_space(),
                    kind: format!("{:?}", d.kind()),
                    removable: d.is_removable(),
                    read_bps: per_sec(usage.read_bytes),
                    write_bps: per_sec(usage.written_bytes),
                }
            })
            .collect();

        // Network
        self.networks.refresh(self.tick % 10 == 0);
        let mut interfaces: Vec<NetInterface> = self
            .networks
            .list()
            .iter()
            .filter(|(name, data)| {
                !name.to_lowercase().contains("loopback")
                    && (data.total_received() > 0 || data.total_transmitted() > 0)
            })
            .map(|(name, data)| NetInterface {
                name: name.clone(),
                rx_bps: per_sec(data.received()),
                tx_bps: per_sec(data.transmitted()),
            })
            .collect();
        interfaces.sort_by(|a, b| (b.rx_bps + b.tx_bps).cmp(&(a.rx_bps + a.tx_bps)));
        let net = NetInfo {
            rx_bps: interfaces.iter().map(|i| i.rx_bps).sum(),
            tx_bps: interfaces.iter().map(|i| i.tx_bps).sum(),
            interfaces,
        };

        // Processes (refreshed every other tick; names are also needed for GPU users)
        let refresh_processes = self.tick % PROCESS_EVERY == 0;
        let proc_elapsed = self.last_processes.elapsed().as_secs_f64().max(0.001);
        if refresh_processes {
            self.sys.refresh_processes_specifics(
                ProcessesToUpdate::All,
                true,
                ProcessRefreshKind::nothing()
                    .with_cpu()
                    .with_memory()
                    .with_disk_usage(),
            );
            self.last_processes = Instant::now();
        }

        // GPUs
        let mut gpus = Vec::new();
        #[allow(unused_mut)]
        let mut proc_gpu: HashMap<u32, ProcGpu> = HashMap::new();
        #[allow(unused_mut)]
        let mut nvidia_luids: Vec<(String, String)> = Vec::new();
        #[cfg(target_os = "windows")]
        if let Some(w) = &mut self.win_gpu {
            let s = w.sample();
            gpus.extend(s.adapters);
            proc_gpu = s.processes;
            nvidia_luids = w.nvidia_luids();
        }
        if let Some(nvml) = &self.nvml {
            // NVIDIA cards go first.
            let mut nv = nvidia_gpus(nvml, &nvidia_luids);
            nv.extend(gpus);
            gpus = nv;
        }
        // Each card's top users, by VRAM then by usage.
        for g in gpus.iter_mut() {
            let Some(luid) = g.luid.clone() else { continue };
            let mut users: Vec<GpuProc> = proc_gpu
                .iter()
                .filter_map(|(pid, p)| {
                    let (usage, vram) = *p.per_gpu.get(&luid)?;
                    (usage >= 0.5 || vram > 0).then(|| GpuProc {
                        pid: *pid,
                        name: String::new(),
                        usage,
                        vram,
                    })
                })
                .collect();
            users.sort_by(|a, b| {
                b.vram.cmp(&a.vram).then(
                    b.usage
                        .partial_cmp(&a.usage)
                        .unwrap_or(std::cmp::Ordering::Equal),
                )
            });
            users.truncate(GPU_TOP);
            for u in users.iter_mut() {
                u.name = self.process_name(u.pid);
            }
            g.top = users;
        }

        let processes = if refresh_processes {
            let cores = self.sys.cpus().len().max(1) as f32;
            Some(
                self.sys
                    .processes()
                    .values()
                    .filter(|p| p.pid().as_u32() != 0) // "System Idle Process"
                    .map(|p| {
                        let pid = p.pid().as_u32();
                        let disk = p.disk_usage();
                        let gpu = proc_gpu.get(&pid);
                        ProcInfo {
                            pid,
                            name: p.name().to_string_lossy().to_string(),
                            cpu: p.cpu_usage() / cores,
                            mem: p.memory(),
                            disk_bps: ((disk.read_bytes + disk.written_bytes) as f64 / proc_elapsed)
                                as u64,
                            gpu: gpu.map(|g| g.usage).unwrap_or(0.0),
                            vram: gpu.map(|g| g.vram).unwrap_or(0),
                        }
                    })
                    .collect(),
            )
        } else {
            None
        };

        self.tick = self.tick.wrapping_add(1);

        Sample {
            t: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            uptime_s: System::uptime(),
            cpu,
            memory,
            disks,
            net,
            gpus,
            processes,
        }
    }
}

/// `luids`: (name, LUID) of the NVIDIA adapters Windows knows, to link each NVML
/// device to the per-process counters.
fn nvidia_gpus(nvml: &nvml_wrapper::Nvml, luids: &[(String, String)]) -> Vec<GpuInfo> {
    use nvml_wrapper::enum_wrappers::device::{Clock, TemperatureSensor};
    let count = nvml.device_count().unwrap_or(0);
    let mut out = Vec::new();
    let mut used: Vec<bool> = vec![false; luids.len()];
    for i in 0..count {
        let Ok(d) = nvml.device_by_index(i) else {
            continue;
        };
        let name = d.name().unwrap_or_else(|_| "NVIDIA GPU".into());
        // Match by name first (several different cards), else the next unused one.
        let pick = luids
            .iter()
            .enumerate()
            .position(|(j, (n, _))| !used[j] && n.eq_ignore_ascii_case(&name))
            .or_else(|| used.iter().position(|u| !u));
        let luid = pick.map(|j| {
            used[j] = true;
            luids[j].1.clone()
        });
        let mem = d.memory_info().ok();
        out.push(GpuInfo {
            id: format!("nvidia-{}", i),
            name,
            source: "nvidia".into(),
            luid,
            usage: d.utilization_rates().ok().map(|u| u.gpu as f32),
            temp_c: d.temperature(TemperatureSensor::Gpu).ok(),
            mem_used: mem.as_ref().map(|m| m.used),
            mem_total: mem.as_ref().map(|m| m.total),
            shared_used: None,
            power_w: d.power_usage().ok().map(|mw| mw as f32 / 1000.0),
            power_limit_w: d.enforced_power_limit().ok().map(|mw| mw as f32 / 1000.0),
            clock_mhz: d.clock_info(Clock::Graphics).ok(),
            mem_clock_mhz: d.clock_info(Clock::Memory).ok(),
            fan_pct: d.fan_speed(0).ok(),
            top: Vec::new(),
        });
    }
    out
}

fn sampler_loop(app: AppHandle) {
    let mut sampler: Option<Sampler> = None;
    loop {
        let labels: Vec<String> = {
            let mut s = shared().lock().unwrap();
            // Drop windows that were closed without unsubscribing.
            s.subscribers
                .retain(|l| app.get_webview_window(l).is_some());
            s.subscribers.iter().cloned().collect()
        };

        if labels.is_empty() {
            // Nobody is looking: do nothing (keep the sampler so CPU baselines stay valid).
            std::thread::sleep(Duration::from_millis(500));
            continue;
        }

        let started = Instant::now();
        let sampler = sampler.get_or_insert_with(Sampler::new);
        let sample = sampler.sample();

        {
            let mut s = shared().lock().unwrap();
            let mut light = sample.clone();
            light.processes = None;
            s.history.push_back(light);
            while s.history.len() > HISTORY {
                s.history.pop_front();
            }
        }
        for label in &labels {
            let _ = app.emit_to(label.as_str(), EVENT, &sample);
        }

        std::thread::sleep(TICK.saturating_sub(started.elapsed()));
    }
}

// ---------------------------------------------------------------------------
// CPU usage through Windows performance counters

/// Reads "% Processor Utility", the counter behind Task Manager's CPU graph. It counts
/// work done relative to the CPU's base speed, so boosting makes it higher than the
/// share of time spent busy.
///
/// `sysinfo` is not used for this because it treats a failed counter read as 0% idle,
/// so one bad read draws a 100% spike. Here a failed read keeps the previous value.
#[cfg(target_os = "windows")]
mod win_cpu {
    use std::collections::BTreeMap;
    use std::time::Duration;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW, PDH_HCOUNTER,
        PDH_HQUERY,
    };

    /// The latest good value of each counter instance.
    #[derive(Default)]
    struct Readings {
        total: Option<f32>,
        /// By (processor group, thread), so thread 10 sorts after thread 9.
        threads: BTreeMap<(u32, u32), f32>,
    }

    impl Readings {
        /// Instance names are "_Total", "0,_Total" (one group's total) and "0,5" (a thread).
        /// Instances that failed this round are absent and keep their last value.
        fn update(&mut self, items: Vec<(String, f64)>) {
            for (instance, value) in items {
                let value = value.clamp(0.0, 100.0) as f32;
                if instance.eq_ignore_ascii_case("_total") {
                    self.total = Some(value);
                } else if let Some((group, thread)) = instance.split_once(',') {
                    if let (Ok(group), Ok(thread)) = (group.parse(), thread.parse()) {
                        self.threads.insert((group, thread), value);
                    }
                }
            }
        }

        fn current(&self) -> Option<(f32, Vec<f32>)> {
            Some((self.total?, self.threads.values().copied().collect()))
        }
    }

    pub struct WinCpu {
        query: PDH_HQUERY,
        utility: PDH_HCOUNTER,
        readings: Readings,
    }

    impl Drop for WinCpu {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    impl WinCpu {
        pub fn new() -> Option<Self> {
            unsafe {
                let mut query = PDH_HQUERY::default();
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                    return None;
                }
                let mut utility = PDH_HCOUNTER::default();
                let path = HSTRING::from(r"\Processor Information(*)\% Processor Utility");
                if PdhAddEnglishCounterW(query, &path, 0, &mut utility) != 0 {
                    PdhCloseQuery(query);
                    return None;
                }
                // Utilization is a rate: the first sample needs an earlier collection,
                // long enough before it to give a sensible number.
                PdhCollectQueryData(query);
                std::thread::sleep(Duration::from_millis(200));
                Some(WinCpu {
                    query,
                    utility,
                    readings: Readings::default(),
                })
            }
        }

        /// (overall %, % per thread); `None` until the counter has given a good total.
        pub fn sample(&mut self) -> Option<(f32, Vec<f32>)> {
            if unsafe { PdhCollectQueryData(self.query) } == 0 {
                self.readings
                    .update(super::win_gpu::read_array(self.utility, false));
            }
            self.readings.current()
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn items(list: &[(&str, f64)]) -> Vec<(String, f64)> {
            list.iter().map(|(n, v)| (n.to_string(), *v)).collect()
        }

        #[test]
        fn threads_are_in_numeric_order_and_group_totals_are_ignored() {
            let mut r = Readings::default();
            r.update(items(&[
                ("0,0", 1.0),
                ("0,1", 2.0),
                ("0,10", 11.0),
                ("0,2", 3.0),
                ("0,_total", 50.0),
                ("_total", 9.0),
            ]));
            assert_eq!(r.current(), Some((9.0, vec![1.0, 2.0, 3.0, 11.0])));
        }

        #[test]
        fn a_failed_read_keeps_the_last_values() {
            let mut r = Readings::default();
            r.update(items(&[("_Total", 9.0), ("0,0", 8.0), ("0,1", 10.0)]));
            r.update(vec![]);
            assert_eq!(r.current(), Some((9.0, vec![8.0, 10.0])));
            r.update(items(&[("0,1", 20.0)]));
            assert_eq!(r.current(), Some((9.0, vec![8.0, 20.0])));
        }

        #[test]
        fn no_total_means_no_reading_yet() {
            let mut r = Readings::default();
            r.update(items(&[("0,0", 8.0)]));
            assert_eq!(r.current(), None);
        }

        #[test]
        fn values_stay_within_0_to_100() {
            let mut r = Readings::default();
            r.update(items(&[("_total", 140.0), ("0,0", -3.0)]));
            assert_eq!(r.current(), Some((100.0, vec![0.0])));
        }

        /// Reads the real counters: `cargo test live_counter -- --ignored --nocapture`
        #[test]
        #[ignore]
        fn live_counter() {
            let mut cpu = WinCpu::new().expect("counter available");
            for _ in 0..8 {
                std::thread::sleep(Duration::from_secs(1));
                let (total, threads) = cpu.sample().expect("a reading");
                println!("{total:5.1}  {} threads", threads.len());
                assert!(!threads.is_empty());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// GPUs through Windows performance counters (any vendor)

#[cfg(target_os = "windows")]
mod win_gpu {
    use super::{GpuInfo, ProcGpu};
    use std::collections::HashMap;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
    };
    use windows::Win32::System::Performance::{
        PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
        PdhOpenQueryW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_FMT_LARGE, PDH_HCOUNTER,
        PDH_HQUERY,
    };

    const PDH_MORE_DATA: u32 = 0x800007D2;
    const VENDOR_NVIDIA: u32 = 0x10DE;
    const VENDOR_MICROSOFT: u32 = 0x1414; // "Microsoft Basic Render Driver"

    struct Adapter {
        /// "luid_0x00000000_0x0000abcd", lowercased, as in the counter instance names.
        luid: String,
        name: String,
        vendor: u32,
        dedicated_total: u64,
        /// false for NVIDIA cards when NVML reports them in more detail.
        report: bool,
    }

    pub struct WinSample {
        /// Cards to show (those NVML doesn't cover).
        pub adapters: Vec<GpuInfo>,
        /// Per process ID.
        pub processes: HashMap<u32, ProcGpu>,
    }

    pub struct WinGpu {
        query: PDH_HQUERY,
        engine: PDH_HCOUNTER,
        dedicated: PDH_HCOUNTER,
        shared: PDH_HCOUNTER,
        process_memory: PDH_HCOUNTER,
        adapters: Vec<Adapter>,
    }

    impl Drop for WinGpu {
        fn drop(&mut self) {
            unsafe {
                PdhCloseQuery(self.query);
            }
        }
    }

    impl WinGpu {
        /// `nvml_present`: NVML already reports NVIDIA cards in more detail, so they're
        /// only used here for per-process numbers.
        pub fn new(nvml_present: bool) -> Option<Self> {
            let adapters = list_adapters(nvml_present);
            if adapters.is_empty() {
                return None;
            }
            unsafe {
                let mut query = PDH_HQUERY::default();
                if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                    return None;
                }
                let add = |path: &str| -> Option<PDH_HCOUNTER> {
                    let mut c = PDH_HCOUNTER::default();
                    let p = HSTRING::from(path);
                    (PdhAddEnglishCounterW(query, &p, 0, &mut c) == 0).then_some(c)
                };
                let (Some(engine), Some(dedicated), Some(shared), Some(process_memory)) = (
                    add(r"\GPU Engine(*)\Utilization Percentage"),
                    add(r"\GPU Adapter Memory(*)\Dedicated Usage"),
                    add(r"\GPU Adapter Memory(*)\Shared Usage"),
                    add(r"\GPU Process Memory(*)\Dedicated Usage"),
                ) else {
                    PdhCloseQuery(query);
                    return None;
                };
                // Utilization is a rate: it needs a first collection to compare against.
                PdhCollectQueryData(query);
                Some(WinGpu {
                    query,
                    engine,
                    dedicated,
                    shared,
                    process_memory,
                    adapters,
                })
            }
        }

        /// (name, LUID) of each NVIDIA adapter, in Windows' order.
        pub fn nvidia_luids(&self) -> Vec<(String, String)> {
            self.adapters
                .iter()
                .filter(|a| a.vendor == VENDOR_NVIDIA)
                .map(|a| (a.name.clone(), a.luid.clone()))
                .collect()
        }

        pub fn sample(&mut self) -> WinSample {
            let mut out = WinSample {
                adapters: vec![],
                processes: HashMap::new(),
            };
            unsafe {
                if PdhCollectQueryData(self.query) != 0 {
                    return out;
                }
            }

            // Engine utilization: per (process, adapter, engine type) → add up the
            // engines of each type, then take the busiest type, as Task Manager does.
            let mut per_proc_engine: HashMap<(u32, String, String), f64> = HashMap::new();
            let mut per_adapter_engine: HashMap<(String, String), f64> = HashMap::new();
            for (instance, value) in read_array(self.engine, false) {
                let Some(luid) = luid_of(&instance) else {
                    continue;
                };
                let engtype = instance.split("_engtype_").nth(1).unwrap_or("").to_string();
                *per_adapter_engine
                    .entry((luid.clone(), engtype.clone()))
                    .or_insert(0.0) += value;
                if let Some(pid) = pid_of(&instance) {
                    *per_proc_engine.entry((pid, luid, engtype)).or_insert(0.0) += value;
                }
            }
            let mut adapter_usage: HashMap<String, f64> = HashMap::new();
            for ((luid, _), v) in per_adapter_engine {
                let e = adapter_usage.entry(luid).or_insert(0.0);
                *e = e.max(v);
            }
            for ((pid, luid, _), v) in per_proc_engine {
                let p = out.processes.entry(pid).or_default();
                let slot = p.per_gpu.entry(luid).or_insert((0.0, 0));
                slot.0 = slot.0.max(v.min(100.0) as f32);
            }

            // Dedicated memory per process ("pid_123_luid_..._phys_0").
            for (instance, value) in read_array(self.process_memory, true) {
                let (Some(pid), Some(luid)) = (pid_of(&instance), luid_of(&instance)) else {
                    continue;
                };
                let p = out.processes.entry(pid).or_default();
                p.per_gpu.entry(luid).or_insert((0.0, 0)).1 += value as u64;
            }
            for p in out.processes.values_mut() {
                p.usage = p.per_gpu.values().map(|(u, _)| *u).fold(0.0, f32::max);
                p.vram = p.per_gpu.values().map(|(_, m)| *m).sum();
            }
            out.processes.retain(|_, p| p.usage > 0.0 || p.vram > 0);

            let sum_by_luid = |items: Vec<(String, f64)>| {
                let mut m: HashMap<String, u64> = HashMap::new();
                for (instance, v) in items {
                    if let Some(l) = luid_of(&instance) {
                        *m.entry(l).or_insert(0) += v as u64;
                    }
                }
                m
            };
            let dedicated = sum_by_luid(read_array(self.dedicated, true));
            let shared = sum_by_luid(read_array(self.shared, true));

            out.adapters = self
                .adapters
                .iter()
                .filter(|a| a.report)
                .map(|a| GpuInfo {
                    id: a.luid.clone(),
                    name: a.name.clone(),
                    source: "windows".into(),
                    luid: Some(a.luid.clone()),
                    usage: Some(
                        adapter_usage
                            .get(&a.luid)
                            .copied()
                            .unwrap_or(0.0)
                            .min(100.0) as f32,
                    ),
                    mem_used: dedicated
                        .get(&a.luid)
                        .copied()
                        .filter(|_| a.dedicated_total > 0),
                    mem_total: (a.dedicated_total > 0).then_some(a.dedicated_total),
                    shared_used: shared.get(&a.luid).copied(),
                    ..Default::default()
                })
                .collect();
            out
        }
    }

    /// "pid_123_luid_0x00000000_0x0000ABCD_phys_0_eng_0_engtype_3D" → "luid_0x00000000_0x0000abcd"
    fn luid_of(instance: &str) -> Option<String> {
        let lower = instance.to_lowercase();
        let start = lower.find("luid_")?;
        // luid_0x________ _0x________ = 5 + 10 + 1 + 10 characters
        lower.get(start..start + 26).map(|s| s.to_string())
    }

    /// "pid_123_luid_..." → 123
    fn pid_of(instance: &str) -> Option<u32> {
        let rest = instance.strip_prefix("pid_")?;
        let end = rest.find('_')?;
        rest[..end].parse().ok()
    }

    /// Each instance's value, leaving out instances whose read failed.
    pub(super) fn read_array(counter: PDH_HCOUNTER, large: bool) -> Vec<(String, f64)> {
        let format = if large { PDH_FMT_LARGE } else { PDH_FMT_DOUBLE };
        unsafe {
            let mut size: u32 = 0;
            let mut count: u32 = 0;
            let status = PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, None);
            if status != PDH_MORE_DATA || size == 0 {
                return vec![];
            }
            // The buffer holds the items followed by their name strings.
            let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
                Vec::with_capacity(size as usize / item_size + 1);
            let status = PdhGetFormattedCounterArrayW(
                counter,
                format,
                &mut size,
                &mut count,
                Some(buf.as_mut_ptr()),
            );
            if status != 0 {
                return vec![];
            }
            buf.set_len(count as usize);
            buf.iter()
                .filter(|item| item.FmtValue.CStatus == 0)
                .map(|item| {
                    let name = item.szName.to_string().unwrap_or_default();
                    let value = if large {
                        item.FmtValue.Anonymous.largeValue as f64
                    } else {
                        item.FmtValue.Anonymous.doubleValue
                    };
                    (name, value)
                })
                .collect()
        }
    }

    fn list_adapters(nvml_present: bool) -> Vec<Adapter> {
        let mut out = Vec::new();
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return out;
            };
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0
                    || desc.VendorId == VENDOR_MICROSOFT
                {
                    continue;
                }
                let len = desc
                    .Description
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..len])
                    .trim()
                    .to_string();
                let luid = format!(
                    "luid_0x{:08x}_0x{:08x}",
                    desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
                );
                // The same physical GPU can be listed once per output; keep one.
                if out.iter().any(|a: &Adapter| a.luid == luid) {
                    continue;
                }
                out.push(Adapter {
                    luid,
                    name,
                    vendor: desc.VendorId,
                    dedicated_total: desc.DedicatedVideoMemory as u64,
                    report: !(nvml_present && desc.VendorId == VENDOR_NVIDIA),
                });
            }
        }
        out
    }
}
