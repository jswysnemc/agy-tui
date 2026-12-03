//! 【微信接入】【独立 Broker 守护进程】单一长轮询进程服务多个 `agy-tui` 实例：
//! 通过 `127.0.0.1` JSON-lines IPC 接收实例注册与状态同步、按最近会话策略路由入站消息，
//! 并在所有客户端断开且宽限期届满后自动退出释放运行锁。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, watch};

use super::client::{SESSION_EXPIRED_ERRCODE, WechatClient, extract_api_error_code};
use super::inbound::{InboundMediaKind, download_inbound_media, parse_inbound_message};
use super::ipc::{BrokerToClient, ClientToBroker, TransferredImage};
use super::router::{RouteDecision, SessionRouter};
use super::store::{
    BrokerEndpoint, RuntimeLock, WechatAccount, WechatContext, load_account, load_context,
    remove_broker_endpoint_if_owned, save_broker_endpoint, save_context,
};

const POLL_RETRY_DELAY: Duration = Duration::from_secs(3);
const SESSION_EXPIRED_DELAY: Duration = Duration::from_secs(10);
const REGISTER_TIMEOUT: Duration = Duration::from_secs(5);
const INITIAL_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const IDLE_EXIT_GRACE: Duration = Duration::from_secs(5);

/// 守护进程内部出站文本投递任务。
#[derive(Debug, Clone)]
struct BrokerOutboundTask {
    to_user_id: String,
    context_token: Option<String>,
    text: String,
    source_instance: Option<u32>,
}

/// 守护进程共享的多实例路由与在线连接表。
struct BrokerState {
    router: SessionRouter,
    clients: HashMap<u32, mpsc::UnboundedSender<BrokerToClient>>,
    last_peer: Option<WechatContext>,
    account_id: String,
    ever_had_client: bool,
}

impl BrokerState {
    fn new(account_id: String, last_peer: Option<WechatContext>) -> Self {
        Self {
            router: SessionRouter::default(),
            clients: HashMap::new(),
            last_peer,
            account_id,
            ever_had_client: false,
        }
    }
}

/// 守护进程退出时自动清理自身 `broker.json` 端点文件的 RAII 守卫。
struct EndpointGuard {
    state_dir: PathBuf,
    pid: u32,
}

impl Drop for EndpointGuard {
    fn drop(&mut self) {
        remove_broker_endpoint_if_owned(&self.state_dir, self.pid);
    }
}

/// 【微信接入】【启动独立守护】获取全局运行锁、绑定本地 IPC 端口、启动微信长轮询与出站协程，
/// 并在全部 `agy-tui` 实例断开且宽限期结束后自动退出。
///
/// 参数:
/// - `state_dir`: 微信状态持久化目录
///
/// 返回:
/// - 正常退出或已有另一守护持有运行锁时返回 `Ok(())`；启动失败返回错误
pub async fn run_daemon(state_dir: &Path) -> Result<()> {
    // 1. 获取全局单实例运行锁，若已有守护运行则直接静默成功退出（防并发拉起竞态）
    let Some(_lock) = RuntimeLock::try_acquire(state_dir)? else {
        return Ok(());
    };

    // 2. 加载已登录微信账号与最近会话上下文
    let account = load_account(state_dir)?
        .ok_or_else(|| anyhow::anyhow!("尚未登录微信账号，无法启动微信守护进程"))?;
    let initial_peer = load_context(state_dir).ok().flatten().or_else(|| {
        account.user_id.clone().map(|uid| WechatContext {
            to_user_id: uid,
            context_token: None,
            updated_at: account.saved_at.clone(),
        })
    });

    // 3. 绑定本地环回随机端口并持久化鉴权令牌到 broker.json（退出时自动清理）
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("绑定微信守护本地 IPC 端口失败")?;
    let port = listener.local_addr()?.port();
    let token = hex::encode(rand::random::<[u8; 16]>());
    let pid = std::process::id();
    save_broker_endpoint(
        state_dir,
        &BrokerEndpoint {
            port,
            token: token.clone(),
            pid,
        },
    )?;
    let _endpoint_guard = EndpointGuard {
        state_dir: state_dir.to_path_buf(),
        pid,
    };

    let state = Arc::new(Mutex::new(BrokerState::new(
        account.account_id.clone(),
        initial_peer,
    )));
    let idle_notify = Arc::new(Notify::new());
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let (outbound_tx, outbound_rx) = mpsc::unbounded_channel();

    // 4. 启动微信出站发送协程与 iLink 长轮询入站协程
    let client = WechatClient::from_account(&account, Some(state_dir.to_path_buf()));
    let outbound_handle = tokio::spawn(run_outbound_loop(
        client.clone(),
        state.clone(),
        outbound_rx,
        shutdown_rx.clone(),
    ));
    let poll_handle = tokio::spawn(run_poll_loop(
        state_dir.to_path_buf(),
        account,
        client,
        state.clone(),
        outbound_tx.clone(),
        idle_notify.clone(),
        shutdown_rx.clone(),
    ));

    // 5. 运行本地 IPC 主循环，直至全部客户端断开且空闲宽限期届满
    serve_broker(
        listener,
        token,
        state,
        outbound_tx,
        idle_notify,
        shutdown_rx,
        INITIAL_CONNECT_TIMEOUT,
        IDLE_EXIT_GRACE,
    )
    .await;

    let _ = shutdown_tx.send(true);
    poll_handle.abort();
    outbound_handle.abort();
    Ok(())
}

/// 【微信接入】【IPC 主循环】接受 `agy-tui` 客户端连接并驱动空闲自动退出计时器。
#[allow(clippy::too_many_arguments)]
async fn serve_broker(
    listener: TcpListener,
    token: String,
    state: Arc<Mutex<BrokerState>>,
    outbound_tx: mpsc::UnboundedSender<BrokerOutboundTask>,
    idle_notify: Arc<Notify>,
    mut shutdown_rx: watch::Receiver<bool>,
    initial_timeout: Duration,
    idle_grace: Duration,
) {
    let mut idle_deadline = Some(tokio::time::Instant::now() + initial_timeout);

    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                let Ok((stream, _addr)) = accepted else {
                    continue;
                };
                let conn_token = token.clone();
                let conn_state = state.clone();
                let conn_outbound = outbound_tx.clone();
                let conn_notify = idle_notify.clone();
                let conn_shutdown = shutdown_rx.clone();
                tokio::spawn(async move {
                    let _ = handle_client_conn(
                        stream,
                        conn_token,
                        conn_state,
                        conn_outbound,
                        conn_notify,
                        conn_shutdown,
                    )
                    .await;
                });
            }
            _ = idle_notify.notified() => {
                let guard = state.lock().expect("broker state lock poisoned");
                if guard.router.is_empty() {
                    let grace = if guard.ever_had_client {
                        idle_grace
                    } else {
                        initial_timeout
                    };
                    idle_deadline = Some(tokio::time::Instant::now() + grace);
                } else {
                    idle_deadline = None;
                }
            }
            _ = sleep_until_opt(idle_deadline) => {
                let is_empty = state.lock().expect("broker state lock poisoned").router.is_empty();
                if is_empty {
                    break;
                }
                idle_deadline = None;
            }
        }
    }
}

/// 【微信接入】【处理单个客户端连接】鉴权注册、维护读写协程并在断开时自动注销实例。
async fn handle_client_conn(
    stream: TcpStream,
    expected_token: String,
    state: Arc<Mutex<BrokerState>>,
    outbound_tx: mpsc::UnboundedSender<BrokerOutboundTask>,
    idle_notify: Arc<Notify>,
    mut shutdown_rx: watch::Receiver<bool>,
) -> Result<()> {
    let (read_half, mut write_half) = stream.into_split();
    let mut lines = BufReader::new(read_half).lines();

    // 1. 首帧必须在超时内完成鉴权并注册会话元信息
    let first_line = tokio::time::timeout(REGISTER_TIMEOUT, lines.next_line())
        .await
        .context("等待客户端注册超时")?
        .context("读取客户端注册帧失败")?
        .ok_or_else(|| anyhow::anyhow!("客户端在注册前关闭连接"))?;
    let first_msg: ClientToBroker =
        serde_json::from_str(&first_line).context("解析客户端注册帧失败")?;
    let ClientToBroker::Register {
        token,
        cwd,
        project_name,
        session_id,
        title,
        model,
        activity,
    } = first_msg
    else {
        bail!("首帧必须为 Register");
    };
    if token != expected_token {
        bail!("客户端鉴权令牌不匹配");
    }

    // 2. 分配实例短编号、登记下行通道并通知主循环取消空闲倒计时
    let (client_tx, mut client_rx) = mpsc::unbounded_channel::<BrokerToClient>();
    let (instance_id, account_id, peer_user_id) = {
        let mut guard = state.lock().expect("broker state lock poisoned");
        let id = guard
            .router
            .register(cwd, project_name, session_id, title, model, activity);
        guard.ever_had_client = true;
        guard.clients.insert(id, client_tx.clone());
        let acc_id = guard.account_id.clone();
        let peer = guard.last_peer.as_ref().map(|p| p.to_user_id.clone());
        (id, acc_id, peer)
    };
    idle_notify.notify_one();

    let _ = client_tx.send(BrokerToClient::Registered {
        instance_id,
        account_id,
        peer_user_id,
    });

    // 3. 启动独立下行写入协程，将路由消息与状态通知序列化为 JSON-lines 发回客户端
    let mut writer_shutdown = shutdown_rx.clone();
    let writer_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = writer_shutdown.changed() => {
                    if *writer_shutdown.borrow() {
                        break;
                    }
                }
                maybe_msg = client_rx.recv() => {
                    let Some(msg) = maybe_msg else { break; };
                    let Ok(mut payload) = serde_json::to_string(&msg) else {
                        continue;
                    };
                    payload.push('\n');
                    if write_half.write_all(payload.as_bytes()).await.is_err() {
                        break;
                    }
                    if write_half.flush().await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    // 4. 持续读取客户端上报的状态同步与出站发送请求
    loop {
        let next_line = tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
            res = lines.next_line() => res,
        };
        let Ok(Some(line)) = next_line else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(cmd) = serde_json::from_str::<ClientToBroker>(trimmed) else {
            continue;
        };
        match cmd {
            ClientToBroker::UpdateState {
                cwd,
                project_name,
                session_id,
                title,
                model,
                activity,
            } => {
                let mut guard = state.lock().expect("broker state lock poisoned");
                guard.router.update_state(
                    instance_id,
                    cwd,
                    project_name,
                    session_id,
                    title,
                    model,
                    activity,
                );
            }
            ClientToBroker::SendOutbound { kind, text } => {
                let (formatted, peer) = {
                    let mut guard = state.lock().expect("broker state lock poisoned");
                    let formatted = guard.router.prepare_outbound(instance_id, kind, &text);
                    (formatted, guard.last_peer.clone())
                };
                if let Some(peer) = peer
                    && !peer.to_user_id.trim().is_empty()
                    && !formatted.trim().is_empty()
                {
                    let _ = outbound_tx.send(BrokerOutboundTask {
                        to_user_id: peer.to_user_id,
                        context_token: peer.context_token,
                        text: formatted,
                        source_instance: Some(instance_id),
                    });
                }
            }
            ClientToBroker::SendDirect {
                to_user_id,
                context_token,
                text,
            } => {
                if !to_user_id.trim().is_empty() && !text.trim().is_empty() {
                    let _ = outbound_tx.send(BrokerOutboundTask {
                        to_user_id,
                        context_token,
                        text,
                        source_instance: Some(instance_id),
                    });
                }
            }
            ClientToBroker::Unregister => break,
            ClientToBroker::Register { .. } => {}
        }
    }

    // 5. 断开清理：停止下行协程、注销实例并通知主循环检查是否全部断开
    writer_task.abort();
    {
        let mut guard = state.lock().expect("broker state lock poisoned");
        guard.clients.remove(&instance_id);
        guard.router.unregister(instance_id);
    }
    idle_notify.notify_one();
    Ok(())
}

/// 【微信接入】【出站发送协程】串行发送微信文本并在失败时通知发起方实例。
async fn run_outbound_loop(
    client: WechatClient,
    state: Arc<Mutex<BrokerState>>,
    mut outbound_rx: mpsc::UnboundedReceiver<BrokerOutboundTask>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
            }
            maybe_task = outbound_rx.recv() => {
                let Some(task) = maybe_task else { break; };
                if let Err(err) = client
                    .send_text(&task.to_user_id, &task.text, task.context_token.as_deref())
                    .await
                    && let Some(src_id) = task.source_instance
                {
                    let maybe_tx = state
                        .lock()
                        .expect("broker state lock poisoned")
                        .clients
                        .get(&src_id)
                        .cloned();
                    if let Some(tx) = maybe_tx {
                        let _ = tx.send(BrokerToClient::OutboundError {
                            error: format!("{err:#}"),
                        });
                    }
                }
            }
        }
    }
}

/// 【微信接入】【iLink 长轮询协程】拉取入站消息、解密图片并由 `SessionRouter` 分发到目标实例。
async fn run_poll_loop(
    state_dir: PathBuf,
    account: WechatAccount,
    client: WechatClient,
    state: Arc<Mutex<BrokerState>>,
    outbound_tx: mpsc::UnboundedSender<BrokerOutboundTask>,
    idle_notify: Arc<Notify>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut updates_buf: Option<String> = None;
    loop {
        if *shutdown_rx.borrow() {
            break;
        }
        let poll_res = tokio::select! {
            _ = shutdown_rx.changed() => {
                if *shutdown_rx.borrow() {
                    break;
                }
                continue;
            }
            res = client.get_updates(updates_buf.as_deref()) => res,
        };

        match poll_res {
            Ok(resp) => {
                if let Some(code) = extract_api_error_code(&resp) {
                    if code == SESSION_EXPIRED_ERRCODE {
                        updates_buf = None;
                        broadcast_daemon_status(
                            &state,
                            true,
                            format!("微信登录会话已过期（{}），请重新扫码", account.account_id),
                        );
                        sleep_or_shutdown(&mut shutdown_rx, SESSION_EXPIRED_DELAY).await;
                    } else {
                        sleep_or_shutdown(&mut shutdown_rx, POLL_RETRY_DELAY).await;
                    }
                    continue;
                }
                if let Some(next_buf) = resp
                    .get("get_updates_buf")
                    .and_then(serde_json::Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    updates_buf = Some(next_buf.to_string());
                }
                let Some(msgs) = resp.get("msgs").and_then(serde_json::Value::as_array) else {
                    continue;
                };
                for raw in msgs {
                    let Some(parsed) = parse_inbound_message(raw) else {
                        continue;
                    };
                    // 1. 立即持久化最新 context_token，供回合推送和 CLI 发文件命令使用
                    let ctx = WechatContext {
                        to_user_id: parsed.from_user_id.clone(),
                        context_token: parsed.context_token.clone(),
                        updated_at: chrono::Utc::now().to_rfc3339(),
                    };
                    let _ = save_context(&state_dir, &ctx);
                    {
                        let mut guard = state.lock().expect("broker state lock poisoned");
                        guard.last_peer = Some(ctx);
                    }

                    // 2. 下载并解密入站图片（非图片附件落盘；下载失败即时反馈用户）
                    let mut images = Vec::new();
                    let mut media_errors = Vec::new();
                    for item in &parsed.media {
                        if item.kind == InboundMediaKind::Image {
                            match download_inbound_media(&client, item).await {
                                Ok(dl) => {
                                    if let Some(img) = dl.image {
                                        images.push(img);
                                    } else {
                                        media_errors.push(format!(
                                            "微信图片无法识别格式：{}",
                                            dl.path.display()
                                        ));
                                    }
                                }
                                Err(err) => {
                                    media_errors.push(format!("微信图片下载解密失败：{err:#}"));
                                }
                            }
                        } else if let Err(err) = download_inbound_media(&client, item).await {
                            media_errors.push(format!("微信附件下载失败：{err:#}"));
                        }
                    }
                    if !media_errors.is_empty() {
                        let _ = outbound_tx.send(BrokerOutboundTask {
                            to_user_id: parsed.from_user_id.clone(),
                            context_token: parsed.context_token.clone(),
                            text: media_errors.join("\n"),
                            source_instance: None,
                        });
                    }

                    // 3. 经由路由器分发：管理指令/暂存回执直接回微信，用户正文原样送达目标实例
                    let decision = {
                        let mut guard = state.lock().expect("broker state lock poisoned");
                        guard.router.route_inbound(parsed.text, images)
                    };
                    match decision {
                        RouteDecision::ReplyUser(reply) => {
                            let _ = outbound_tx.send(BrokerOutboundTask {
                                to_user_id: parsed.from_user_id,
                                context_token: parsed.context_token,
                                text: reply,
                                source_instance: None,
                            });
                        }
                        RouteDecision::DeliverToInstance {
                            instance_id,
                            text,
                            images,
                        } => {
                            let payload = BrokerToClient::Inbound {
                                from_user_id: parsed.from_user_id.clone(),
                                context_token: parsed.context_token.clone(),
                                text,
                                images: images.into_iter().map(TransferredImage::from).collect(),
                            };
                            let delivered = {
                                let mut guard = state.lock().expect("broker state lock poisoned");
                                let ok = guard
                                    .clients
                                    .get(&instance_id)
                                    .is_some_and(|tx| tx.send(payload).is_ok());
                                if !ok {
                                    guard.clients.remove(&instance_id);
                                    guard.router.unregister(instance_id);
                                }
                                ok
                            };
                            if !delivered {
                                idle_notify.notify_one();
                                let _ = outbound_tx.send(BrokerOutboundTask {
                                    to_user_id: parsed.from_user_id,
                                    context_token: parsed.context_token,
                                    text: format!(
                                        "目标会话 #{instance_id} 已断开连接，请发送 /ls 查看当前在线会话。"
                                    ),
                                    source_instance: None,
                                });
                            }
                        }
                    }
                }
            }
            Err(_) => {
                sleep_or_shutdown(&mut shutdown_rx, POLL_RETRY_DELAY).await;
            }
        }
    }
}

fn broadcast_daemon_status(state: &Arc<Mutex<BrokerState>>, expired: bool, message: String) {
    let clients: Vec<_> = state
        .lock()
        .expect("broker state lock poisoned")
        .clients
        .values()
        .cloned()
        .collect();
    for tx in clients {
        let _ = tx.send(BrokerToClient::DaemonStatus {
            expired,
            message: message.clone(),
        });
    }
}

async fn sleep_until_opt(deadline: Option<tokio::time::Instant>) {
    match deadline {
        Some(dl) => tokio::time::sleep_until(dl).await,
        None => std::future::pending::<()>().await,
    }
}

async fn sleep_or_shutdown(shutdown_rx: &mut watch::Receiver<bool>, delay: Duration) {
    tokio::select! {
        _ = shutdown_rx.changed() => {}
        _ = tokio::time::sleep(delay) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wechat::ipc::{InstanceActivity, OutboundKind};

    async fn connect_and_register(
        port: u16,
        token: &str,
        project: &str,
    ) -> (
        tokio::io::Lines<BufReader<tokio::net::tcp::OwnedReadHalf>>,
        tokio::net::tcp::OwnedWriteHalf,
        u32,
    ) {
        let stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let (r, mut w) = stream.into_split();
        let mut lines = BufReader::new(r).lines();
        let reg = ClientToBroker::Register {
            token: token.into(),
            cwd: format!("/tmp/{project}"),
            project_name: project.into(),
            session_id: None,
            title: None,
            model: None,
            activity: InstanceActivity::Idle,
        };
        let mut payload = serde_json::to_string(&reg).unwrap();
        payload.push('\n');
        w.write_all(payload.as_bytes()).await.unwrap();
        w.flush().await.unwrap();

        let resp_line = lines.next_line().await.unwrap().unwrap();
        let resp: BrokerToClient = serde_json::from_str(&resp_line).unwrap();
        match resp {
            BrokerToClient::Registered { instance_id, .. } => (lines, w, instance_id),
            other => panic!("expected Registered, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn multi_client_ipc_routing_and_idle_auto_exit() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let token = "test-secret-token".to_string();
        let peer = WechatContext {
            to_user_id: "wx_user@im.wechat".into(),
            context_token: Some("ctx-1".into()),
            updated_at: "2026-12-02T00:00:00Z".into(),
        };
        let state = Arc::new(Mutex::new(BrokerState::new(
            "bot@im.bot".into(),
            Some(peer),
        )));
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel();
        let idle_notify = Arc::new(Notify::new());
        let (_shutdown_tx, shutdown_rx) = watch::channel(false);

        let broker_state = state.clone();
        let broker_task = tokio::spawn(serve_broker(
            listener,
            token.clone(),
            broker_state,
            outbound_tx,
            idle_notify,
            shutdown_rx,
            Duration::from_secs(2),
            Duration::from_millis(80),
        ));

        // 1. 两个 agy-tui 实例先后连接并注册
        let (_r1, mut w1, id1) = connect_and_register(port, &token, "agy-tui").await;
        let (_r2, mut w2, id2) = connect_and_register(port, &token, "sai").await;
        assert_eq!((id1, id2), (1, 2));

        // 2. #2 推送回合回复，校验出站文本带上 [#2 sai] 标识并切换默认焦点为 #2
        let send = ClientToBroker::SendOutbound {
            kind: OutboundKind::TurnReply,
            text: "编译通过".into(),
        };
        let mut line = serde_json::to_string(&send).unwrap();
        line.push('\n');
        w2.write_all(line.as_bytes()).await.unwrap();
        w2.flush().await.unwrap();

        let task = tokio::time::timeout(Duration::from_secs(1), outbound_rx.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.to_user_id, "wx_user@im.wechat");
        assert_eq!(task.text, "[#2 sai]\n编译通过");

        // 3. 两个客户端全部断开后，Broker 在短暂空闲宽限期后自动退出
        let mut bye = serde_json::to_string(&ClientToBroker::Unregister).unwrap();
        bye.push('\n');
        w1.write_all(bye.as_bytes()).await.unwrap();
        w2.write_all(bye.as_bytes()).await.unwrap();
        drop(w1);
        drop(w2);

        tokio::time::timeout(Duration::from_secs(2), broker_task)
            .await
            .expect("broker should auto-exit after all clients disconnect")
            .unwrap();
        assert!(state.lock().unwrap().router.is_empty());
    }
}
