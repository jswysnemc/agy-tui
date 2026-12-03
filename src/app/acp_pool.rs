//! 【Worker 编排】【多 ACP 后端池】维护按 `backend_id` 索引的独立 Worker ACP 客户端集合、
//! 控制通道环境参数、`--wait` 阻塞等待通道与后端优雅回收。

use std::collections::HashMap;

use anyhow::Result;
use tokio::sync::{mpsc, oneshot};

use crate::acp::{AcpClient, AcpCommand, AcpEvent};
use crate::worker::{
    DEFAULT_MAX_DEPTH, DEFAULT_MAX_WORKERS, ENV_CALLER_SESSION, ENV_CTL_ADDR, ENV_CTL_TOKEN,
    ENV_WORKER_DEPTH, WorkerRpcResponse,
};

/// 挂载在 `App` 上的多 ACP Worker 运行时管理器。
pub struct WorkerManager {
    /// 宿主 `agy-tui` 默认 ACP 命令（`worker spawn` 未指定 `--acp` 时沿用）
    pub default_acp_cmd: String,
    /// 本实例控制服务监听地址（注入给子 Worker 以支持受控递归派生）
    pub ctl_addr: Option<String>,
    /// 本实例控制服务鉴权令牌
    pub ctl_token: Option<String>,
    /// 汇集所有 Worker 后端事件的带标签通道 `(backend_id, AcpEvent)`
    pub event_tx: Option<mpsc::UnboundedSender<(u64, AcpEvent)>>,
    /// 存活的 Worker ACP 客户端映射（`backend_id >= 1`）
    pub clients: HashMap<u64, AcpClient>,
    /// 后端 ID 到并行槽位键（`worker:<id>`）的反向索引
    pub backend_to_slot: HashMap<u64, String>,
    next_backend_id: u64,
    next_worker_seq: u64,
    /// 正在通过 `--wait` 阻塞等待对应 Worker 本轮结束的 CLI 请求回复通道
    pub wait_replies: HashMap<String, Vec<oneshot::Sender<WorkerRpcResponse>>>,
    pub max_workers: usize,
    pub max_depth: usize,
}

impl Default for WorkerManager {
    fn default() -> Self {
        Self {
            default_acp_cmd: "agy acp".into(),
            ctl_addr: None,
            ctl_token: None,
            event_tx: None,
            clients: HashMap::new(),
            backend_to_slot: HashMap::new(),
            next_backend_id: 1,
            next_worker_seq: 1,
            wait_replies: HashMap::new(),
            max_workers: DEFAULT_MAX_WORKERS,
            max_depth: DEFAULT_MAX_DEPTH,
        }
    }
}

impl WorkerManager {
    /// 【Worker 编排】【绑定控制参数】记录默认 ACP 命令、本地控制通道信息与聚合事件发送端。
    ///
    /// 参数:
    /// - `default_acp_cmd`: 宿主默认 ACP 命令字符串
    /// - `ctl_addr`: 本地控制服务地址
    /// - `ctl_token`: 本地控制服务令牌
    /// - `event_tx`: 聚合 Worker ACP 事件发送端
    pub fn configure(
        &mut self,
        default_acp_cmd: String,
        ctl_addr: String,
        ctl_token: String,
        event_tx: mpsc::UnboundedSender<(u64, AcpEvent)>,
    ) {
        self.default_acp_cmd = default_acp_cmd;
        self.ctl_addr = Some(ctl_addr);
        self.ctl_token = Some(ctl_token);
        self.event_tx = Some(event_tx);
    }

    /// 分配下一个单调递增的 Worker ID 与默认可读名称（如 `("w-1", "worker-1")`）。
    ///
    /// 返回:
    /// - `(worker_id, default_name)`
    pub fn alloc_worker_id(&mut self) -> (String, String) {
        let seq = self.next_worker_seq;
        self.next_worker_seq = self.next_worker_seq.saturating_add(1);
        (format!("w-{seq}"), format!("worker-{seq}"))
    }

    /// 构造应注入给新 Worker ACP 子进程的环境变量列表。
    ///
    /// 参数:
    /// - `slot_key`: 该 Worker 自身的槽位键（用作其派生子 Worker 时的父会话 ID）
    /// - `depth`: 该 Worker 所处的嵌套深度
    ///
    /// 返回:
    /// - 环境变量键值对列表
    fn build_worker_env(&self, slot_key: &str, depth: usize) -> Vec<(String, String)> {
        let mut env = vec![
            (ENV_CALLER_SESSION.to_string(), slot_key.to_string()),
            (ENV_WORKER_DEPTH.to_string(), depth.to_string()),
        ];
        if let (Some(addr), Some(token)) = (&self.ctl_addr, &self.ctl_token) {
            env.push((ENV_CTL_ADDR.to_string(), addr.clone()));
            env.push((ENV_CTL_TOKEN.to_string(), token.clone()));
        }
        env
    }

    /// 【Worker 编排】【启动独立 ACP 后端】为指定 Worker 拉起隔离的 ACP 子进程并建立带标签事件转发。
    ///
    /// 参数:
    /// - `program`: ACP 可执行程序
    /// - `args`: 启动参数
    /// - `cwd`: Worker 工作目录
    /// - `slot_key`: 对应的并行槽位键（`worker:<id>`）
    /// - `depth`: 当前嵌套深度
    ///
    /// 返回:
    /// - 成功时返回新分配的 `backend_id`
    pub fn spawn_backend(
        &mut self,
        program: String,
        args: Vec<String>,
        cwd: String,
        slot_key: String,
        depth: usize,
    ) -> Result<u64> {
        let backend_id = self.next_backend_id;
        self.next_backend_id = self.next_backend_id.saturating_add(1);

        let (raw_tx, mut raw_rx) = mpsc::unbounded_channel::<AcpEvent>();
        let env = self.build_worker_env(&slot_key, depth);
        let client = AcpClient::spawn_with_env(program, args, cwd, env, raw_tx)?;

        if let Some(agg_tx) = self.event_tx.clone() {
            tokio::spawn(async move {
                while let Some(ev) = raw_rx.recv().await {
                    if agg_tx.send((backend_id, ev)).is_err() {
                        break;
                    }
                }
            });
        }

        self.clients.insert(backend_id, client);
        self.backend_to_slot.insert(backend_id, slot_key);
        Ok(backend_id)
    }

    /// 注册测试用模拟 ACP 后端（仅单元测试使用）。
    #[cfg(test)]
    pub fn register_test_backend(&mut self, client: AcpClient, slot_key: String) -> u64 {
        let backend_id = self.next_backend_id;
        self.next_backend_id = self.next_backend_id.saturating_add(1);
        self.clients.insert(backend_id, client);
        self.backend_to_slot.insert(backend_id, slot_key);
        backend_id
    }

    /// 停止并移除指定 `backend_id` 对应的 ACP 子进程。
    ///
    /// 参数:
    /// - `backend_id`: 要释放的后端编号
    pub fn close_backend(&mut self, backend_id: u64) {
        self.backend_to_slot.remove(&backend_id);
        if let Some(client) = self.clients.remove(&backend_id) {
            client.send(AcpCommand::Shutdown);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    client.shutdown().await;
                });
            }
        }
    }

    /// 优雅关闭全部存活的 Worker ACP 后端进程（TUI 退出时调用）。
    pub async fn shutdown_all(&mut self) {
        self.backend_to_slot.clear();
        let clients: Vec<AcpClient> = self.clients.drain().map(|(_, c)| c).collect();
        for client in clients {
            client.shutdown().await;
        }
    }

    /// 排空并回复指定 Worker 上所有 `--wait` 挂起请求。
    ///
    /// 参数:
    /// - `worker_id`: 目标 Worker ID
    /// - `response`: 要送达给等待者的响应
    ///
    /// 返回:
    /// - 若至少唤醒了一个等待者则返回 `true`
    pub fn resolve_waiters(&mut self, worker_id: &str, response: WorkerRpcResponse) -> bool {
        let Some(waiters) = self.wait_replies.remove(worker_id) else {
            return false;
        };
        let mut delivered = false;
        for tx in waiters {
            if tx.send(response.clone()).is_ok() {
                delivered = true;
            }
        }
        delivered
    }
}
