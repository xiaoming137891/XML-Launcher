//! EasyTier 只负责建立第二条点对点路径。房间鉴权、加密及选路仍由 iroh 完成。
use super::{loopback, Pass};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use rand::{rngs::OsRng, Rng};
use ring::digest::{self, SHA256};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    path::Path,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::Duration,
};

// 公共节点只参与发现和打洞，禁止经它们中转游戏流量。
const ENTRIES: [&str; 4] = [
    "https://etnode.zkitefly.eu.org/node1",
    "wss://bja-etpbc.teleseon.cn",
    "wss://et.w0m.top",
    "wss://et-pub.lctn.top",
];
const CORE_HASH: &str = "e0b4c1fdb1041e179235451ad6433d691e4b2978e87e8c762db48cb7baa747a9";
const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const HOST: &str = "10.126.0.1";

pub(super) enum Assist {
    Off(&'static str),
    Running {
        process: Process,
        bridge: Option<loopback::Bridge>,
        forward: Option<SocketAddr>,
    },
}

#[derive(Copy, Clone)]
pub(super) enum Network {
    Public,
    #[cfg(test)]
    Local(SocketAddr),
}

impl Assist {
    pub(super) fn status(&self) -> &'static str {
        match self {
            Self::Off(reason) => reason,
            Self::Running { process, .. } if process.alive() => "active",
            Self::Running { .. } => "failed",
        }
    }

    pub(super) fn owns(&self, addr: &iroh::TransportAddr) -> bool {
        let iroh::TransportAddr::Ip(ip) = addr else {
            return false;
        };
        matches!(self, Self::Running { forward, bridge, .. } if
            forward.as_ref() == Some(ip) || bridge.as_ref().is_some_and(|b| b.owns(ip)))
    }

    pub(super) fn forward(&self) -> Option<SocketAddr> {
        match self {
            Self::Running { forward, .. } => *forward,
            _ => None,
        }
    }

    pub(super) async fn start(secret: Pass, host_port: Option<u16>, network: Network) -> Self {
        #[cfg(test)]
        let base = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        #[cfg(not(test))]
        let base = if cfg!(debug_assertions) {
            crate::util::launcher_base_dir()
        } else {
            crate::util::exe_dir()
        };
        let path = base.join("EasyTier").join("easytier-core.exe");
        if !path.is_file() {
            return Self::Off("missing");
        }
        let (bridge, forward) = match host_port {
            Some(port) => match loopback::Bridge::start(port).await {
                Ok(bridge) => (Some(bridge), None),
                Err(_) => return Self::Off("failed"),
            },
            None => match UdpSocket::bind((LOCAL, 0)).and_then(|s| s.local_addr()) {
                Ok(addr) => (None, Some(addr)),
                Err(_) => return Self::Off("failed"),
            },
        };
        // 哈希校验和进程创建不占用异步运行时。取消时，返回值会立即释放子进程。
        let spawn =
            tokio::task::spawn_blocking(move || Process::start(&path, secret, forward, network));
        let Ok(Ok(process)) = spawn.await else {
            return Self::Off("failed");
        };
        if let Some(addr) = forward {
            // 先探测真实回包，避免 QUIC 握手在辅助路径可用前就选定远端中继。
            if !loopback::wait_ready(addr).await {
                return Self::Off(if process.alive() {
                    "unavailable"
                } else {
                    "failed"
                });
            }
        } else {
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
        if !process.alive() {
            return Self::Off("failed");
        }
        Self::Running {
            process,
            bridge,
            forward,
        }
    }
}

fn config(secret: &Pass, hosting: bool) -> String {
    let id = digest::digest(&SHA256, secret);
    let mut cfg = format!(
        r#"
[network_identity]
network_name = "xml-{}"
network_secret = "{}"
[[acl.acl_v1.chains]]
name = "local"
chain_type = 1
enabled = true
default_action = 2
"#,
        URL_SAFE_NO_PAD.encode(&id.as_ref()[..16]),
        URL_SAFE_NO_PAD.encode(secret)
    );
    if hosting {
        cfg.push_str(&format!(
            r#"
[[acl.acl_v1.chains.rules]]
name = "room"
priority = 1000
enabled = true
protocol = 2
ports = ["{}"]
action = 1
"#,
            loopback::HOST_PORT
        ));
    }
    cfg.push_str(
        r#"
[[acl.acl_v1.chains]]
name = "no_forward"
chain_type = 3
enabled = true
default_action = 2
"#,
    );
    cfg
}

// Windows 打开时拒绝其他写入和删除，直到已验证的映像完成启动。
fn verified_file(path: &Path) -> io::Result<File> {
    let mut opts = OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(1); // FILE_SHARE_READ
    }
    let mut file = opts.open(path)?;
    if file.metadata()?.len() != 23_733_760 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut hash = digest::Context::new(&SHA256);
    let mut buf = [0u8; 32768];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    let actual: String = hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if actual != CORE_HASH {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(file)
}

pub(super) struct Process {
    child: Mutex<Child>,
    #[cfg(windows)]
    _job: std::os::windows::io::OwnedHandle,
}

#[cfg(windows)]
fn job(child: &Child) -> io::Result<std::os::windows::io::OwnedHandle> {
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

impl Process {
    fn alive(&self) -> bool {
        self.child
            .lock()
            .is_ok_and(|mut c| matches!(c.try_wait(), Ok(None)))
    }

    fn start(
        path: &Path,
        secret: Pass,
        forward: Option<SocketAddr>,
        network: Network,
    ) -> io::Result<Self> {
        let _guard = verified_file(path)?;
        let mut cmd = Command::new(path);
        cmd.current_dir(path.parent().ok_or(io::ErrorKind::InvalidInput)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        for (key, _) in std::env::vars_os() {
            let upper = key.to_string_lossy().to_ascii_uppercase();
            if upper.starts_with("ET_") || upper.starts_with("EASYTIER_") {
                cmd.env_remove(key);
            }
        }
        let rpc = TcpListener::bind((LOCAL, 0))?.local_addr()?;
        cmd.args([
            "--config-file",
            "-",
            "--no-tun",
            "--p2p-only",
            "--disable-env-parsing",
            "--disable-upnp",
            "--disable-relay-data",
            "--disable-kcp-input",
            "--disable-quic-input",
            "--disable-relay-quic",
            "--disable-relay-kcp",
            "--relay-all-peer-rpc=false",
            "--relay-network-whitelist",
            "--bind-device",
            "false",
            "--hostname",
            "XML",
            "--rpc-portal-whitelist",
            "127.0.0.1/32",
            "--rpc-portal",
        ])
        .arg(rpc.to_string());
        if let Some(addr) = forward {
            let ip = format!(
                "10.126.{}.{}/16",
                OsRng.gen_range(1..=254),
                OsRng.gen_range(1..=254)
            );
            cmd.arg("--ipv4")
                .arg(ip)
                .arg("--port-forward")
                .arg(format!("udp://{addr}/{HOST}:{}", loopback::HOST_PORT));
        } else {
            cmd.arg("--ipv4").arg(format!("{HOST}/16"));
        }
        match network {
            Network::Public => {
                cmd.args(["--no-listener", "--peers"]).args(ENTRIES);
            }
            #[cfg(test)]
            Network::Local(addr) => {
                assert!(addr.ip().is_loopback());
                cmd.args([
                    "--stun-servers",
                    "--stun-servers-v6",
                    "--tcp-stun-servers",
                    "--disable-tcp-hole-punching",
                    "--disable-udp-hole-punching",
                    "--disable-ipv6",
                ]);
                if forward.is_some() {
                    cmd.args(["--no-listener", "--peers"]);
                } else {
                    cmd.arg("--listeners");
                }
                cmd.arg(format!("tcp://{addr}"));
            }
        }
        let mut child = cmd.spawn()?;
        #[cfg(windows)]
        let owner = job(&child).inspect_err(|_| {
            let _ = child.kill();
            let _ = child.wait();
        })?;
        let input = child.stdin.take();
        let process = Self {
            child: Mutex::new(child),
            #[cfg(windows)]
            _job: owner,
        };
        input
            .ok_or(io::ErrorKind::BrokenPipe)?
            .write_all(config(&secret, forward.is_none()).as_bytes())?;
        Ok(process)
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let child = self.child.get_mut().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_guest_service_and_only_one_host_port() {
        let a = config(&[1; 16], true);
        let b = config(&[2; 16], false);
        assert_eq!(a.matches("action = 1").count(), 1);
        assert_eq!(a.matches("default_action = 2").count(), 2);
        assert!(!b.contains("action = 1"));
        assert!(!b.contains("ports ="));
        assert_eq!(
            ENTRIES
                .iter()
                .collect::<std::collections::HashSet<_>>()
                .len(),
            4
        );
        assert!(verified_file(Path::new("Cargo.toml")).is_err());
    }
}
