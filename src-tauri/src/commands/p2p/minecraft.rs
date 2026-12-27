//! 只允许本启动器拉起并由用户主动开放的 Java 版世界。
use std::{io, net::Ipv4Addr, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use windows_sys::Win32::{
    Foundation::ERROR_INSUFFICIENT_BUFFER,
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID,
        TCP_TABLE_OWNER_PID_CONNECTIONS, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::{AF_INET, AF_INET6},
};

use crate::commands::launch;
use crate::error::{AppError, AppResult};

#[derive(Clone)]
pub(super) struct World {
    pub port: u16,
    pub pid: u32,
    pub started_at: String,
}

impl World {
    pub async fn select(port: u16) -> AppResult<Self> {
        let state = launch::get_game_state()
            .data
            .filter(|s| s.running && s.pid != 0)
            .ok_or_else(|| {
                AppError::param("请先用 XML 启动游戏，再在单人世界中选择「对局域网开放」。")
            })?;
        let world = Self {
            port,
            pid: state.pid,
            started_at: state.started_at,
        };
        if !world.is_open() {
            return Err(AppError::param(
                "当前游戏没有开放此端口。请填写游戏聊天栏显示的局域网端口。",
            ));
        }
        if !matches!(
            timeout(Duration::from_secs(4), world.check_status()).await,
            Ok(Ok(()))
        ) {
            return Err(AppError::param(
                "未收到 Minecraft Java 版世界的状态响应，请确认端口和游戏状态。",
            ));
        }
        Ok(world)
    }

    pub async fn dedicated(port:u16)->AppResult<Self>{
        let (token,pids)=crate::commands::server::session(port).ok_or_else(||AppError::param("请先启动服务器"))?;
        for pid in pids {
            let world=Self{port,pid,started_at:token.clone()};
            if world.is_open() && matches!(timeout(Duration::from_secs(4),world.check_status()).await,Ok(Ok(()))){return Ok(world);}
        }
        Err(AppError::param("未收到当前服务器的 Minecraft 响应，请等待加载完成并检查端口与 enable-status"))
    }

    pub fn is_open(&self) -> bool {
        if self.started_at.starts_with("server-") {
            return crate::commands::server::session(self.port).is_some_and(|(token,pids)|token==self.started_at && pids.contains(&self.pid)) && self.owns_port(None);
        }
        #[cfg(test)]
        if self.pid == std::process::id() && self.started_at == "local-test" {
            return self.owns_port(None);
        }
        launch::get_game_state().data.is_some_and(|s| {
            s.running
                && s.pid == self.pid
                && s.started_at == self.started_at
                && self.owns_port(None)
        })
    }

    // 确认监听者归属，也在打开连接后按两端端口复查一次，防止监听端口刚好被复用。
    fn owns_port(&self, client: Option<u16>) -> bool {
        if self.port == 0 || self.pid == 0 {
            return false;
        }
        let kind = if client.is_some() {
            TCP_TABLE_OWNER_PID_CONNECTIONS
        } else {
            TCP_TABLE_OWNER_PID_LISTENER
        };
        for family in [AF_INET, AF_INET6] {
            let mut size = 0;
            let mut buf = Vec::<u32>::new();
            for _ in 0..3 {
                let ptr = if buf.is_empty() {
                    std::ptr::null_mut()
                } else {
                    buf.as_mut_ptr().cast()
                };
                // SAFETY: buffer length is supplied in bytes, with u32 alignment for both MIB row types.
                let rc = unsafe { GetExtendedTcpTable(ptr, &mut size, 0, family as u32, kind, 0) };
                if rc == ERROR_INSUFFICIENT_BUFFER {
                    buf.resize((size as usize).div_ceil(4), 0);
                    continue;
                }
                if rc != 0 || buf.is_empty() {
                    break;
                }
                let row_size = if family == AF_INET {
                    std::mem::size_of::<MIB_TCPROW_OWNER_PID>()
                } else {
                    std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>()
                };
                for words in buf[1..].chunks_exact(row_size / 4).take(buf[0] as usize) {
                    // SAFETY: each chunk holds a complete initialized MIB row made of u8/u32 fields.
                    let (pid, local, remote) = if family == AF_INET {
                        let row = unsafe { &*words.as_ptr().cast::<MIB_TCPROW_OWNER_PID>() };
                        (row.dwOwningPid, row.dwLocalPort, row.dwRemotePort)
                    } else {
                        let row = unsafe { &*words.as_ptr().cast::<MIB_TCP6ROW_OWNER_PID>() };
                        (row.dwOwningPid, row.dwLocalPort, row.dwRemotePort)
                    };
                    if pid == self.pid
                        && u16::from_be(local as u16) == self.port
                        && client.is_none_or(|p| p == u16::from_be(remote as u16))
                    {
                        return true;
                    }
                }
                break;
            }
        }
        false
    }

    pub async fn connect(&self) -> io::Result<TcpStream> {
        if !self.is_open() {
            return Err(invalid());
        }
        let socket = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await?;
        if !self.owns_port(Some(socket.local_addr()?.port())) {
            return Err(invalid());
        }
        socket.set_nodelay(true)?;
        Ok(socket)
    }

    // Java 版 Server List Ping，握手后仅请求状态，不登录，不使用账号。
    pub(super) async fn check_status(&self) -> io::Result<()> {
        let mut stream = self.connect().await?;
        let [hi, lo] = self.port.to_be_bytes();
        stream.write_all(b"\x10\x00\xff\x05\x09localhost").await?;
        stream.write_all(&[hi, lo, 1, 1, 0]).await?;
        let bytes = packet(&mut stream, 131_072).await?;
        let mut cursor = &bytes[..];
        if varint(&mut cursor).await? != 0 || varint(&mut cursor).await? as usize != cursor.len() {
            return Err(invalid());
        }
        let status: serde_json::Value = serde_json::from_slice(cursor).map_err(|_| invalid())?;
        if !status["version"]["protocol"].is_number() || status.get("description").is_none() {
            return Err(invalid());
        }
        Ok(())
    }
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "无效的 Minecraft 世界或握手")
}

async fn varint(input: &mut (impl AsyncRead + Unpin)) -> io::Result<u32> {
    let mut value = 0;
    for shift in (0..35).step_by(7) {
        let b = input.read_u8().await?;
        if shift == 28 && b > 15 {
            return Err(invalid());
        }
        value |= u32::from(b & 0x7f) << shift;
        if b < 128 {
            return Ok(value);
        }
    }
    Err(invalid())
}

async fn packet(input: &mut (impl AsyncRead + Unpin), limit: usize) -> io::Result<Vec<u8>> {
    let size = varint(input).await? as usize;
    if size == 0 || size > limit {
        return Err(invalid());
    }
    let mut data = vec![0u8; size];
    input.read_exact(&mut data).await?;
    Ok(data)
}

/// 首包必须是合法的 Java 版状态查询、登录或服务器转移握手。
pub(super) async fn handshake(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Vec<u8>> {
    let bytes = packet(input, 2048).await?;
    let mut cursor = &bytes[..];
    if varint(&mut cursor).await? != 0 {
        return Err(invalid());
    }
    varint(&mut cursor).await?;
    let len = varint(&mut cursor).await? as usize;
    if !(1..=1020).contains(&len)
        || cursor.len() != len + 3
        || std::str::from_utf8(&cursor[..len]).is_err()
        || !(1..=3).contains(&cursor[len + 2])
    {
        return Err(invalid());
    }
    let mut frame = Vec::with_capacity(bytes.len() + 2);
    if bytes.len() >= 128 {
        frame.extend_from_slice(&[(bytes.len() as u8) | 128, (bytes.len() >> 7) as u8]);
    } else {
        frame.push(bytes.len() as u8);
    }
    frame.extend(bytes);
    Ok(frame)
}
