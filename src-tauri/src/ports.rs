//! Which programs are listening on which TCP ports, for the System Monitor, and ending them.

use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Pid, Process, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Windows' own programs. It stops working, or restarts, without some of them.
const WINDOWS: [&str; 10] = [
    "system", "svchost.exe", "lsass.exe", "wininit.exe", "services.exe", "csrss.exe", "smss.exe", "winlogon.exe", "spoolsv.exe",
    "registry",
];
/// These listen for every container, so ending one would stop all of Docker.
const DOCKER: [&str; 3] = ["com.docker.backend.exe", "com.docker.proxy.exe", "vpnkit.exe"];
/// Does the same for everything that runs in WSL, and for some of Docker's containers.
const WSL: &str = "wslrelay.exe";

/// A listening socket.
#[derive(Debug, Clone, PartialEq)]
struct Listener {
    port: u16,
    address: IpAddr,
    pid: u32,
}

#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Owner {
    /// Can be ended.
    Program,
    /// Can be stopped.
    Container,
    /// Docker itself, or a program in WSL that Windows doesn't know the name of.
    Docker,
    Wsl,
    Windows,
    /// This app.
    Own,
    /// It has ended, but something it started still holds the port.
    Gone,
}

#[derive(Serialize, Debug, Clone)]
pub struct OpenPort {
    port: u16,
    addresses: Vec<String>,
    /// Whether other computers could reach it, if the firewall lets them.
    network: bool,
    owner: Owner,
    /// Of the program or the container.
    name: String,
    pid: u32,
    /// In seconds since 1970. With the PID it says for sure which process it is.
    started: u64,
    path: Option<String>,
    /// What came after the program's name when it was started.
    arguments: String,
    /// The folder it was started in.
    folder: Option<String>,
    container: Option<String>,
}

#[tauri::command]
pub async fn ports_list() -> Result<Vec<OpenPort>, String> {
    tauri::async_runtime::spawn_blocking(list).await.map_err(|e| e.to_string())?
}

fn list() -> Result<Vec<OpenPort>, String> {
    let listeners = read_listeners()?;
    let pids: Vec<Pid> = listeners.iter().map(|l| Pid::from_u32(l.pid)).collect::<HashSet<_>>().into_iter().collect();
    let mut sys = System::new();
    sys.refresh_processes_specifics(
        ProcessesToUpdate::Some(&pids),
        true,
        ProcessRefreshKind::nothing()
            .with_exe(UpdateKind::Always)
            .with_cmd(UpdateKind::Always)
            .with_cwd(UpdateKind::Always),
    );
    let mut ports: Vec<OpenPort> = group(listeners).into_iter().map(|((port, pid), addresses)| describe(port, pid, &addresses, &sys)).collect();

    let forwarded: Vec<u16> = ports.iter().filter(|p| matches!(p.owner, Owner::Docker | Owner::Wsl)).map(|p| p.port).collect();
    if !forwarded.is_empty() {
        name_containers(&mut ports, &containers(&forwarded));
    }
    Ok(ports)
}

/// One program often listens on several addresses for the same port.
fn group(listeners: Vec<Listener>) -> BTreeMap<(u16, u32), Vec<IpAddr>> {
    let mut groups: BTreeMap<(u16, u32), Vec<IpAddr>> = BTreeMap::new();
    for l in listeners {
        let addresses = groups.entry((l.port, l.pid)).or_default();
        if !addresses.contains(&l.address) {
            addresses.push(l.address);
        }
    }
    groups
}

fn describe(port: u16, pid: u32, addresses: &[IpAddr], sys: &System) -> OpenPort {
    let process = sys.process(Pid::from_u32(pid));
    let name = process.map(|p| p.name().to_string_lossy().to_string()).unwrap_or_default();
    let path = process.and_then(|p| p.exe()).map(|p| p.to_string_lossy().to_string()).filter(|p| !p.is_empty());
    let arguments: Vec<String> =
        process.map(|p| p.cmd().iter().skip(1).map(|a| a.to_string_lossy().to_string()).collect()).unwrap_or_default();
    OpenPort {
        port,
        addresses: addresses.iter().map(|a| a.to_string()).collect(),
        network: addresses.iter().any(|a| !a.is_loopback()),
        owner: owner_of(pid, process.map(|_| name.as_str())),
        name,
        pid,
        started: process.map(Process::start_time).unwrap_or(0),
        path,
        arguments: arguments.join(" "),
        folder: process
            .and_then(|p| p.cwd())
            .map(|f| f.to_string_lossy().trim_end_matches('\\').to_string())
            // Where everything starts that isn't started in a folder of its own.
            .filter(|f| !f.is_empty() && !f.to_lowercase().starts_with("c:\\windows")),
        container: None,
    }
}

fn owner_of(pid: u32, name: Option<&str>) -> Owner {
    let name = name.map(str::to_lowercase);
    match name.as_deref() {
        _ if pid == std::process::id() => Owner::Own,
        _ if pid <= 4 => Owner::Windows,
        None => Owner::Gone,
        Some(name) if WINDOWS.contains(&name) => Owner::Windows,
        Some(name) if DOCKER.contains(&name) => Owner::Docker,
        Some(WSL) => Owner::Wsl,
        Some(_) => Owner::Program,
    }
}

/// (port, container's ID, its name)
type ContainerPort = (u16, String, String);

/// The containers behind ports. Asking Docker takes a moment, so it's only done again when
/// there are other ports, or after a while.
fn containers(forwarded: &[u16]) -> Vec<ContainerPort> {
    static LAST: Mutex<Option<(Instant, Vec<u16>, Vec<ContainerPort>)>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap();
    if let Some((at, ports, found)) = last.as_ref() {
        if ports == forwarded && at.elapsed() < Duration::from_secs(15) {
            return found.clone();
        }
    }
    let found = crate::docker::published_ports();
    *last = Some((Instant::now(), forwarded.to_vec(), found.clone()));
    found
}

fn name_containers(ports: &mut Vec<OpenPort>, containers: &[ContainerPort]) {
    for port in ports.iter_mut().filter(|p| matches!(p.owner, Owner::Docker | Owner::Wsl)) {
        if let Some((_, id, name)) = containers.iter().find(|(number, ..)| *number == port.port) {
            port.owner = Owner::Container;
            port.container = Some(id.clone());
            port.name = name.clone();
            (port.arguments, port.folder, port.path) = (String::new(), None, None);
        }
    }
    // Docker can listen with two programs for the same container.
    let mut seen: HashMap<u16, usize> = HashMap::new();
    let mut kept: Vec<OpenPort> = vec![];
    for port in ports.drain(..) {
        match seen.get(&port.port).filter(|_| port.owner == Owner::Container) {
            Some(&at) => {
                let first = &mut kept[at];
                first.network |= port.network;
                let more: Vec<String> = port.addresses.into_iter().filter(|a| !first.addresses.contains(a)).collect();
                first.addresses.extend(more);
            }
            None => {
                if port.owner == Owner::Container {
                    seen.insert(port.port, kept.len());
                }
                kept.push(port);
            }
        }
    }
    *ports = kept;
}

/// Ends the program that listens on a port, with the programs it started: those can hold on
/// to the port after it. Fails when it's no longer the one that was listed.
#[tauri::command]
pub async fn ports_kill(port: u16, pid: u32, started: u64) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || kill(port, pid, started)).await.map_err(|e| e.to_string())?
}

fn kill(port: u16, pid: u32, started: u64) -> Result<(), String> {
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let process = sys.process(Pid::from_u32(pid)).filter(|p| p.start_time() == started);
    let is_listening = read_listeners()?.iter().any(|l| l.port == port && l.pid == pid);
    let Some(process) = process.filter(|_| is_listening) else {
        return Err(format!("It isn't listening on port {port} anymore."));
    };
    let name = process.name().to_string_lossy().to_string();
    if owner_of(pid, Some(&name)) != Owner::Program {
        return Err(format!("{name} can't be ended from here."));
    }

    let children = descendants(&sys, process);
    if !process.kill() {
        return Err(format!("Windows didn't allow ending {name}. It may have been started as administrator."));
    }
    for child in children {
        child.kill();
    }

    // Windows takes a moment to let go of the port.
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        let left: Vec<u32> = read_listeners()?.into_iter().filter(|l| l.port == port).map(|l| l.pid).collect();
        if !left.contains(&pid) {
            return Ok(());
        }
        if Instant::now() >= end {
            return Err(format!("{name} was ended, but something it started still holds port {port}."));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn descendants<'a>(sys: &'a System, of: &Process) -> Vec<&'a Process> {
    let mut found: Vec<&Process> = vec![];
    let mut to_do = vec![(of.pid(), of.start_time())];
    while let Some((parent, started)) = to_do.pop() {
        for child in sys.processes().values() {
            // Windows gives numbers out again, so an older one had another parent with that number.
            let is_child = child.parent() == Some(parent) && child.start_time() >= started;
            let is_known = child.pid() == of.pid() || found.iter().any(|f| f.pid() == child.pid());
            if is_child && !is_known && child.pid().as_u32() != std::process::id() {
                found.push(child);
                to_do.push((child.pid(), child.start_time()));
            }
        }
    }
    found
}

#[cfg(not(target_os = "windows"))]
fn read_listeners() -> Result<Vec<Listener>, String> {
    Err("This only works on Windows.".into())
}

#[cfg(target_os = "windows")]
fn read_listeners() -> Result<Vec<Listener>, String> {
    use std::net::{Ipv4Addr, Ipv6Addr};
    use windows::Win32::NetworkManagement::IpHelper::{MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID};
    use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

    // Only the first two bytes are used, in the order of the network.
    let port = |raw: u32| u16::from_be_bytes([raw.to_ne_bytes()[0], raw.to_ne_bytes()[1]]);
    let v4 = read_table::<MIB_TCPROW_OWNER_PID>(AF_INET.0)?.into_iter().map(|row| Listener {
        port: port(row.dwLocalPort),
        address: Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes()).into(),
        pid: row.dwOwningPid,
    });
    // It's missing where IPv6 has been turned off.
    let v6 = read_table::<MIB_TCP6ROW_OWNER_PID>(AF_INET6.0).unwrap_or_default().into_iter().map(|row| Listener {
        port: port(row.dwLocalPort),
        address: Ipv6Addr::from(row.ucLocalAddr).into(),
        pid: row.dwOwningPid,
    });
    Ok(v4.chain(v6).collect())
}

/// Windows' table of listening sockets: a count, and then that many rows.
#[cfg(target_os = "windows")]
fn read_table<Row: Copy>(family: u16) -> Result<Vec<Row>, String> {
    use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
    use windows::Win32::NetworkManagement::IpHelper::{GetExtendedTcpTable, TCP_TABLE_OWNER_PID_LISTENER};

    let mut size = 16 * 1024u32;
    // It can grow between being told its size and reading it.
    for _ in 0..5 {
        // Numbers of four bytes, as the rows have to be lined up like those.
        let mut buffer = vec![0u32; size.div_ceil(4) as usize];
        size = buffer.len() as u32 * 4;
        let result = unsafe {
            GetExtendedTcpTable(Some(buffer.as_mut_ptr().cast()), &mut size, false, family.into(), TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        if result == ERROR_INSUFFICIENT_BUFFER.0 {
            size += 4096;
            continue;
        }
        if result != NO_ERROR.0 {
            return Err(format!("Windows couldn't list the ports (error {result})."));
        }
        let room = (buffer.len() - 1) * 4 / std::mem::size_of::<Row>();
        let count = (buffer[0] as usize).min(room);
        // SAFETY: Windows filled in that many rows after the count, and both kinds of row are
        // only made of numbers of up to four bytes.
        return Ok(unsafe { std::slice::from_raw_parts(buffer.as_ptr().add(1).cast::<Row>(), count) }.to_vec());
    }
    Err("Windows couldn't list the ports.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::process::{Child, Command, Stdio};

    fn open_port(port: u16, pid: u32, owner: Owner, address: &str) -> OpenPort {
        OpenPort {
            port,
            addresses: vec![address.into()],
            network: address == "0.0.0.0",
            owner,
            name: "x.exe".into(),
            pid,
            started: 1,
            path: None,
            arguments: "".into(),
            folder: None,
            container: None,
        }
    }

    #[test]
    fn this_apps_own_ports_are_found() {
        let v4 = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = v4.local_addr().unwrap().port();
        let v6 = TcpListener::bind(("::1", port));
        let found: Vec<OpenPort> = list().unwrap().into_iter().filter(|p| p.port == port).collect();
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].pid, found[0].owner, found[0].network), (std::process::id(), Owner::Own, false));
        assert!(found[0].addresses.contains(&"127.0.0.1".to_string()));
        assert_eq!(found[0].addresses.len(), if v6.is_ok() { 2 } else { 1 });
        assert!(kill(port, std::process::id(), found[0].started).unwrap_err().contains("can't be ended"));
    }

    #[test]
    fn programs_that_others_need_are_told_apart() {
        assert_eq!(owner_of(4, Some("System")), Owner::Windows);
        assert_eq!(owner_of(900, Some("LSASS.exe")), Owner::Windows);
        assert_eq!(owner_of(900, Some("com.docker.backend.exe")), Owner::Docker);
        assert_eq!(owner_of(900, Some("wslrelay.exe")), Owner::Wsl);
        assert_eq!(owner_of(900, Some("node.exe")), Owner::Program);
        assert_eq!(owner_of(900, None), Owner::Gone);
    }

    #[test]
    fn containers_get_their_own_name_once() {
        let mut ports = vec![
            open_port(5432, 10, Owner::Docker, "0.0.0.0"),
            open_port(5432, 11, Owner::Wsl, "::1"),
            open_port(5432, 12, Owner::Program, "127.0.0.1"),
            open_port(6000, 10, Owner::Docker, "127.0.0.1"),
        ];
        name_containers(&mut ports, &[(5432, "abc".into(), "my-postgres".into())]);
        assert_eq!(ports.iter().map(|p| (p.port, p.owner)).collect::<Vec<_>>(), [(5432, Owner::Container), (5432, Owner::Program), (6000, Owner::Docker)]);
        assert_eq!((ports[0].name.as_str(), ports[0].container.as_deref(), ports[0].addresses.len()), ("my-postgres", Some("abc"), 2));
    }

    struct Ended(Child);
    impl Drop for Ended {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// PowerShell that listens on a port, started by another one that waits for it.
    #[cfg(target_os = "windows")]
    #[test]
    fn a_program_can_be_ended() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let listen = format!("$l=[Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback,{port});$l.Start();$c=Start-Process ping -ArgumentList '-n','60','127.0.0.1' -NoNewWindow -PassThru;Start-Sleep 60");
        let folder = std::env::temp_dir();
        let mut child = Ended(
            Command::new("powershell.exe")
                .args(["-NoProfile", "-Command", &listen])
                .current_dir(&folder)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let find = || list().unwrap().into_iter().find(|p| p.port == port);
        let end = Instant::now() + Duration::from_secs(20);
        while find().is_none() {
            assert!(Instant::now() < end, "it never started listening");
            std::thread::sleep(Duration::from_millis(100));
        }
        // Time for it to start another program.
        std::thread::sleep(Duration::from_millis(700));

        let found = find().unwrap();
        assert_eq!((found.pid, found.owner, found.name.to_lowercase().as_str()), (child.0.id(), Owner::Program, "powershell.exe"));
        assert!(found.arguments.contains("TcpListener") && found.path.is_some());
        assert_eq!(found.folder.unwrap().to_lowercase(), folder.to_string_lossy().trim_end_matches('\\').to_lowercase());

        // Another process that got the same number isn't ended.
        assert!(kill(port, found.pid, found.started + 1).is_err());
        assert!(kill(port.wrapping_add(1), found.pid, found.started).is_err());
        assert!(child.0.try_wait().unwrap().is_none());

        let mut sys = System::new();
        sys.refresh_processes(ProcessesToUpdate::All, true);
        let started = descendants(&sys, sys.process(Pid::from_u32(found.pid)).unwrap());
        let ping = started.iter().find(|p| p.name().to_string_lossy().to_lowercase() == "ping.exe").unwrap().pid();
        kill(port, found.pid, found.started).unwrap();
        assert!(find().is_none());
        child.0.wait().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        sys.refresh_processes(ProcessesToUpdate::All, true);
        assert!(sys.process(ping).is_none(), "what it started is still there");
    }

    /// cargo test --lib ports_here -- --ignored --nocapture
    #[test]
    #[ignore]
    fn ports_here() {
        let start = Instant::now();
        for p in list().unwrap() {
            let arguments: String = p.arguments.chars().take(60).collect();
            println!("{:>5} {:?} {} {} net={} {:?} {}", p.port, p.owner, p.name, p.pid, p.network, p.folder, arguments);
        }
        println!("took {:?}", start.elapsed());
        let start = Instant::now();
        list().unwrap();
        println!("and again {:?}", start.elapsed());
    }
}
