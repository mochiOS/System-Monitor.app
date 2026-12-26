use appcore::localization::Language;
use std::io;

// Keep session-scoped POSIX queries off the paint thread. Only one batch
// can be in flight. Missing, stale or inaccessible entries stay at the top level.
#[cfg(target_os = "mochios")]
fn resolve_parents(rows: &mut [ProcessInfo]) {
    use mochios_posix_client::{Client, SyscallEndpointTransport};
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock, mpsc};
    type Batch = Vec<(u64, String)>;
    static WORKER: OnceLock<Option<mpsc::SyncSender<Batch>>> = OnceLock::new();
    static CACHE: Mutex<Option<HashMap<u64, (String, u64)>>> = Mutex::new(None);
    let worker = WORKER.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<Batch>(0);
        std::thread::Builder::new()
            .spawn(move || {
                let Ok(endpoint) = SyscallEndpointTransport::from_launch_context() else {
                    return;
                };
                let client = Client::new(endpoint);
                for batch in rx {
                    let parents = batch
                        .into_iter()
                        .filter_map(|(pid, name)| {
                            let info = client.process_info(pid.try_into().ok()?).ok()?;
                            (info.process_id == pid && info.parent_id != 0)
                                .then_some((pid, (name, info.parent_id)))
                        })
                        .collect();
                    if let Ok(mut cache) = CACHE.lock() {
                        *cache = Some(parents);
                    }
                }
            })
            .ok()?;
        Some(tx)
    });
    if let Some(tx) = worker {
        let _ = tx.try_send(rows.iter().map(|r| (r.pid, r.name.clone())).collect());
    }
    if let Ok(cache) = CACHE.try_lock() {
        if let Some(cache) = cache.as_ref() {
            for row in rows {
                row.parent = cache
                    .get(&row.pid)
                    .filter(|(name, _)| name == &row.name)
                    .map(|(_, pid)| *pid);
            }
        }
    }
}

pub fn cpu_percent(ticks: u64, elapsed: f32, capacity: f32) -> f32 {
    if elapsed <= 0. || capacity <= 0. {
        return 0.;
    }
    (ticks as f32 * 100.0 / (capacity * elapsed)).clamp(0., 100.)
}

#[test]
fn cpu_share_uses_whole_machine_capacity() {
    let capacity = 4.0 * 500.0;
    assert_eq!(cpu_percent(500, 1., capacity), 25.);
    assert_eq!(cpu_percent(2000, 1., capacity), 100.);
    assert_eq!(cpu_percent(2001, 1., capacity), 100.);
    assert_eq!(cpu_percent(500, 0., capacity), 0.);
}

pub fn capacity() -> f32 {
    #[cfg(target_os = "mochios")]
    {
        use mochi_user_syscall as syscall;
        let mut info = syscall::ProcessorInfo::default();
        let ok = syscall::call2(
            syscall::SyscallNumber::ProcessorDescribe,
            (&mut info as *mut syscall::ProcessorInfo) as u64,
            std::mem::size_of_val(&info) as u64,
        )
        .is_ok();
        let cores = if ok && info.reserved == [0; 2] {
            info.online.max(1)
        } else {
            1
        };
        500.0 * cores as f32
    }
    #[cfg(not(target_os = "mochios"))]
    {
        static HZ: std::sync::OnceLock<f32> = std::sync::OnceLock::new();
        let hz = HZ.get_or_init(|| {
            std::process::Command::new("getconf")
                .arg("CLK_TCK")
                .output()
                .ok()
                .and_then(|o| String::from_utf8(o.stdout).ok()?.trim().parse().ok())
                .filter(|&v| v > 0.)
                .unwrap_or(100.)
        });
        *hz * std::thread::available_parallelism().map_or(1, usize::from) as f32
    }
}

pub const RECORD_SIZE: usize = 104;
#[cfg(target_os = "mochios")]
const MAX_RECORDS: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessState {
    Running,
    Sleeping,
    Zombie,
    Unknown(u64),
}

impl ProcessState {
    pub const fn label(self, language: Language) -> &'static str {
        match self {
            Self::Running => language.text("Running", "稼働中"),
            Self::Sleeping => language.text("Sleeping", "待機中"),
            Self::Zombie => language.text("Zombie", "回収待ち"),
            Self::Unknown(_) => language.text("Unknown", "不明"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ProcessInfo {
    pub pid: u64,
    pub parent: Option<u64>,
    pub depth: usize,
    pub has_children: bool,
    pub name: String,
    pub state: ProcessState,
    pub cpu_ticks: u64,
    pub cpu_percent: f32,
    pub memory_bytes: u64,
    pub thread_count: u64,
}

pub fn decode_records(bytes: &[u8], count: usize) -> Vec<ProcessInfo> {
    let mut processes = bytes
        .chunks_exact(RECORD_SIZE)
        .take(count)
        .filter_map(|record| {
            let pid = u64::from_ne_bytes(record[0..8].try_into().ok()?);
            if pid == 0 {
                return None;
            }
            let raw_state = u64::from_ne_bytes(record[16..24].try_into().ok()?);
            let cpu_ticks = u64::from_ne_bytes(record[24..32].try_into().ok()?);
            let memory_bytes = u64::from_ne_bytes(record[32..40].try_into().ok()?);
            let thread_count = u64::from_ne_bytes(record[40..48].try_into().ok()?);
            let name_end = record[48..]
                .iter()
                .position(|byte| *byte == 0)
                .unwrap_or(56);
            let name = String::from_utf8_lossy(&record[48..48 + name_end]).into_owned();
            Some(ProcessInfo {
                pid,
                parent: None,
                depth: 0,
                has_children: false,
                name: if name.is_empty() {
                    format!("Process {pid}")
                } else {
                    name
                },
                state: match raw_state {
                    1 => ProcessState::Running,
                    3 => ProcessState::Sleeping,
                    4 => ProcessState::Zombie,
                    other => ProcessState::Unknown(other),
                },
                cpu_ticks,
                cpu_percent: 0.0,
                memory_bytes,
                thread_count,
            })
        })
        .collect::<Vec<_>>();
    processes.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then(left.pid.cmp(&right.pid))
    });
    processes
}

#[cfg(target_os = "mochios")]
fn inspection_error(error: mochi_user_syscall::SysError) -> io::Error {
    use mochi_user_syscall::NativeError;
    match error.native_error() {
        Some(NativeError::AccessDenied) => io::ErrorKind::PermissionDenied.into(),
        Some(NativeError::ResourceUnavailable) => io::ErrorKind::OutOfMemory.into(),
        _ => io::Error::from_raw_os_error(error.errno().unwrap_or(5).min(i32::MAX as u64) as i32),
    }
}

#[cfg(target_os = "mochios")]
pub fn snapshot() -> io::Result<Vec<ProcessInfo>> {
    use mochi_user_syscall as syscall;

    let mut records = vec![0u8; RECORD_SIZE * MAX_RECORDS];
    let count = syscall::call2(
        syscall::SyscallNumber::ListProcesses,
        records.as_mut_ptr() as u64,
        records.len() as u64,
    )
    .map_err(inspection_error)?;
    let mut rows = decode_records(&records, (count as usize).min(MAX_RECORDS));
    resolve_parents(&mut rows);
    Ok(rows)
}

#[cfg(not(target_os = "mochios"))]
pub fn snapshot() -> io::Result<Vec<ProcessInfo>> {
    let mut processes = Vec::new();
    for entry in std::fs::read_dir("/proc")? {
        let entry = entry?;
        let Some(pid) = entry.file_name().to_string_lossy().parse::<u64>().ok() else {
            continue;
        };
        let status = match std::fs::read_to_string(entry.path().join("status")) {
            Ok(status) => status,
            Err(_) => continue,
        };
        let field = |key: &str| {
            status
                .lines()
                .find_map(|line| line.strip_prefix(key))
                .map(str::trim)
        };
        let name = field("Name:").unwrap_or("Process").to_owned();
        let state = match field("State:").and_then(|value| value.chars().next()) {
            Some('R') => ProcessState::Running,
            Some('Z' | 'X') => ProcessState::Zombie,
            Some(_) => ProcessState::Sleeping,
            None => ProcessState::Unknown(0),
        };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some((_, fields)) = stat.rsplit_once(") ") else {
            continue;
        };
        let mut times = fields.split_whitespace().skip(11);
        let (Some(user), Some(system)) = (times.next(), times.next()) else {
            continue;
        };
        let (Ok(user), Ok(system)) = (user.parse::<u64>(), system.parse::<u64>()) else {
            continue;
        };
        let ticks = user.saturating_add(system);
        processes.push(ProcessInfo {
            pid,
            name,
            state,
            parent: field("PPid:")
                .and_then(|s| s.parse().ok())
                .filter(|&id| id != 0),
            depth: 0,
            has_children: false,
            cpu_ticks: ticks,
            cpu_percent: 0.0,
            memory_bytes: field("VmSize:")
                .and_then(|value| value.split_whitespace().next())
                .and_then(|value| value.parse::<u64>().ok())
                .unwrap_or(0)
                .saturating_mul(1024),
            thread_count: field("Threads:")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0),
        });
    }
    processes.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then(left.pid.cmp(&right.pid))
    });
    Ok(processes)
}

#[cfg(target_os = "mochios")]
pub fn uptime_seconds() -> Option<u64> {
    use mochi_user_syscall as syscall;

    let mut instant = syscall::ClockInstant::default();
    syscall::call2(
        syscall::SyscallNumber::ClockRead,
        syscall::ClockId::Monotonic as u64,
        (&mut instant as *mut syscall::ClockInstant) as u64,
    )
    .ok()?;
    (instant.nanoseconds < 1_000_000_000 && instant.reserved == 0).then_some(instant.seconds)
}

#[cfg(not(target_os = "mochios"))]
pub fn uptime_seconds() -> Option<u64> {
    std::fs::read_to_string("/proc/uptime")
        .ok()?
        .split_whitespace()
        .next()?
        .split('.')
        .next()?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_kernel_process_record() {
        let mut record = [0u8; RECORD_SIZE];
        record[0..8].copy_from_slice(&42u64.to_ne_bytes());
        record[16..24].copy_from_slice(&3u64.to_ne_bytes());
        record[24..32].copy_from_slice(&250u64.to_ne_bytes());
        record[32..40].copy_from_slice(&8_388_608u64.to_ne_bytes());
        record[40..48].copy_from_slice(&3u64.to_ne_bytes());
        record[48..54].copy_from_slice(b"editor");

        assert_eq!(
            decode_records(&record, 1),
            vec![ProcessInfo {
                pid: 42,
                parent: None,
                depth: 0,
                has_children: false,
                name: "editor".to_owned(),
                state: ProcessState::Sleeping,
                cpu_ticks: 250,
                cpu_percent: 0.0,
                memory_bytes: 8_388_608,
                thread_count: 3,
            }]
        );
    }

    #[test]
    fn ignores_zero_pid_and_sorts_by_name() {
        let mut records = [0u8; RECORD_SIZE * 3];
        records[0..8].copy_from_slice(&2u64.to_ne_bytes());
        records[16..24].copy_from_slice(&1u64.to_ne_bytes());
        records[48..52].copy_from_slice(b"Zulu");
        records[RECORD_SIZE..RECORD_SIZE + 8].copy_from_slice(&1u64.to_ne_bytes());
        records[RECORD_SIZE + 16..RECORD_SIZE + 24].copy_from_slice(&1u64.to_ne_bytes());
        records[RECORD_SIZE + 48..RECORD_SIZE + 53].copy_from_slice(b"alpha");

        let decoded = decode_records(&records, 3);
        assert_eq!(
            decoded.iter().map(|item| item.pid).collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
