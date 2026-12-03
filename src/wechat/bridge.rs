//! 【微信接入】【TUI 异步客户端】负责发现或异步拉起独立的 `agy-tui wechat daemon` 守护进程，
//! 通过本地 IPC 注册当前 `agy-tui` 实例、同步会话状态、收发微信消息并在断线时自动重连。

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, watch};

use crate::clipboard::LoadedImage;

use super::ipc::{
    BrokerToClient, ClientToBroker, InstanceActivity, OutboundKind, project_name_from_cwd,
};
use super::store::{default_state_dir, load_account, load_broker_endpoint};
use super::{WechatBridgeState, WechatEvent};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(800);
const REGISTER_REPLY_TIMEOUT: Duration = Duration::from_secs(5);
const DAEMON_BOOT_POLL_INTERVAL: Duration = Duration::from_millis(150);
const DAEMON_BOOT_MAX_ATTEMPTS: usize = 30;
const RECONNECT_BACKOFF: Duration = Duration::from_secs(2);

/// 注册到 Broker 时携带的当前会话初始元数据。
#[derive(Debug, Clone)]
pub struct InitialSessionMeta {
    pub cwd: String,
    pub session_id: Option<String>,
    pub title: Option<String>,
    pub model: Option<String>,
    pub activity: InstanceActivity,
}

/// TUI 侧微信 Broker 连接句柄（所有方法非阻塞，不阻塞终端渲染与键盘事件循环）。
pub struct WechatBridgeHandle {
    cmd_tx: mpsc::UnboundedSender<ClientToBroker>,
    shutdown_tx: watch::Sender<bool>,
}

impl WechatBridgeHandle {
    /// 向 Broker 同步当前实例的最新工作区、模型、ACP 会话 ID、标题与活动状态。
    ///
    /// 参数:
    /// - `cwd`: 当前工作目录路径
    /// - `session_id`: 当前 ACP 会话 ID
    /// - `title`: 当前会话标题
    /// - `model`: 当前模型展示名称
    /// - `activity`: 当前交互活动状态
    pub fn update_state(
        &self,
        cwd: String,
        session_id: Option<String>,
        title: Option<String>,
        model: Option<String>,
        activity: InstanceActivity,
    ) {
        let project_name = project_name_from_cwd(&cwd);
        let _ = self.cmd_tx.send(ClientToBroker::UpdateState {
            cwd: Some(cwd),
            project_name: Some(project_name),
            session_id,
            title,
            model,
            activity,
        });
    }

    /// 请求 Broker 将本轮末条正文、权限卡或提问卡带实例来源标识推送给微信用户。
    ///
    /// 参数:
    /// - `kind`: 推送消息类别
    /// - `text`: 待推送文本
    ///
    /// 返回:
    /// - 成功入队返回 `true`
    pub fn send_outbound(&self, kind: OutboundKind, text: String) -> bool {
        if text.trim().is_empty() {
            return false;
        }
        self.cmd_tx
            .send(ClientToBroker::SendOutbound { kind, text })
            .is_ok()
    }

    /// 请求 Broker 向指定微信用户发送即时回执（如权限审批结果、表单纠错提示），不抢占最近会话焦点。
    ///
    /// 参数:
    /// - `to_user_id`: 目标微信用户 ID
    /// - `context_token`: 可选上下文 token
    /// - `text`: 回执内容
    ///
    /// 返回:
    /// - 成功入队返回 `true`
    pub fn send_direct(
        &self,
        to_user_id: String,
        context_token: Option<String>,
        text: String,
    ) -> bool {
        if to_user_id.trim().is_empty() || text.trim().is_empty() {
            return false;
        }
        self.cmd_tx
            .send(ClientToBroker::SendDirect {
                to_user_id,
                context_token,
                text,
            })
            .is_ok()
    }

    /// 优雅通知 Broker 注销当前实例并关闭本地客户端协程。
    pub fn stop(&self) {
        let _ = self.cmd_tx.send(ClientToBroker::Unregister);
        let _ = self.shutdown_tx.send(true);
    }

    /// 构造用于单元测试的虚拟桥接句柄，直接暴露发往 Broker 的命令通道供断言。
    #[cfg(test)]
    pub fn dummy_for_test(cmd_tx: mpsc::UnboundedSender<ClientToBroker>) -> Self {
        let (shutdown_tx, _shutdown_rx) = watch::channel(false);
        Self {
            cmd_tx,
            shutdown_tx,
        }
    }
}

/// 【微信接入】【异步连接或拉起守护】校验本地账号后在独立 Tokio 任务中连接共享微信 Broker。
///
/// 参数:
/// - `meta`: 当前 `agy-tui` 会话的初始目录、标题与活动状态
/// - `event_tx`: 主循环微信事件发送端
///
/// 返回:
/// - 账号有效时返回 `(Some(handle), WechatBridgeState::Starting)`；
///   未登录或状态目录异常时返回 `(None, 状态)`，且不拉起任何守护进程
pub fn spawn_bridge(
    meta: InitialSessionMeta,
    event_tx: mpsc::UnboundedSender<WechatEvent>,
) -> (Option<WechatBridgeHandle>, WechatBridgeState) {
    let state_dir = match default_state_dir() {
        Ok(dir) => dir,
        Err(err) => return (None, WechatBridgeState::Error(err.to_string())),
    };
    match load_account(&state_dir) {
        Ok(Some(_)) => {}
        Ok(None) => return (None, WechatBridgeState::NotLoggedIn),
        Err(err) => return (None, WechatBridgeState::Error(format!("{err:#}"))),
    }

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);

    // 1. 异步运行连接、按需拉起守护与断线重连循环，完全不阻塞 TUI 启动
    tokio::spawn(run_bridge_loop(
        state_dir,
        meta,
        event_tx,
        cmd_rx,
        shutdown_rx,
    ));

    (
        Some(WechatBridgeHandle {
            cmd_tx,
            shutdown_tx,
        }),
        WechatBridgeState::Starting,
    )
}

async fn run_bridge_loop(
    state_dir: PathBuf,
    mut meta: InitialSessionMeta,
    event_tx: mpsc::UnboundedSender<WechatEvent>,
    mut cmd_rx: mpsc::UnboundedReceiver<ClientToBroker>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut ever_connected = false;

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        // 1. 若账号已被注销，主动停止重连循环
        if !matches!(load_account(&state_dir), Ok(Some(_))) {
            let _ = event_tx.send(WechatEvent::StatusChanged(WechatBridgeState::NotLoggedIn));
            break;
        }

        // 2. 尝试连接既有 Broker，不存在或不可达时异步拉起独立守护进程
        let connected = match connect_or_spawn_broker(&state_dir, &mut shutdown_rx).await {
            Ok(Some(pair)) => pair,
            Ok(None) => break,
            Err(err) => {
                let _ = event_tx.send(WechatEvent::StatusChanged(WechatBridgeState::Error(
                    format!("{err:#}"),
                )));
                sleep_or_shutdown(&mut shutdown_rx, RECONNECT_BACKOFF).await;
                continue;
            }
        };

        // 3. 建立单次会话连接并收发帧；若非主动停机断开则自动重连
        match run_connected_session(
            connected.0,
            connected.1,
            &mut meta,
            &event_tx,
            &mut cmd_rx,
            &mut shutdown_rx,
        )
        .await
        {
            Ok(SessionExit::RequestedShutdown) => break,
            Ok(SessionExit::Disconnected) => {
                ever_connected = true;
                if *shutdown_rx.borrow() {
                    break;
                }
                let _ = event_tx.send(WechatEvent::StatusChanged(WechatBridgeState::Starting));
                sleep_or_shutdown(&mut shutdown_rx, RECONNECT_BACKOFF).await;
            }
            Err(err) => {
                if *shutdown_rx.borrow() {
                    break;
                }
                if !ever_connected {
                    let _ = event_tx.send(WechatEvent::StatusChanged(WechatBridgeState::Error(
                        format!("{err:#}"),
                    )));
                }
                sleep_or_shutdown(&mut shutdown_rx, RECONNECT_BACKOFF).await;
            }
        }
    }
}

enum SessionExit {
    RequestedShutdown,
    Disconnected,
}

async fn run_connected_session(
    stream: TcpStream,
    token: String,
    meta: &mut InitialSessionMeta,
    event_tx: &mpsc::UnboundedSender<WechatEvent>,
    cmd_rx: &mut mpsc::UnboundedReceiver<ClientToBroker>,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<SessionExit> {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();

    // 1. 发送 Register 首帧并等待 Broker 分配稳定短编号 `#instance_id`
    let register = ClientToBroker::Register {
        token,
        cwd: meta.cwd.clone(),
        project_name: project_name_from_cwd(&meta.cwd),
        session_id: meta.session_id.clone(),
        title: meta.title.clone(),
        model: meta.model.clone(),
        activity: meta.activity,
    };
    write_frame(&mut write_half, &register).await?;

    let first_line = tokio::time::timeout(REGISTER_REPLY_TIMEOUT, lines.next_line())
        .await
        .context("等待微信守护注册响应超时")?
        .context("读取微信守护注册响应失败")?
        .ok_or_else(|| anyhow::anyhow!("微信守护在注册握手时断开"))?;
    let first_frame: BrokerToClient =
        serde_json::from_str(&first_line).context("解析微信守护注册响应失败")?;
    let BrokerToClient::Registered {
        instance_id,
        account_id,
        ..
    } = first_frame
    else {
        bail!("微信守护返回了非法的首帧响应");
    };

    let _ = event_tx.send(WechatEvent::StatusChanged(WechatBridgeState::Running {
        instance_id,
        account_id: account_id.clone(),
    }));

    // 2. 双向转发主循环：上行同步状态与出站消息，下行接收路由入站消息与守护告警
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    let _ = write_frame(&mut write_half, &ClientToBroker::Unregister).await;
                    return Ok(SessionExit::RequestedShutdown);
                }
            }
            maybe_cmd = cmd_rx.recv() => {
                let Some(cmd) = maybe_cmd else {
                    let _ = write_frame(&mut write_half, &ClientToBroker::Unregister).await;
                    return Ok(SessionExit::RequestedShutdown);
                };
                if let ClientToBroker::UpdateState {
                    ref cwd,
                    ref session_id,
                    ref title,
                    ref model,
                    activity,
                    ..
                } = cmd
                {
                    if let Some(new_cwd) = cwd {
                        meta.cwd = new_cwd.clone();
                    }
                    meta.session_id = session_id.clone();
                    meta.title = title.clone();
                    meta.model = model.clone();
                    meta.activity = activity;
                }
                let is_unregister = matches!(cmd, ClientToBroker::Unregister);
                if write_frame(&mut write_half, &cmd).await.is_err() {
                    return Ok(if is_unregister {
                        SessionExit::RequestedShutdown
                    } else {
                        SessionExit::Disconnected
                    });
                }
                if is_unregister {
                    return Ok(SessionExit::RequestedShutdown);
                }
            }
            next_line = lines.next_line() => {
                let Ok(Some(line)) = next_line else {
                    return Ok(SessionExit::Disconnected);
                };
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let Ok(frame) = serde_json::from_str::<BrokerToClient>(trimmed) else {
                    continue;
                };
                match frame {
                    BrokerToClient::Inbound {
                        from_user_id,
                        context_token,
                        text,
                        images,
                    } => {
                        let loaded: Vec<LoadedImage> =
                            images.into_iter().map(LoadedImage::from).collect();
                        if event_tx
                            .send(WechatEvent::Inbound {
                                from_user_id,
                                context_token,
                                text,
                                images: loaded,
                            })
                            .is_err()
                        {
                            return Ok(SessionExit::RequestedShutdown);
                        }
                    }
                    BrokerToClient::DaemonStatus { expired, message } => {
                        let st = if expired {
                            WechatBridgeState::SessionExpired {
                                account_id: account_id.clone(),
                            }
                        } else {
                            WechatBridgeState::Error(message)
                        };
                        let _ = event_tx.send(WechatEvent::StatusChanged(st));
                    }
                    BrokerToClient::OutboundError { error } => {
                        let _ = event_tx.send(WechatEvent::OutboundError(error));
                    }
                    BrokerToClient::Registered { .. } => {}
                }
            }
        }
    }
}

/// 尝试连接已有 Broker；不可达时拉起独立 `agy-tui wechat daemon` 子进程并等待其就绪。
async fn connect_or_spawn_broker(
    state_dir: &Path,
    shutdown_rx: &mut watch::Receiver<bool>,
) -> Result<Option<(TcpStream, String)>> {
    if let Some(pair) = try_connect_existing(state_dir).await {
        return Ok(Some(pair));
    }

    spawn_detached_daemon()?;

    for _ in 0..DAEMON_BOOT_MAX_ATTEMPTS {
        if *shutdown_rx.borrow() {
            return Ok(None);
        }
        sleep_or_shutdown(shutdown_rx, DAEMON_BOOT_POLL_INTERVAL).await;
        if *shutdown_rx.borrow() {
            return Ok(None);
        }
        if let Some(pair) = try_connect_existing(state_dir).await {
            return Ok(Some(pair));
        }
    }
    bail!("启动微信守护进程超时，请检查账号凭证或手动运行 `agy-tui wechat status`")
}

async fn try_connect_existing(state_dir: &Path) -> Option<(TcpStream, String)> {
    let ep = load_broker_endpoint(state_dir).ok()??;
    if ep.port == 0 || ep.token.trim().is_empty() {
        return None;
    }
    let stream = tokio::time::timeout(
        CONNECT_TIMEOUT,
        TcpStream::connect(("127.0.0.1", ep.port)),
    )
    .await
    .ok()?
    .ok()?;
    Some((stream, ep.token))
}

/// 【微信接入】【脱离终端拉起守护】以独立会话进程方式启动 `agy-tui wechat daemon`，
/// 避免首个 `agy-tui` 退出时连带杀死仍在服务其他实例的共享守护进程。
fn spawn_detached_daemon() -> Result<()> {
    let exe = std::env::current_exe().context("无法获取当前 agy-tui 可执行文件路径")?;
    let mut cmd = std::process::Command::new(exe);
    cmd.args(["wechat", "daemon"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(|| {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
    }

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
        cmd.creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
    }

    let _child = cmd.spawn().context("无法拉起独立微信守护进程")?;
    Ok(())
}

async fn write_frame(
    write_half: &mut tokio::net::tcp::OwnedWriteHalf,
    frame: &ClientToBroker,
) -> Result<()> {
    let mut payload = serde_json::to_string(frame)?;
    payload.push('\n');
    write_half.write_all(payload.as_bytes()).await?;
    write_half.flush().await?;
    Ok(())
}

async fn sleep_or_shutdown(shutdown_rx: &mut watch::Receiver<bool>, delay: Duration) {
    tokio::select! {
        _ = shutdown_rx.changed() => {}
        _ = tokio::time::sleep(delay) => {}
    }
}
