//! 【微信接入】【端到端集成测试】验证原样回输 ACP、回合末条正文推送、状态同步、
//! 权限卡/提问卡微信适配、未启用会话完全隔离以及 TUI 扫码二维码弹窗渲染。

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use serde_json::json;
use tokio::sync::mpsc;
use unicode_width::UnicodeWidthStr;

use super::wechat::WechatLoginOverlay;
use super::{App, UserPrefs};
use crate::acp::{
    AcpClient, AcpCommand, AcpEvent, ElicitationField, ElicitationFieldKind, ElicitationOption,
    ElicitationRequest, PermissionOption, PermissionRequest, SessionUpdate,
};
use crate::clipboard::LoadedImage;
use crate::theme::{self, ThemePreset};
use crate::wechat::ipc::{ClientToBroker, InstanceActivity, OutboundKind};
use crate::wechat::login::{WechatLoginPhase, render_qrcode_lines};
use crate::wechat::{WechatBridgeHandle, WechatBridgeState, WechatEvent};

fn make_img(b64: &str) -> LoadedImage {
    LoadedImage {
        mime_type: "image/png".into(),
        byte_len: b64.len(),
        base64_data: b64.into(),
        path: None,
    }
}

fn drain_cmds(rx: &mut mpsc::UnboundedReceiver<ClientToBroker>) -> Vec<ClientToBroker> {
    let mut out = Vec::new();
    while let Ok(cmd) = rx.try_recv() {
        out.push(cmd);
    }
    out
}

#[test]
fn wechat_bridge_end_to_end_turn_final_reply_cards_and_state_sync() {
    let (acp_tx, mut acp_rx) = mpsc::unbounded_channel();
    let (broker_tx, mut broker_rx) = mpsc::unbounded_channel();

    let mut app = App::new(
        Some(AcpClient::dummy_for_test(acp_tx)),
        "/tmp/agy-tui".into(),
        None,
        false,
        false,
    );
    app.connecting = false;
    app.transcript.session_id = Some("sess-wx".into());
    app.wechat.enabled = true;
    app.wechat.bridge = Some(WechatBridgeHandle::dummy_for_test(broker_tx));

    // 1. 普通微信纯文本原样进入 ACP Prompt（不修改任何提示词）且上报 Busy 状态
    app.handle_wechat_event(WechatEvent::Inbound {
        from_user_id: "wx-user-1".into(),
        context_token: Some("ctx-2".into()),
        text: "请检查 main.rs".into(),
        images: Vec::new(),
    });
    let pid1 = match acp_rx.try_recv().unwrap() {
        AcpCommand::Prompt {
            prompt_id,
            text,
            images,
            ..
        } => {
            assert_eq!(text, "请检查 main.rs");
            assert!(images.is_empty());
            prompt_id
        }
        other => panic!("expected Prompt, got {other:?}"),
    };
    let cmds = drain_cmds(&mut broker_rx);
    assert!(cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::UpdateState {
            activity: InstanceActivity::Busy,
            ..
        }
    )));

    // 2. 回合包含思考、首段正文、工具调用与最终正文；回合结束时仅向 Broker 推送最后一条正文并恢复 Idle
    app.handle_acp_event(AcpEvent::Update {
        session_id: "sess-wx".into(),
        update: SessionUpdate::AgentThoughtChunk("思考过程".into()),
    });
    app.handle_acp_event(AcpEvent::Update {
        session_id: "sess-wx".into(),
        update: SessionUpdate::AgentMessageChunk("先读一下文件".into()),
    });
    app.handle_acp_event(AcpEvent::Update {
        session_id: "sess-wx".into(),
        update: SessionUpdate::ToolCall {
            call_id: "c1".into(),
            name: "read_file".into(),
            title: "src/main.rs".into(),
            kind: "read".into(),
            status: "completed".into(),
            raw_input: None,
            output: Some("ok".into()),
            diffs: Vec::new(),
            images: Vec::new(),
        },
    });
    app.handle_acp_event(AcpEvent::Update {
        session_id: "sess-wx".into(),
        update: SessionUpdate::AgentMessageChunk("最终结论：一切正常。".into()),
    });
    app.handle_acp_event(AcpEvent::PromptFinished {
        prompt_id: pid1,
        stop_reason: "end_turn".into(),
        usage: None,
    });
    let turn_cmds = drain_cmds(&mut broker_rx);
    let outbound_replies: Vec<&String> = turn_cmds
        .iter()
        .filter_map(|c| match c {
            ClientToBroker::SendOutbound {
                kind: OutboundKind::TurnReply,
                text,
            } => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(outbound_replies, vec![&"最终结论：一切正常。".to_string()]);
    assert!(turn_cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::UpdateState {
            activity: InstanceActivity::Idle,
            ..
        }
    )));

    // 3. 经由 Broker `/end` 合并后的图文入站消息原样提交至 ACP
    app.handle_wechat_event(WechatEvent::Inbound {
        from_user_id: "wx-user-1".into(),
        context_token: Some("ctx-5".into()),
        text: "看看这个报错".into(),
        images: vec![make_img("IMG_A")],
    });
    let pid2 = match acp_rx.try_recv().unwrap() {
        AcpCommand::Prompt {
            prompt_id,
            text,
            images,
            ..
        } => {
            assert_eq!(text, "看看这个报错");
            assert_eq!(images.len(), 1);
            assert_eq!(images[0].base64_data, "IMG_A");
            prompt_id
        }
        other => panic!("expected Prompt with image, got {other:?}"),
    };
    app.handle_acp_event(AcpEvent::PromptFinished {
        prompt_id: pid2,
        stop_reason: "end_turn".into(),
        usage: None,
    });
    let _ = drain_cmds(&mut broker_rx);

    // 4. 权限卡推送、WaitingPermission 状态同步与微信端回复审批
    app.handle_acp_event(AcpEvent::PermissionRequested(PermissionRequest {
        rpc_id: json!(11),
        session_id: "sess-wx".into(),
        tool_call_id: "tc1".into(),
        title: "执行构建".into(),
        kind: "execute".into(),
        raw_input: Some(json!({ "CommandLine": "cargo build" })),
        options: vec![
            PermissionOption {
                option_id: "allow_once".into(),
                name: "允许".into(),
                kind: "allow_once".into(),
            },
            PermissionOption {
                option_id: "reject_once".into(),
                name: "拒绝".into(),
                kind: "reject_once".into(),
            },
        ],
    }));
    let perm_cmds = drain_cmds(&mut broker_rx);
    assert!(perm_cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::UpdateState {
            activity: InstanceActivity::WaitingPermission,
            ..
        }
    )));
    assert!(perm_cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::SendOutbound {
            kind: OutboundKind::PermissionCard,
            text,
        } if text.contains("[权限确认] 执行构建")
    )));
    app.handle_wechat_event(WechatEvent::Inbound {
        from_user_id: "wx-user-1".into(),
        context_token: Some("ctx-6".into()),
        text: "1".into(),
        images: Vec::new(),
    });
    match acp_rx.try_recv().unwrap() {
        AcpCommand::AnswerPermission { rpc_id, option_id } => {
            assert_eq!(rpc_id, json!(11));
            assert_eq!(option_id.as_deref(), Some("allow_once"));
        }
        other => panic!("expected AnswerPermission, got {other:?}"),
    }
    let after_perm = drain_cmds(&mut broker_rx);
    assert!(after_perm.iter().any(|c| matches!(
        c,
        ClientToBroker::UpdateState {
            activity: InstanceActivity::Idle,
            ..
        }
    )));
    assert!(after_perm.iter().any(|c| matches!(
        c,
        ClientToBroker::SendDirect { text, .. } if text.contains("已提交权限选择")
    )));

    // 5. 提问卡推送、WaitingElicitation 状态同步与微信端回复提交
    app.handle_acp_event(AcpEvent::ElicitationRequested(ElicitationRequest {
        rpc_id: json!(12),
        session_id: "sess-wx".into(),
        elicitation_id: "el-1".into(),
        mode: "form".into(),
        message: "选择输出格式".into(),
        url: None,
        fields: vec![ElicitationField {
            key: "format".into(),
            title: "输出格式".into(),
            description: String::new(),
            required: true,
            kind: ElicitationFieldKind::SingleSelect(vec![
                ElicitationOption {
                    value: "json".into(),
                    label: "JSON".into(),
                    description: String::new(),
                },
                ElicitationOption {
                    value: "md".into(),
                    label: "Markdown".into(),
                    description: String::new(),
                },
            ]),
            other_key: None,
            other_title: String::new(),
        }],
    }));
    let q_cmds = drain_cmds(&mut broker_rx);
    assert!(q_cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::UpdateState {
            activity: InstanceActivity::WaitingElicitation,
            ..
        }
    )));
    assert!(q_cmds.iter().any(|c| matches!(
        c,
        ClientToBroker::SendOutbound {
            kind: OutboundKind::ElicitationCard,
            text,
        } if text.contains("[提问] 输出格式")
    )));
    app.handle_wechat_event(WechatEvent::Inbound {
        from_user_id: "wx-user-1".into(),
        context_token: Some("ctx-7".into()),
        text: "2".into(),
        images: Vec::new(),
    });
    match acp_rx.try_recv().unwrap() {
        AcpCommand::AnswerElicitation {
            rpc_id,
            action,
            content,
        } => {
            assert_eq!(rpc_id, json!(12));
            assert_eq!(action, "accept");
            assert_eq!(content, Some(json!({ "format": "md" })));
        }
        other => panic!("expected AnswerElicitation, got {other:?}"),
    }

    // 6. 二维码弹窗渲染与 UserPrefs wechat_enabled 缺省兼容
    theme::init(ThemePreset::CatppuccinMocha, true);
    let qr_lines = render_qrcode_lines("https://ilinkai.weixin.qq.com/qr/demo").unwrap();
    app.wechat.login_overlay = Some(WechatLoginOverlay::new_for_test(
        WechatLoginPhase::Waiting,
        "https://ilinkai.weixin.qq.com/qr/demo".into(),
        qr_lines,
        "请使用手机微信扫描二维码并确认登录".into(),
    ));
    let mut term = Terminal::new(TestBackend::new(100, 40)).unwrap();
    term.draw(|f| app.render(f)).unwrap();
    let buf = term.backend().buffer();
    let mut screen = String::new();
    for y in 0..40u16 {
        let mut x = 0u16;
        while x < 100 {
            let sym = buf[(x, y)].symbol();
            screen.push_str(sym);
            x += u16::try_from(sym.width()).unwrap_or(1).max(1);
        }
        screen.push('\n');
    }
    assert!(
        screen.contains("微信扫码接入"),
        "missing QR modal title:\n{screen}"
    );
    assert!(
        screen.contains('▀') || screen.contains('▄') || screen.contains('█'),
        "missing rendered QR blocks:\n{screen}"
    );

    let legacy: UserPrefs = serde_json::from_str(r#"{"theme":"nord"}"#).unwrap();
    assert!(!legacy.wechat_enabled);
}

#[test]
fn opt_out_session_does_not_connect_or_participate_in_wechat_routing() {
    let (acp_tx, mut acp_rx) = mpsc::unbounded_channel();
    let (wx_ev_tx, _wx_ev_rx) = mpsc::unbounded_channel();

    let mut app = App::new(
        Some(AcpClient::dummy_for_test(acp_tx)),
        "/tmp/isolated".into(),
        None,
        false,
        false,
    );
    app.connecting = false;
    app.transcript.session_id = Some("sess-isolated".into());
    app.init_wechat(wx_ev_tx, false, false);

    // 1. 未启用会话绝不拉起或连接 Broker
    assert!(!app.wechat.enabled);
    assert!(app.wechat.bridge.is_none());
    assert_eq!(app.wechat.state, WechatBridgeState::Disabled);

    // 2. 即使意外收到入站事件也不回输给 ACP
    app.handle_wechat_event(WechatEvent::Inbound {
        from_user_id: "wx-user-1".into(),
        context_token: None,
        text: "不应被接收".into(),
        images: Vec::new(),
    });
    assert!(acp_rx.try_recv().is_err());
}
