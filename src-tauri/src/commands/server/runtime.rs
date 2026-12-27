use super::*;
use std::io;
use std::{
    collections::{BTreeSet, VecDeque},
    io::{BufRead, BufReader},
    os::windows::{
        io::{AsRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};
use tauri::Emitter;
use windows_sys::Win32::System::{JobObjects::*, ProcessStatus::*, Threading::*};
static RUN: Mutex<Option<Run>> = Mutex::new(None);
static LINES: LazyLock<Mutex<Lines>> = LazyLock::new(|| Mutex::new(Lines::default()));
#[derive(Default)]
struct Lines {
    id: String,
    seq: u64,
    tail: VecDeque<(u64, String)>,
    error: String,
}
struct Run {
    id: String,
    token: String,
    port: u16,
    job: OwnedHandle,
    input: Option<std::sync::mpsc::SyncSender<String>>,
    start: Instant,
    ready: bool,
    stopping: Option<Instant>,
    players: BTreeSet<String>,
    sample: (Instant, i64, f64, u64),
}
pub(super) fn job(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    // SAFETY: 句柄由系统创建，仅交给一个 OwnedHandle；配置在整个调用期间有效。
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let owner = OwnedHandle::from_raw_handle(raw);
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            std::ptr::addr_of!(info).cast(),
            std::mem::size_of_val(&info) as u32,
        ) == 0
            || AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(owner)
    }
}

impl Run {
    fn pids(&self) -> Vec<u32> {
        let mut buf = [0usize; 130];
        // SAFETY: aligned, bounded storage for two DWORDs followed by ULONG_PTR[] on x64.
        unsafe {
            if QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicProcessIdList,
                buf.as_mut_ptr().cast(),
                std::mem::size_of_val(&buf) as u32,
                std::ptr::null_mut(),
            ) == 0
            {
                return vec![];
            }
        }
        let count = unsafe { *buf.as_ptr().cast::<u32>().add(1) } as usize;
        buf[8 / std::mem::size_of::<usize>()..]
            .iter()
            .take(count)
            .map(|x| *x as u32)
            .collect()
    }
    fn measure(&mut self) {
        if self.sample.0.elapsed().as_millis() < 800 {
            return;
        }
        // SAFETY: initialized output structures, each successful OpenProcess has one CloseHandle.
        unsafe {
            let mut info: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = std::mem::zeroed();
            if QueryInformationJobObject(
                self.job.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                std::ptr::addr_of_mut!(info).cast(),
                std::mem::size_of_val(&info) as u32,
                std::ptr::null_mut(),
            ) == 0
            {
                return;
            }
            let t = info.TotalUserTime + info.TotalKernelTime;
            let cpu = (t - self.sample.1) as f64
                / 100_000.0
                / self.sample.0.elapsed().as_secs_f64()
                / thread::available_parallelism().map_or(1, usize::from) as f64;
            let mut mem = 0;
            for pid in self.pids() {
                let handle = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
                if handle.is_null() {
                    continue;
                }
                let mut counters: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                counters.cb = std::mem::size_of_val(&counters) as u32;
                if K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) != 0 {
                    mem += counters.WorkingSetSize as u64;
                }
                windows_sys::Win32::Foundation::CloseHandle(handle);
            }
            self.sample = (Instant::now(), t, cpu.clamp(0., 100.), mem);
        }
    }
}
pub(super) fn active() -> Option<String> {
    RUN.lock().unwrap().as_ref().map(|r| r.id.clone())
}
pub(super) fn session(port: u16) -> Option<(String, Vec<u32>)> {
    RUN.lock()
        .unwrap()
        .as_ref()
        .filter(|r| r.port == port && r.stopping.is_none())
        .map(|r| (r.token.clone(), r.pids()))
}
pub(super) fn status(after: u64, sample: bool) -> Value {
    let mut guard = RUN.lock().unwrap();
    let active=guard.as_mut().map(|r|{
        if sample {r.measure();}
        json!({"id":r.id,"port":r.port,"ready":r.ready,"seconds":r.start.elapsed().as_secs(),"players":r.players,"cpu":r.sample.2,"memory":r.sample.3,"stopping":r.stopping.is_some(),"force":r.stopping.is_some_and(|t|t.elapsed().as_secs()>=20)})
    });
    drop(guard);
    let lines = LINES.lock().unwrap();
    let delta: Vec<_> = lines
        .tail
        .iter()
        .filter(|(n, _)| *n > after)
        .map(|(_, s)| s)
        .collect();
    json!({"active":active,"id":lines.id,"error":lines.error,"seq":lines.seq,"lines":delta,"progress":*PROGRESS.lock().unwrap()})
}
pub(super) fn control(id: &str, op: &str, line: &str) -> AppResult<Value> {
    let mut guard = RUN.lock().unwrap();
    let r = guard
        .as_mut()
        .filter(|r| r.id == id)
        .ok_or_else(|| param("此服务器未运行"))?;
    if op == "force" {
        require(
            r.stopping.is_some_and(|t| t.elapsed().as_secs() >= 20),
            "正常停服超时后才能强制结束",
        )?;
        if unsafe { TerminateJobObject(r.job.as_raw_handle(), 1) } == 0 {
            return Err(err(std::io::Error::last_os_error()));
        }
        return Ok(Value::Null);
    }
    if op == "stop" {
        if r.stopping.is_none() {
            r.stopping = Some(Instant::now());
            // A stalled script may never consume stdin. Keep status and force-stop
            // available even when its pipe is full.
            if let Some(input) = r.input.take() {
                thread::spawn(move || {
                    let _ = input.send("save-all flush\r\nstop\r\n".to_owned());
                });
            }
        }
        return Ok(Value::Null);
    }
    let cmd = line.trim().trim_start_matches('/');
    require(
        !cmd.is_empty() && cmd.len() <= 2048 && !cmd.contains(['\n', '\r', '\0']),
        "请输入单行指令",
    )?;
    let input = r.input.as_mut().ok_or_else(|| param("正在停服"))?;
    input
        .try_send(format!("{cmd}\r\n"))
        .map_err(|_| param("控制台没有响应，请检查服务器脚本"))?;
    Ok(Value::Null)
}
fn words(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut value = String::new();
    let mut quote = false;
    for c in line.chars() {
        if c == '"' {
            quote = !quote;
        } else if c.is_whitespace() && !quote {
            if !value.is_empty() {
                args.push(std::mem::take(&mut value));
            }
        } else {
            value.push(c);
        }
    }
    if !value.is_empty() {
        args.push(value);
    }
    args
}
fn joined(values: &[String]) -> String {
    values
        .iter()
        .map(|v| {
            if v.contains(' ') {
                format!("\"{v}\"")
            } else {
                v.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn parse(source: &str) -> Value {
    let lines: Vec<_> = source
        .lines()
        .map(|l| l.trim().trim_start_matches('@'))
        .filter(|l| {
            !l.is_empty()
                && !l.starts_with("::")
                && !["echo ", "rem ", "pause", "chcp ", "cd /d \"%~dp0\""]
                    .iter()
                    .any(|x| l.to_lowercase().starts_with(x))
        })
        .collect();
    let mut out = json!({"complex":true});
    for line in &lines {
        let a = words(line);
        let Some(first) = a.first() else { continue };
        let file = Path::new(first)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        if !matches!(file.as_str(), "java" | "java.exe" | "javaw.exe") {
            continue;
        }
        let mut vm = vec![];
        let mut i = 1;
        let mut entry = String::new();
        let mut ram = 0;
        while i < a.len() {
            let arg = &a[i];
            let low = arg.to_lowercase();
            i += 1;
            if low == "-jar" {
                entry = a.get(i).cloned().unwrap_or_default();
                i += 1;
                break;
            }
            if low.starts_with('@')
                && (low.ends_with("win_args.txt")
                    || !a[i..].iter().any(|v| v.starts_with('@') || v == "-jar"))
            {
                entry = arg[1..].into();
                break;
            }
            if let Some(n) = low.strip_prefix("-xmx") {
                ram = n
                    .trim_end_matches(['m', 'g'])
                    .parse::<u32>()
                    .unwrap_or(0)
                    .saturating_mul(if n.ends_with('g') { 1024 } else { 1 });
            } else {
                vm.push(arg.clone());
            }
        }
        let rest: Vec<_> = a
            .iter()
            .skip(i)
            .filter(|v| !matches!(v.as_str(), "%*" | "nogui" | "--nogui"))
            .cloned()
            .collect();
        let entry = entry
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        let complex = lines.len() != 1
            || line
                .replace("%*", "")
                .contains(['&', '|', '>', '<', '%', '^', '!'])
            || entry.is_empty()
            || !entry.split('/').all(safe_name);
        out = json!({"complex":complex,"java":if Path::new(first).is_absolute(){first.as_str()}else{""},"ram":ram,"entry":entry,"jvm":joined(&vm),"args":joined(&rest)});
        break;
    }
    out
}
pub(super) fn accepted(s: &Server) -> bool {
    child(&s.dir, "eula.txt")
        .is_ok_and(|path| config::properties(&path).is_ok_and(|v| v["eula"] == "true"))
}
pub(super) fn script(s: &Server) -> AppResult<Value> {
    let name = s.script.to_lowercase();
    require(
        safe_name(&s.script)
            && (name.ends_with(".bat") || name.ends_with(".cmd"))
            && !name.contains(['%', '!', '^', '&']),
        "请选择服务器根目录中名称不含命令符的 BAT 或 CMD",
    )?;
    let path = child(&s.dir, &s.script)?;
    let raw = config::raw(&path)?;
    require(!raw.is_empty(), "脚本为空或不存在")?;
    let hash = ring::digest::digest(&ring::digest::SHA256, &raw)
        .as_ref()
        .iter()
        .map(|x| format!("{x:02x}"))
        .collect::<String>();
    let (source, codec) = config::decode(&raw)?;
    Ok(
        json!({"source":source,"hash":hash,"approved":hash==s.approved,"codec":codec,"parsed":parse(&source)}),
    )
}
fn classify(line: &str) -> Option<&'static str> {
    let l = line.to_lowercase();
    [
        ("failed to bind", "端口被占用，请更换端口或检查绑定地址"),
        ("address already in use", "此端口已被占用"),
        ("outofmemoryerror", "内存不足，请增加分配或减少模组"),
        ("could not reserve enough", "系统可用内存不足"),
        ("unsupportedclassversion", "Java 版本不匹配"),
        ("unable to access jarfile", "找不到服务端 JAR"),
        ("incompatible mod", "模组或前置依赖不兼容"),
        ("failed to load mods", "模组加载失败，请检查依赖"),
        ("agree to the eula", "请阅读并同意 Minecraft EULA"),
        ("session.lock", "世界正在被其他进程使用"),
    ]
    .into_iter()
    .find_map(|(k, v)| l.contains(k).then_some(v))
}
fn log_path(s: &Server) -> PathBuf {
    s.data().join("console.log")
}
pub(super) fn history(s: &Server) -> Vec<String> {
    use std::io::{Seek, SeekFrom};
    let Ok(mut f) = File::open(log_path(s)) else {
        return vec![];
    };
    let len = f.metadata().map_or(0, |m| m.len());
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(1024 * 1024)));
    let mut raw = vec![];
    let _ = f.take(1024 * 1024).read_to_end(&mut raw);
    let mut lines: Vec<_> = String::from_utf8_lossy(&raw)
        .lines()
        .rev()
        .take(1000)
        .map(str::to_owned)
        .collect();
    lines.reverse();
    lines
}
fn collect(
    reader: impl Read + Send + 'static,
    mut log: File,
    token: String,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut raw = vec![];
        loop {
            raw.clear();
            if !matches!(Read::by_ref(&mut reader).take(32768).read_until(b'\n',&mut raw),Ok(n) if n>0)
            {
                break;
            }
            let line = config::decode(&raw)
                .map_or_else(|_| String::from_utf8_lossy(&raw).into_owned(), |t| t.0);
            let line = line.trim_end();
            let _ = writeln!(log, "{line}");
            let mut guard = RUN.lock().unwrap();
            let Some(run) = guard.as_mut().filter(|r| r.token == token) else {
                break;
            };
            if line.contains("Done (") || line.contains("For help, type") {
                run.ready = true;
            }
            for action in [" joined the game", " left the game"] {
                if let Some((left, _)) = line.split_once(action) {
                    if let Some(name) = left.split_whitespace().last() {
                        if action.starts_with(" joined") {
                            run.players.insert(name.into());
                        } else {
                            run.players.remove(name);
                        }
                    }
                }
            }
            drop(guard);
            let mut lines = LINES.lock().unwrap();
            lines.seq += 1;
            let seq = lines.seq;
            if let Some(reason) = classify(line) {
                lines.error = reason.into();
            }
            if lines.tail.len() >= 1000 {
                lines.tail.pop_front();
            }
            lines.tail.push_back((seq, line.to_owned()));
        }
    })
}
pub(super) async fn start(app: AppHandle, s: &mut Server, p: &Value) -> AppResult<()> {
    s.validate()?;
    require(
        accepted(s) || yes(p, "eula"),
        "请本人阅读并同意 Minecraft EULA 后再启动",
    )?;
    let props = config::properties(&s.props()?)?;
    let port = props["server-port"]
        .as_str()
        .unwrap_or("25565")
        .parse::<u16>()
        .ok()
        .filter(|p| *p != 0)
        .ok_or_else(|| param("端口应为 1 至 65535"))?;
    require(
        std::net::TcpListener::bind(("0.0.0.0", port)).is_ok(),
        "端口已被占用，请更换端口",
    )?;
    let mut cmd = if s.original {
        let info = script(s)?;
        require(
            yes(&info, "approved") || text(p, "approve") == text(&info, "hash"),
            "启动脚本尚未确认或已修改，请重新查看原文",
        )?;
        s.approved = text(&info, "hash").into();
        let mut cmd = Command::new(
            PathBuf::from(
                std::env::var_os("SystemRoot").ok_or_else(|| param("未找到 Windows 系统目录"))?,
            )
            .join("System32")
            .join("cmd.exe"),
        );
        cmd.args(["/D", "/V:OFF", "/S", "/C"])
            .raw_arg(format!("\"\".\\{}\"\"", s.script));
        cmd
    } else {
        require(
            !s.entry.is_empty() && child(&s.dir, &s.entry)?.is_file(),
            "请选择有效的服务端 JAR 或参数文件",
        )?;
        if s.java.is_empty() {
            progress("匹配 Java 运行时", 0, 0);
            require(!s.mc.is_empty(), "请选择 Minecraft 版本或指定 Java 路径")?;
            s.java = java::ensure_java_for_version(Some(&app), &s.mc).await?.path;
        }
        let java = Path::new(&s.java);
        require(
            java.is_absolute()
                && java.is_file()
                && java.file_name().is_some_and(|f| {
                    f.eq_ignore_ascii_case("java.exe") || f.eq_ignore_ascii_case("javaw.exe")
                }),
            "请选择 java.exe 的完整路径",
        )?;
        let mut cmd = Command::new(java);
        cmd.args(words(&s.jvm)).arg(format!("-Xmx{}M", s.ram));
        if s.entry.to_lowercase().ends_with(".jar") {
            cmd.arg("-jar").arg(&s.entry);
        } else {
            require(
                s.entry.ends_with(".txt"),
                "启动入口仅支持 JAR 或 .txt 参数文件",
            )?;
            cmd.arg(format!("@{}", s.entry));
        }
        cmd.args(words(&s.args)).arg("nogui");
        cmd
    };
    check()?;
    fs::create_dir_all(s.data())?;
    let path = log_path(s);
    if path.metadata().is_ok_and(|m| m.len() > 16 * 1024 * 1024) {
        fs::rename(&path, s.data().join(format!("console-{}.log", uid())))?;
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let log2 = log.try_clone()?;
    if !accepted(s) {
        write_atomic(&child(&s.dir, "eula.txt")?, b"eula=true\r\n")?;
    }
    let mut proc = cmd
        .current_dir(&s.dir)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| err(format!("无法启动服务端：{e}")))?;
    let job = job(&proc).inspect_err(|_| {
        let _ = proc.kill();
    })?;
    let token = format!("server-{}", uid());
    let id = s.id.clone();
    let now = Instant::now();
    {
        let mut lines = LINES.lock().unwrap();
        *lines = Lines {
            id: id.clone(),
            seq: lines.seq + 1,
            ..Default::default()
        };
    }
    let (input, commands) = std::sync::mpsc::sync_channel::<String>(16);
    let mut stdin = proc.stdin.take().unwrap();
    thread::spawn(move || {
        for line in commands {
            if stdin
                .write_all(line.as_bytes())
                .and_then(|_| stdin.flush())
                .is_err()
            {
                break;
            }
        }
    });
    *RUN.lock().unwrap() = Some(Run {
        id: id.clone(),
        token: token.clone(),
        port,
        job,
        input: Some(input),
        start: now,
        ready: false,
        stopping: None,
        players: BTreeSet::new(),
        sample: (now, 0, 0., 0),
    });
    let out = collect(proc.stdout.take().unwrap(), log, token.clone());
    let errors = collect(proc.stderr.take().unwrap(), log2, token);
    thread::spawn(move || {
        let code = proc.wait().ok().and_then(|s| s.code());
        // A BAT can start Java in a separate child and return immediately.
        while RUN
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|r| !r.pids().is_empty())
        {
            thread::sleep(Duration::from_millis(350));
        }
        let _ = out.join();
        let _ = errors.join();
        let mut guard = RUN.lock().unwrap();
        let previous = guard.take();
        let mut lines = LINES.lock().unwrap();
        if previous.is_some_and(|r| r.stopping.is_none())
            && code != Some(0)
            && lines.error.is_empty()
        {
            lines.error = format!("服务端异常退出（{}），请查看控制台", code.unwrap_or(-1));
        }
        let _ = app.emit("server-exit", json!({"id":id,"error":lines.error}));
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parse_only_simple_java_invocations() {
        let p=parse("@echo off\r\n\"C:\\Program Files\\Java\\bin\\java.exe\" -Xms1G -Xmx4G -jar \"my server.jar\" nogui\r\npause");
        assert_eq!(p["entry"], "my server.jar");
        assert_eq!(p["ram"], 4096);
        assert_eq!(p["jvm"], "-Xms1G");
        assert_eq!(p["complex"], false);
        let forge=parse("java @user_jvm_args.txt @libraries/net/minecraftforge/forge/1.20.1-47.3.0/win_args.txt %*");
        assert_eq!(forge["jvm"], "@user_jvm_args.txt");
        assert!(text(&forge, "entry").ends_with("win_args.txt"));
        assert_eq!(parse("set NAME=app\njava -jar %NAME%.jar")["complex"], true);
        assert_eq!(parse("call other.cmd")["complex"], true);
    }
}
