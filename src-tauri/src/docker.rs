//! Runs databases in Docker, by way of the user's own `docker` command, so that what
//! happens here is the same as in a terminal.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::Channel;

/// Marks the containers and volumes made here, with the kind of database.
const LABEL: &str = "dev-toolkit.database";
const VERSION_LABEL: &str = "dev-toolkit.version";

/// For commands that only look something up.
const QUICK: Duration = Duration::from_secs(20);
/// Stopping gives a database 10 seconds to finish what it's doing, or longer if it asks for that.
const SLOW: Duration = Duration::from_secs(120);
/// Docker Desktop can take minutes to start on a slow computer.
const DESKTOP: Duration = Duration::from_secs(300);

// ── Running docker ──

/// Where Docker Desktop is, for everyone or only for this user.
fn desktop_folder() -> Option<PathBuf> {
    let folders = [
        std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Docker\\Docker")),
        dirs::data_local_dir().map(|p| p.join("Programs\\DockerDesktop")),
    ];
    folders.into_iter().flatten().find(|folder| folder.join("resources\\bin\\docker.exe").is_file())
}

#[derive(Debug, PartialEq)]
enum Problem {
    NotInstalled,
    NotRunning,
    Other(String),
}

impl From<Problem> for String {
    fn from(problem: Problem) -> String {
        match problem {
            Problem::NotInstalled => "Docker isn't installed.".into(),
            Problem::NotRunning => "Docker isn't running.".into(),
            Problem::Other(message) => message,
        }
    }
}

struct Output {
    ok: bool,
    out: String,
    err: String,
}

fn hide_window(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

fn spawn(args: &[&str], env: &[(String, String)]) -> Result<Child, Problem> {
    let mut cmd = match desktop_folder().map(|folder| folder.join("resources\\bin")) {
        Some(bin) => {
            let mut cmd = Command::new(bin.join("docker.exe"));
            // The app may have been opened before Docker was installed, and then doesn't have
            // it on its PATH. Docker looks there for its own helpers.
            let path = std::env::var_os("PATH").unwrap_or_default();
            if let Ok(path) = std::env::join_paths(std::env::split_paths(&path).chain([bin])) {
                cmd.env("PATH", path);
            }
            cmd
        }
        None => Command::new("docker"),
    };
    cmd.args(args)
        .envs(env.iter().map(|(name, value)| (name, value)))
        // Tips and adverts at the end of an error.
        .env("DOCKER_CLI_HINTS", "false")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    hide_window(&mut cmd);
    cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Problem::NotInstalled,
        _ => Problem::Other(format!("Couldn't run docker: {e}")),
    })
}

/// Reads on its own thread, so that a lot of output can't hold docker up.
fn read_all(mut from: impl Read + Send + 'static) -> Receiver<String> {
    let (send, text) = channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = from.read_to_end(&mut bytes);
        let _ = send.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    text
}

/// What was read, once docker has ended. Docker Desktop can hold on to the output of the
/// command that started it, so this doesn't wait for the end of that forever.
fn finish(text: Receiver<String>) -> String {
    text.recv_timeout(Duration::from_secs(5)).unwrap_or_default()
}

fn run_with(args: &[&str], env: &[(String, String)], limit: Duration) -> Result<Output, Problem> {
    let mut child = spawn(args, env)?;
    let out = read_all(child.stdout.take().unwrap());
    let err = read_all(child.stderr.take().unwrap());
    let end = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= end => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(Problem::Other(format!("Docker didn't answer within {} seconds.", limit.as_secs())));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(Problem::Other(format!("Couldn't wait for docker: {e}"))),
        }
    };
    Ok(Output { ok: status.success(), out: finish(out), err: finish(err) })
}

/// What a command printed, if it worked.
fn run(args: &[&str], limit: Duration) -> Result<String, Problem> {
    let output = run_with(args, &[], limit)?;
    if output.ok {
        Ok(output.out)
    } else {
        Err(explain(&output.err))
    }
}

fn explain(error: &str) -> Problem {
    let error = error.trim();
    let has = |texts: &[&str]| texts.iter().any(|text| error.contains(text));
    if has(&["failed to connect to the docker API", "error during connect", "Cannot connect to the Docker daemon"]) {
        return Problem::NotRunning;
    }
    Problem::Other(if has(&["port is already allocated", "ports are not available", "address already in use"]) {
        "Its port is being used by something else. Stop that first, or use another port.".into()
    } else if has(&["toomanyrequests"]) {
        "Docker Hub doesn't allow more downloads for now. Try again later, or sign in with \"docker login\".".into()
    } else if has(&["manifest unknown", "manifest for"]) || (has(&["failed to resolve reference"]) && has(&["not found"])) {
        "There's no such version. Check the version.".into()
    } else if has(&["no such host", "TLS handshake timeout", "i/o timeout"]) {
        "The download didn't work. Check your internet connection and try again.".into()
    } else if error.is_empty() {
        "Docker couldn't do that, and didn't say why.".into()
    } else {
        error.trim_start_matches("Error response from daemon: ").to_string()
    })
}

async fn in_background<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, Problem> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| e.to_string())?.map_err(String::from)
}

// ── What there is ──

#[derive(Serialize, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Database {
    /// The ID of a Kind.
    kind: String,
    version: String,
    /// The port on this computer, if it has one.
    port: Option<u16>,
    user: String,
    /// None when it isn't known, such as when it's kept in a file.
    password: Option<String>,
    database: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Container {
    id: String,
    name: String,
    image: String,
    /// Docker's own word: created, running, paused, restarting, exited or dead.
    state: String,
    /// starting, healthy or unhealthy, for those that check.
    health: Option<String>,
    exit_code: i64,
    started_at: String,
    /// On this computer and in the container.
    ports: Vec<(u16, u16)>,
    /// The Docker Compose project it belongs to.
    project: Option<String>,
    /// The volumes that have a name. They outlive the container.
    volumes: Vec<String>,
    database: Option<Database>,
}

#[derive(Serialize, Debug)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum Overview {
    Missing,
    Stopped,
    Running { containers: Vec<Container> },
    Error { message: String },
}

#[tauri::command]
pub async fn docker_overview() -> Result<Overview, String> {
    in_background(|| {
        Ok(match list_containers() {
            Ok(containers) => Overview::Running { containers },
            Err(Problem::NotInstalled) => Overview::Missing,
            Err(Problem::NotRunning) => Overview::Stopped,
            Err(Problem::Other(message)) => Overview::Error { message },
        })
    })
    .await
}

fn list_containers() -> Result<Vec<Container>, Problem> {
    let ids = run(&["ps", "--all", "--quiet", "--no-trunc"], QUICK)?;
    let ids: Vec<&str> = ids.split_whitespace().collect();
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let output = run_with(&[&["container", "inspect"], ids.as_slice()].concat(), &[], QUICK)?;
    // It fails if one was deleted just now, but still lists the others.
    let all: Vec<Value> = serde_json::from_str(&output.out).map_err(|_| explain(&output.err))?;
    let mut containers: Vec<Container> = all.iter().map(read_container).collect();
    containers.sort_by_key(|c| c.name.to_lowercase());
    Ok(containers)
}

/// The ports on this computer that containers use, with the ID and name of each container.
/// Empty when Docker isn't there.
pub(crate) fn published_ports() -> Vec<(u16, String, String)> {
    let running = list_containers().unwrap_or_default().into_iter().filter(|c| c.state == "running");
    running.flat_map(|c| c.ports.iter().map(|(port, _)| (*port, c.id.clone(), c.name.clone())).collect::<Vec<_>>()).collect()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

fn read_container(c: &Value) -> Container {
    let config = &c["Config"];
    let env: HashMap<&str, &str> =
        config["Env"].as_array().into_iter().flatten().filter_map(|line| line.as_str()?.split_once('=')).collect();
    // A stopped container has none in use, but does have the ones it was given.
    let mut ports = read_ports(&c["NetworkSettings"]["Ports"]);
    if ports.is_empty() {
        ports = read_ports(&c["HostConfig"]["PortBindings"]);
    }
    let mounts = c["Mounts"].as_array().into_iter().flatten();
    Container {
        id: text(&c["Id"]),
        name: text(&c["Name"]).trim_start_matches('/').to_string(),
        image: text(&config["Image"]),
        state: text(&c["State"]["Status"]),
        health: c["State"]["Health"]["Status"].as_str().filter(|s| *s != "none").map(str::to_string),
        exit_code: c["State"]["ExitCode"].as_i64().unwrap_or(0),
        started_at: text(&c["State"]["StartedAt"]),
        project: config["Labels"]["com.docker.compose.project"].as_str().map(str::to_string),
        volumes: mounts
            .filter(|m| m["Type"] == "volume")
            .map(|m| text(&m["Name"]))
            .filter(|name| !is_unnamed(name))
            .collect(),
        database: read_database(&text(&config["Image"]), &config["Labels"], &env, &config["Cmd"], &ports),
        ports,
    }
}

/// Volumes that weren't given a name get a long number for one.
fn is_unnamed(volume: &str) -> bool {
    volume.len() == 64 && volume.chars().all(|c| c.is_ascii_hexdigit())
}

fn read_ports(ports: &Value) -> Vec<(u16, u16)> {
    let mut found = Vec::new();
    for (inside, outside) in ports.as_object().into_iter().flatten() {
        let Some(inside) = inside.strip_suffix("/tcp").and_then(|p| p.parse().ok()) else { continue };
        // Listed once for each kind of address.
        for binding in outside.as_array().into_iter().flatten() {
            let port = binding["HostPort"].as_str().and_then(|p| p.parse().ok());
            let Some(outside) = port.filter(|p| *p != 0) else { continue };
            if !found.contains(&(outside, inside)) {
                found.push((outside, inside));
            }
        }
    }
    found.sort();
    found
}

fn read_database(
    image: &str,
    labels: &Value,
    env: &HashMap<&str, &str>,
    cmd: &Value,
    ports: &[(u16, u16)],
) -> Option<Database> {
    let get = |names: &[&str]| {
        names.iter().find_map(|name| env.get(name).filter(|v| !v.is_empty())).map(|v| v.to_string())
    };
    let last_part = image.rsplit('/').next().unwrap_or_default();
    let repository = last_part.split([':', '@']).next().unwrap_or_default();
    let kind = labels[LABEL].as_str().and_then(Kind::find).or_else(|| {
        // Images that were built from one of these keep its settings, whatever they're called.
        KINDS.iter().find(|k| k.id == repository || get(k.version_settings).is_some())
    })?;
    let version = get(kind.version_settings)
        // Such as 16.14-1.pgdg13+1 and 1:11.8.2+maria~ubu2404.
        .map(|v| v.rsplit(':').next().unwrap_or_default().split(['-', '+']).next().unwrap_or_default().to_string())
        .or_else(|| labels[VERSION_LABEL].as_str().map(str::to_string))
        .unwrap_or_default();
    let (user, password, database) = match kind.id {
        "postgres" => {
            let user = get(&["POSTGRES_USER"]).unwrap_or("postgres".into());
            let trusts = get(&["POSTGRES_HOST_AUTH_METHOD"]).as_deref() == Some("trust");
            let password = get(&["POSTGRES_PASSWORD"]).or(trusts.then(String::new));
            (user.clone(), password, get(&["POSTGRES_DB"]).unwrap_or(user))
        }
        "mysql" | "mariadb" => {
            let database = get(&["MARIADB_DATABASE", "MYSQL_DATABASE"]).unwrap_or_default();
            match get(&["MARIADB_USER", "MYSQL_USER"]) {
                Some(user) => (user, get(&["MARIADB_PASSWORD", "MYSQL_PASSWORD"]), database),
                None => {
                    let empty = get(&["MARIADB_ALLOW_EMPTY_ROOT_PASSWORD", "MYSQL_ALLOW_EMPTY_PASSWORD"]);
                    let password = get(&["MARIADB_ROOT_PASSWORD", "MYSQL_ROOT_PASSWORD"]);
                    ("root".into(), password.or(empty.map(|_| String::new())), database)
                }
            }
        }
        "mongo" => {
            let user = get(&["MONGO_INITDB_ROOT_USERNAME"]);
            let password = get(&["MONGO_INITDB_ROOT_PASSWORD"]).or(user.is_none().then(String::new));
            (user.unwrap_or_default(), password, get(&["MONGO_INITDB_DATABASE"]).unwrap_or_default())
        }
        _ => {
            let words: Vec<&str> = cmd.as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let password = words.iter().position(|w| *w == "--requirepass").and_then(|i| words.get(i + 1));
            (String::new(), Some(password.unwrap_or(&"").to_string()), String::new())
        }
    };
    let port = ports.iter().find(|(_, inside)| *inside == kind.port).map(|(outside, _)| *outside);
    Some(Database { kind: kind.id.into(), version, port, user, password, database })
}

#[derive(Serialize, Debug)]
pub struct KeptData {
    volume: String,
    kind: String,
    version: String,
}

/// The data of databases made here, also of those that are gone.
#[tauri::command]
pub async fn docker_kept_data() -> Result<Vec<KeptData>, String> {
    in_background(list_kept_data).await
}

fn list_kept_data() -> Result<Vec<KeptData>, Problem> {
    let format = format!("{{{{.Name}}}}\t{{{{.Label \"{LABEL}\"}}}}\t{{{{.Label \"{VERSION_LABEL}\"}}}}");
    let listed = run(&["volume", "ls", "--filter", &format!("label={LABEL}"), "--format", &format], QUICK)?;
    Ok(listed
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t').map(str::to_string);
            Some(KeptData { volume: parts.next()?, kind: parts.next()?, version: parts.next()? })
        })
        .collect())
}

/// The first free port from `from` on that isn't in `taken`, which are those of stopped containers.
#[tauri::command]
pub async fn docker_free_port(from: u16, taken: Vec<u16>) -> Result<u16, String> {
    in_background(move || {
        (from..=u16::MAX)
            .find(|port| !taken.contains(port) && is_free(*port))
            .ok_or(Problem::Other("There's no free port.".into()))
    })
    .await
}

/// Whether nothing on this computer answers on a port. Only tries this computer's own address:
/// listening on the others makes Windows ask about its firewall.
fn is_free(port: u16) -> bool {
    let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    // Something that listens on every address doesn't keep this one from being taken, but
    // does answer on it.
    TcpListener::bind(address).is_ok() && TcpStream::connect_timeout(&address, Duration::from_millis(50)).is_err()
}

// ── Docker itself ──

#[tauri::command]
pub async fn docker_start_desktop() -> Result<(), String> {
    in_background(|| {
        let started = run_with(&["desktop", "start"], &[], DESKTOP)?;
        if started.ok {
            return Ok(());
        }
        // Older versions don't have that command.
        let app = desktop_folder().map(|folder| folder.join("Docker Desktop.exe")).filter(|app| app.is_file());
        let Some(app) = app.filter(|_| lacks_desktop_command(&started.err)) else {
            return Err(Problem::Other(started.err.trim().to_string()));
        };
        Command::new(app).spawn().map_err(|e| Problem::Other(format!("Couldn't start Docker Desktop: {e}")))?;
        let end = Instant::now() + DESKTOP;
        while Instant::now() < end {
            if run(&["ps", "--quiet"], QUICK).is_ok() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_secs(2));
        }
        Err(Problem::Other("Docker Desktop is taking very long to start. Look at its own window.".into()))
    })
    .await
}

#[tauri::command]
pub async fn docker_stop_desktop() -> Result<(), String> {
    in_background(|| {
        let stopped = run_with(&["desktop", "stop"], &[], DESKTOP)?;
        if stopped.ok {
            Ok(())
        } else if lacks_desktop_command(&stopped.err) {
            Err(Problem::Other("This version of Docker can only be stopped in Docker Desktop itself.".into()))
        } else {
            Err(Problem::Other(stopped.err.trim().to_string()))
        }
    })
    .await
}

fn lacks_desktop_command(error: &str) -> bool {
    error.contains("is not a docker command") || error.contains("unknown command")
}

// ── One container ──

#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Start,
    Stop,
    Restart,
}

#[tauri::command]
pub async fn docker_container(id: String, action: Action) -> Result<(), String> {
    let word = match action {
        Action::Start => "start",
        Action::Stop => "stop",
        Action::Restart => "restart",
    };
    in_background(move || run(&["container", word, "--", &id], SLOW).map(|_| ())).await
}

/// Deletes a container, and its data too if asked to.
#[tauri::command]
pub async fn docker_delete(id: String, delete_data: bool) -> Result<(), String> {
    in_background(move || delete(&id, delete_data)).await
}

fn delete(id: &str, delete_data: bool) -> Result<(), Problem> {
    let found = run(&["container", "inspect", "--", id], QUICK)?;
    let found: Vec<Value> = serde_json::from_str(&found).map_err(|e| Problem::Other(e.to_string()))?;
    let volumes = found.first().map(|c| read_container(c).volumes).unwrap_or_default();
    let made_here = found.first().is_some_and(|c| c["Config"]["Labels"][LABEL].is_string());
    // Not by force, so that a database that's running can finish what it's doing.
    run(&["container", "stop", "--", id], SLOW)?;
    if !delete_data && !made_here {
        // Without --volumes, which would delete the data of one whose volume has no name.
        return run(&["container", "rm", "--", id], SLOW).map(|_| ());
    }
    // This leaves volumes with a name. One made here has its data in one of those, and at
    // most an empty one without, which MongoDB adds.
    run(&["container", "rm", "--volumes", "--", id], SLOW)?;
    if !delete_data {
        return Ok(());
    }
    for volume in volumes {
        run(&["volume", "rm", "--", &volume], SLOW).map_err(|problem| match problem {
            Problem::Other(message) if message.contains("volume is in use") => Problem::Other(format!(
                "The container is deleted, but its data ({volume}) isn't: another container uses it too."
            )),
            other => other,
        })?;
    }
    Ok(())
}

/// The last lines a container printed.
#[tauri::command]
pub async fn docker_logs(id: String) -> Result<String, String> {
    in_background(move || {
        let args = ["container", "logs", "--timestamps", "--tail", "1000", "--", &id];
        let output = run_with(&args, &[], QUICK)?;
        if !output.ok {
            return Err(explain(&output.err));
        }
        Ok(join_logs(&output.out, &output.err))
    })
    .await
}

/// Puts the two kinds of output in the order they were printed, by the time in front of each line.
fn join_logs(out: &str, err: &str) -> String {
    let lines: Vec<&str> = timed_lines(out, err, None).into_iter().map(|(_, text)| text).collect();
    lines.join("\n")
}

/// The lines of both kinds of output with their times, in order, leaving out any from
/// `after` or before it.
fn timed_lines<'a>(out: &'a str, err: &'a str, after: Option<&str>) -> Vec<(&'a str, &'a str)> {
    let lines = out.lines().chain(err.lines());
    let mut lines: Vec<(&str, &str)> = lines
        .map(|line| line.split_once(' ').unwrap_or((line, "")))
        .filter(|(time, _)| after.map_or(true, |after| *time > after))
        .collect();
    lines.sort_by_key(|(time, _)| *time);
    lines
}

/// For the Log Viewer: a container's last `tail` lines, or those printed after the time
/// `after`, in order, each ending in a line break, with the time of the last one to ask
/// from next time.
pub fn read_logs(id: &str, after: Option<&str>, tail: usize) -> Result<(String, Option<String>), String> {
    let tail = tail.to_string();
    let mut args = vec!["container", "logs", "--timestamps"];
    match after {
        // Docker includes lines from that very time, which have been read already.
        Some(time) => args.extend(["--since", time]),
        None => args.extend(["--tail", tail.as_str()]),
    }
    args.extend(["--", id]);
    let output = run_with(&args, &[], QUICK)?;
    if !output.ok {
        return Err(explain(&output.err).into());
    }
    let lines = timed_lines(&output.out, &output.err, after);
    let last = lines.last().map(|(time, _)| time.to_string()).or_else(|| after.map(String::from));
    let mut text = String::new();
    for (_, line) in lines {
        text.push_str(line);
        text.push('\n');
    }
    Ok((text, last))
}

// ── New databases ──

struct Kind {
    /// Also the name of its image.
    id: &'static str,
    port: u16,
    version_settings: &'static [&'static str],
    /// Says whether it can be used yet. By its address where it has none while it's being set up.
    check: &'static str,
}

const KINDS: [Kind; 5] = [
    Kind {
        id: "postgres",
        port: 5432,
        version_settings: &["PG_VERSION", "PG_MAJOR"],
        check: "pg_isready -h 127.0.0.1",
    },
    Kind {
        id: "mariadb",
        port: 3306,
        version_settings: &["MARIADB_VERSION"],
        check: "healthcheck.sh --connect --innodb_initialized",
    },
    Kind {
        id: "mysql",
        port: 3306,
        version_settings: &["MYSQL_VERSION", "MYSQL_MAJOR"],
        check: "mysqladmin ping -h 127.0.0.1 --silent",
    },
    Kind {
        id: "mongo",
        port: 27017,
        version_settings: &["MONGO_VERSION", "MONGO_MAJOR"],
        check: "mongosh --quiet --eval 'db.runCommand({ ping: 1 }).ok' | grep -q 1",
    },
    Kind {
        id: "redis",
        port: 6379,
        version_settings: &["REDIS_VERSION"],
        // With a password it says NOAUTH, which is an answer too.
        check: "redis-cli ping 2>&1 | grep -qE 'PONG|NOAUTH'",
    },
];

impl Kind {
    fn find(id: &str) -> Option<&'static Kind> {
        KINDS.iter().find(|k| k.id == id)
    }

    /// Where it keeps its data.
    fn folder(&self, version: &str) -> &'static str {
        match self.id {
            "postgres" if major(version).is_some_and(|v| v < 18) => "/var/lib/postgresql/data",
            // From 18 on, each version has its own folder in there.
            "postgres" => "/var/lib/postgresql",
            "mongo" => "/data/db",
            "redis" => "/data",
            _ => "/var/lib/mysql",
        }
    }
}

/// The 16 in 16-alpine, or None for something like "latest".
fn major(version: &str) -> Option<u32> {
    version.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()
}

#[derive(Deserialize, Clone)]
pub struct NewDatabase {
    kind: String,
    version: String,
    name: String,
    port: u16,
    user: String,
    password: String,
    database: String,
}

impl NewDatabase {
    fn check(&self) -> Result<&'static Kind, String> {
        let kind = Kind::find(&self.kind).ok_or("That kind of database isn't known.")?;
        let is_name = |text: &str| {
            text.starts_with(|c: char| c.is_ascii_alphanumeric())
                && text.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
        };
        if self.name.len() < 2 || !is_name(&self.name) {
            return Err("The name needs two or more letters, numbers, dots, - or _, and starts with a letter or number.".into());
        }
        if !is_name(&self.version) {
            return Err("That isn't a version.".into());
        }
        if self.port == 0 {
            return Err("The port is a number from 1 to 65535.".into());
        }
        if kind.id != "redis" && (self.user.is_empty() || self.password.is_empty() || self.database.is_empty()) {
            return Err("It needs a user, a password and a database.".into());
        }
        Ok(kind)
    }

    fn volume(&self) -> String {
        format!("{}-data", self.name)
    }

    fn image(&self) -> String {
        format!("{}:{}", self.kind, self.version)
    }

    fn settings(&self) -> Vec<(String, String)> {
        let (user, password, database) = (&self.user, &self.password, &self.database);
        let settings = match self.kind.as_str() {
            "postgres" => vec![("POSTGRES_USER", user), ("POSTGRES_PASSWORD", password), ("POSTGRES_DB", database)],
            "mongo" => vec![
                ("MONGO_INITDB_ROOT_USERNAME", user),
                ("MONGO_INITDB_ROOT_PASSWORD", password),
                ("MONGO_INITDB_DATABASE", database),
            ],
            // MariaDB takes MySQL's names too.
            "mysql" | "mariadb" => {
                let mut settings = vec![("MYSQL_ROOT_PASSWORD", password), ("MYSQL_DATABASE", database)];
                // It's always there, and can't be made again.
                if user != "root" {
                    settings.extend([("MYSQL_USER", user), ("MYSQL_PASSWORD", password)]);
                }
                settings
            }
            _ => vec![],
        };
        settings.into_iter().map(|(name, value)| (name.to_string(), value.clone())).collect()
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum Progress {
    /// Downloading the database's image, which comes in parts.
    Downloading { done: usize, total: usize },
    Creating,
}

/// The databases being made, by name, with whether they've been called off.
static MAKING: LazyLock<Mutex<HashMap<String, bool>>> = LazyLock::new(Default::default);
const CALLED_OFF: &str = "cancelled";

/// Downloads a database if needed, and starts it with a volume for its data. Fails with
/// "cancelled" when it's been called off.
#[tauri::command]
pub async fn docker_create_database(request: NewDatabase, progress: Channel<Progress>) -> Result<(), String> {
    request.check()?;
    in_background(move || {
        {
            let mut making = MAKING.lock().unwrap();
            if making.contains_key(&request.name) {
                return Err(Problem::Other(format!("{} is being made already.", request.name)));
            }
            making.insert(request.name.clone(), false);
        }
        let made = create(&request, |step| {
            let _ = progress.send(step);
        });
        MAKING.lock().unwrap().remove(&request.name);
        made
    })
    .await
}

#[tauri::command]
pub fn docker_cancel_create(name: String) {
    if let Some(called_off) = MAKING.lock().unwrap().get_mut(&name) {
        *called_off = true;
    }
}

fn is_called_off(name: &str) -> bool {
    MAKING.lock().unwrap().get(name).copied().unwrap_or(false)
}

fn create(request: &NewDatabase, report: impl Fn(Progress)) -> Result<(), Problem> {
    let kind = request.check().map_err(Problem::Other)?;
    let (image, volume) = (request.image(), request.volume());
    // Before the download, which can take a while.
    if run(&["ps", "--all", "--format", "{{.Names}}"], QUICK)?.lines().any(|name| name == request.name) {
        return Err(Problem::Other(format!("There's already a container called {}.", request.name)));
    }
    if !is_free(request.port) {
        let message = format!("Port {} is being used by something else. Use another one.", request.port);
        return Err(Problem::Other(message));
    }
    let has_volume = run(&["volume", "ls", "--quiet"], QUICK)?.lines().any(|name| name == volume);
    if has_volume {
        let kept = list_kept_data()?.into_iter().find(|data| data.volume == volume);
        if !kept.is_some_and(|data| data.kind == request.kind && data.version == request.version) {
            return Err(Problem::Other(format!(
                "There's still data called {volume}, from something else or another version. Use another name."
            )));
        }
    }

    if !run_with(&["image", "inspect", "--format", "{{.Id}}", &image], &[], QUICK)?.ok {
        download(&image, &request.name, &report)?;
    }
    if is_called_off(&request.name) {
        return Err(Problem::Other(CALLED_OFF.into()));
    }

    report(Progress::Creating);
    let labels = [format!("{LABEL}={}", request.kind), format!("{VERSION_LABEL}={}", request.version)];
    if !has_volume {
        run(&["volume", "create", "--label", &labels[0], "--label", &labels[1], &volume], QUICK)?;
    }
    let started = start_new(request, kind, &labels);
    if started.is_err() && !has_volume {
        // Nothing is left of one that didn't work, so that it can be tried again.
        let _ = run(&["volume", "rm", &volume], QUICK);
    }
    started
}

fn start_new(request: &NewDatabase, kind: &Kind, labels: &[String; 2]) -> Result<(), Problem> {
    let settings = request.settings();
    // Only for this computer, and not for others on the network.
    let port = format!("127.0.0.1:{}:{}", request.port, kind.port);
    let mount = format!("type=volume,source={},target={}", request.volume(), kind.folder(&request.version));
    let image = request.image();
    let mut args = vec!["container", "create", "--name", &request.name, "--publish", &port, "--mount", &mount];
    args.extend(["--label", &labels[0], "--label", &labels[1]]);
    args.extend(["--health-cmd", kind.check, "--health-interval", "30s", "--health-timeout", "10s"]);
    // Looks often while it's starting, so that it shows right away when it's ready.
    args.extend(["--health-start-period", "120s", "--health-start-interval", "2s"]);
    for (name, _) in &settings {
        // Docker takes the values from its own settings, so that passwords aren't in the command.
        args.extend(["--env", name]);
    }
    args.push(&image);
    if kind.id == "redis" {
        args.extend(["redis-server", "--appendonly", "yes"]);
        if !request.password.is_empty() {
            args.extend(["--requirepass", &request.password]);
        }
    }
    let created = run_with(&args, &settings, SLOW)?;
    if !created.ok {
        return Err(explain(&created.err));
    }
    let id = created.out.trim();
    run(&["container", "start", id], SLOW).map(|_| ()).inspect_err(|_| {
        let _ = run(&["container", "rm", "--force", "--volumes", id], SLOW);
    })
}

fn download(image: &str, name: &str, report: &impl Fn(Progress)) -> Result<(), Problem> {
    report(Progress::Downloading { done: 0, total: 0 });
    let mut child = spawn(&["image", "pull", image], &[])?;
    let err = read_all(child.stderr.take().unwrap());
    let (send, lines) = channel();
    let out = BufReader::new(child.stdout.take().unwrap());
    std::thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|line| send.send(line)));

    let mut parts = Parts::default();
    loop {
        match lines.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => {
                if parts.read(&line) {
                    report(Progress::Downloading { done: parts.done.len(), total: parts.all.len() });
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        if is_called_off(name) {
            // Docker stops downloading when nobody is waiting for it.
            let _ = child.kill();
            let _ = child.wait();
            return Err(Problem::Other(CALLED_OFF.into()));
        }
    }
    let status = child.wait().map_err(|e| Problem::Other(e.to_string()))?;
    if status.success() {
        Ok(())
    } else {
        Err(explain(&finish(err)))
    }
}

/// The parts of a download, from lines like "6e909acdb790: Pull complete".
#[derive(Default)]
struct Parts {
    all: HashSet<String>,
    done: HashSet<String>,
}

impl Parts {
    /// Whether the line said something new.
    fn read(&mut self, line: &str) -> bool {
        let Some((id, what)) = line.split_once(": ") else { return false };
        match what.trim() {
            "Pulling fs layer" => self.all.insert(id.into()),
            "Pull complete" | "Already exists" => {
                self.all.insert(id.into());
                self.done.insert(id.into())
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn request(kind: &str, version: &str) -> NewDatabase {
        NewDatabase {
            kind: kind.into(),
            version: version.into(),
            name: "shop".into(),
            port: 5432,
            user: "sam".into(),
            password: "a b$\"c".into(),
            database: "orders".into(),
        }
    }

    #[test]
    fn a_compose_postgres_is_read() {
        let container = read_container(&json!({
            "Id": "abc",
            "Name": "/backend-postgres-1",
            "State": { "Status": "exited", "ExitCode": 0, "StartedAt": "2026-12-08T18:24:17.6Z" },
            "Config": {
                "Image": "postgres:16-alpine",
                "Env": ["POSTGRES_USER=sam", "POSTGRES_PASSWORD=a=b", "PG_MAJOR=16", "PG_VERSION=16.14-1.pgdg13+1"],
                "Labels": { "com.docker.compose.project": "backend" },
                "Cmd": ["postgres"],
            },
            "HostConfig": { "PortBindings": { "5432/tcp": [{ "HostIp": "", "HostPort": "5433" }] } },
            "NetworkSettings": { "Ports": {} },
            "Mounts": [{ "Type": "volume", "Name": "pgdata" }, { "Type": "volume", "Name": "a".repeat(64) }, { "Type": "bind" }],
        }));
        assert_eq!(container.name, "backend-postgres-1");
        assert_eq!(container.ports, [(5433, 5432)]);
        assert_eq!(container.volumes, ["pgdata"]);
        assert_eq!(container.project.as_deref(), Some("backend"));
        let expected = Database {
            kind: "postgres".into(),
            version: "16.14".into(),
            port: Some(5433),
            user: "sam".into(),
            password: Some("a=b".into()),
            database: "sam".into(),
        };
        assert_eq!(container.database.unwrap(), expected);
    }

    /// What's read from a database made here has to be what it was made with.
    #[test]
    fn new_databases_are_read_back() {
        for kind in &KINDS {
            let made = request(kind.id, "8");
            let settings = made.settings();
            let env = settings.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            let cmd = json!(["redis-server", "--appendonly", "yes", "--requirepass", made.password]);
            let labels = json!({ LABEL: kind.id, VERSION_LABEL: "8" });
            let read = read_database("d3eb4132a347", &labels, &env, &cmd, &[(5000, kind.port)]).unwrap();
            assert_eq!((read.kind.as_str(), read.version.as_str(), read.port), (kind.id, "8", Some(5000)));
            assert_eq!(read.password, Some(made.password));
            if kind.id != "redis" {
                assert_eq!((read.user.as_str(), read.database.as_str()), ("sam", "orders"));
            }
        }
    }

    #[test]
    fn other_containers_are_not_databases() {
        let env = HashMap::from([("NODE_VERSION", "22")]);
        assert_eq!(read_database("postgres-backup:1", &Value::Null, &env, &Value::Null, &[]), None);
        assert!(read_database("localhost:5000/library/redis:8", &Value::Null, &env, &Value::Null, &[]).is_some());
    }

    #[test]
    fn data_goes_where_each_version_looks_for_it() {
        let folder = |version| Kind::find("postgres").unwrap().folder(version);
        assert_eq!(folder("16-alpine"), "/var/lib/postgresql/data");
        assert_eq!(folder("18"), "/var/lib/postgresql");
        assert_eq!(folder("latest"), "/var/lib/postgresql");
    }

    #[test]
    fn wrong_input_is_turned_down() {
        assert!(request("postgres", "16").check().is_ok());
        assert!(NewDatabase { name: "--rm".into(), ..request("postgres", "16") }.check().is_err());
        assert!(NewDatabase { name: "my shop".into(), ..request("postgres", "16") }.check().is_err());
        assert!(NewDatabase { password: "".into(), ..request("postgres", "16") }.check().is_err());
        assert!(NewDatabase { password: "".into(), user: "".into(), ..request("redis", "8") }.check().is_ok());
        assert!(request("postgres", "16 --privileged").check().is_err());
        assert!(request("evil/image", "1").check().is_err());
    }

    #[test]
    fn problems_are_told_apart() {
        for off in [
            "failed to connect to the docker API at npipe:////./pipe/dockerDesktopLinuxEngine; check if the path is correct",
            "error during connect: Get \"http://127.0.0.1:1/v1.56/containers/json\": dial tcp",
        ] {
            assert_eq!(explain(off), Problem::NotRunning);
        }
        let message = |error| String::from(explain(error));
        let port = "Error response from daemon: Bind for 127.0.0.1:5432 failed: port is already allocated";
        assert!(message(port).contains("port is being used"));
        assert_eq!(message("Error response from daemon: No such container: x\n"), "No such container: x");
    }

    #[test]
    fn downloads_are_counted_in_parts() {
        let mut parts = Parts::default();
        let lines = [
            "16: Pulling from library/postgres",
            "a1: Pulling fs layer",
            "b2: Pulling fs layer",
            "c3: Already exists",
            "a1: Download complete",
            "a1: Pull complete",
            "Digest: sha256:ab",
        ];
        let news: Vec<bool> = lines.iter().map(|line| parts.read(line)).collect();
        assert_eq!(news, [false, true, true, true, false, true, false]);
        assert_eq!((parts.done.len(), parts.all.len()), (2, 3));
    }

    #[test]
    fn logs_are_in_the_order_they_were_printed() {
        let joined = join_logs("2026-01-01T00:00:01Z one\n2026-01-01T00:00:03Z\n", "2026-01-01T00:00:02Z two 2\n");
        assert_eq!(joined, "one\ntwo 2\n");
    }

    /// Makes a real database, uses it, and deletes it again. Needs Docker and the postgres:16
    /// image: cargo test --lib docker_for_real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn docker_for_real() {
        let name = format!("dev-toolkit-test-{}", std::process::id());
        let port = (55432..).find(|p| is_free(*p)).unwrap();
        let new = NewDatabase { name: name.clone(), port, ..request("postgres", "16") };
        assert!(run(&["image", "inspect", &new.image()], QUICK).is_ok(), "this test doesn't download anything");
        let find = || list_containers().unwrap().into_iter().find(|c| c.name == name);
        let wait_until_ready = || {
            let start = Instant::now();
            while find().unwrap().health.as_deref() != Some("healthy") {
                assert!(start.elapsed() < Duration::from_secs(60), "it isn't ready: {:?}", find().unwrap().health);
                std::thread::sleep(Duration::from_millis(300));
            }
            println!("ready after {:?}", start.elapsed());
        };
        let sql = |query: &str| {
            let args = ["exec", &name, "psql", "-U", "sam", "-d", "orders", "-tAc", query];
            let output = run_with(&args, &[], QUICK).unwrap();
            assert!(output.ok, "{}", output.err);
            output.out.trim().to_string()
        };

        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let steps = Mutex::new(vec![]);
            create(&new, |step| steps.lock().unwrap().push(step)).unwrap();
            assert_eq!(*steps.lock().unwrap(), [Progress::Creating]);
            wait_until_ready();
            let made = find().unwrap();
            let database = made.database.as_ref().unwrap();
            println!("{} {:?} {:?}", database.version, made.ports, made.volumes);
            assert_eq!((database.port, database.password.as_ref()), (Some(port), Some(&new.password)));
            assert_eq!(made.volumes, [new.volume()]);
            sql("create table t as select 42 as n");
            assert!(!is_free(port));
            assert!(String::from(create(&new, |_| {}).unwrap_err()).contains("already a container"));
            let other = NewDatabase { name: format!("{name}-b"), ..new.clone() };
            assert!(String::from(create(&other, |_| {}).unwrap_err()).contains("is being used"));

            // Deleted without its data, and made again with it.
            delete(&made.id, false).unwrap();
            assert!(find().is_none());
            let other = NewDatabase { version: "17".into(), ..new.clone() };
            assert!(String::from(create(&other, |_| {}).unwrap_err()).contains("another version"));
            create(&new, |_| {}).unwrap();
            wait_until_ready();
            assert_eq!(sql("select n from t"), "42");
            let logs = tauri::async_runtime::block_on(docker_logs(find().unwrap().id)).unwrap();
            assert!(logs.contains("database system is ready to accept connections"), "{logs}");
            let id = find().unwrap().id;
            tauri::async_runtime::block_on(docker_container(id.clone(), Action::Stop)).unwrap();
            assert_eq!((find().unwrap().state.as_str(), find().unwrap().ports), ("exited", vec![(port, 5432)]));
            tauri::async_runtime::block_on(docker_container(id, Action::Start)).unwrap();
        }));
        if let Some(left) = find() {
            delete(&left.id, true).unwrap();
        }
        assert!(find().is_none());
        assert!(!run(&["volume", "ls", "--quiet"], QUICK).unwrap().contains(&name));
        result.unwrap();
    }

    /// Makes one of each other kind, downloading it if needed, and deletes it again. The
    /// downloads stay: cargo test --lib other_kinds_for_real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn other_kinds_for_real() {
        let mut failed = vec![];
        for (kind, version) in [("redis", "8"), ("mariadb", "11.8"), ("mysql", "8.4"), ("mongo", "8.0")] {
            let name = format!("dev-toolkit-test-{kind}-{}", std::process::id());
            let port = (55432..).find(|p| is_free(*p)).unwrap();
            let new = NewDatabase { name: name.clone(), port, ..request(kind, version) };
            let find = || list_containers().unwrap().into_iter().find(|c| c.name == name);
            let count_volumes = || run(&["volume", "ls", "--quiet"], QUICK).unwrap().lines().count();
            let volumes_before = count_volumes();
            let is_here = || run(&["image", "inspect", &new.image()], QUICK).is_ok();
            // Writes a 42 or reads it back, with the password and the user.
            let ask = |write: bool| {
                let password = format!("-p{}", new.password);
                let command = match kind {
                    "redis" => {
                        let mut command = vec!["redis-cli", "--no-auth-warning", "-a", &new.password];
                        command.extend(if write { vec!["set", "n", "42"] } else { vec!["get", "n"] });
                        command
                    }
                    "mongo" => {
                        let script = if write { "db.t.insertOne({ n: 42 })" } else { "db.t.findOne().n" };
                        let login = ["-u", "sam", "-p", &new.password, "--authenticationDatabase", "admin"];
                        [&["mongosh", "orders", "--quiet"][..], &login, &["--eval", script]].concat()
                    }
                    _ => {
                        let script = if write { "create table t as select 42 as n" } else { "select n from t" };
                        vec![kind, "-h", "127.0.0.1", "-u", "sam", &password, "orders", "-Ne", script]
                    }
                };
                let output = run_with(&[&["exec", &name], command.as_slice()].concat(), &[], QUICK).unwrap();
                assert!(output.ok, "{}{}", output.out, output.err);
                output.out.trim().to_string()
            };
            let make = || {
                let last = Mutex::new(None);
                let start = Instant::now();
                create(&new, |step| *last.lock().unwrap() = Some(step).inspect(|s| println!("  {s:?}"))).unwrap();
                println!("{kind}: made after {:?}", start.elapsed());
                let start = Instant::now();
                while find().unwrap().health.as_deref() != Some("healthy") {
                    assert!(start.elapsed() < Duration::from_secs(120), "it isn't ready: {:?}", find().unwrap());
                    std::thread::sleep(Duration::from_millis(300));
                }
                println!("{kind}: ready after {:?}", start.elapsed());
            };

            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if !is_here() {
                    // Called off as soon as it's downloading.
                    MAKING.lock().unwrap().insert(name.clone(), false);
                    let error = create(&new, |step| {
                        if matches!(step, Progress::Downloading { total: 1.., .. }) {
                            docker_cancel_create(name.clone());
                        }
                    });
                    MAKING.lock().unwrap().remove(&name);
                    assert_eq!(error, Err(Problem::Other(CALLED_OFF.into())));
                    assert!(find().is_none() && !is_here());
                    println!("{kind}: called off");
                }
                make();
                let made = find().unwrap();
                let database = made.database.as_ref().unwrap();
                println!("{kind}: {} {:?} {:?}", database.version, made.ports, made.volumes);
                assert!(database.version.starts_with(version));
                assert_eq!((database.kind.as_str(), database.port), (kind, Some(port)));
                assert_eq!(database.password.as_ref(), Some(&new.password));
                assert_eq!(made.volumes, [new.volume()]);
                ask(true);
                delete(&made.id, false).unwrap();
                make();
                assert_eq!(ask(false), "42");
            }));
            if let Some(left) = find() {
                if result.is_err() {
                    println!("{}", tauri::async_runtime::block_on(docker_logs(left.id.clone())).unwrap());
                }
                delete(&left.id, true).unwrap();
            }
            assert_eq!(count_volumes(), volumes_before);
            if result.is_err() {
                failed.push(kind);
            }
        }
        assert!(failed.is_empty(), "{failed:?}");
    }
}
