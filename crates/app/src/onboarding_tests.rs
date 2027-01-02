use super::*;

#[test]
fn config_lines_switch_between_local_and_remote() {
    let local_text = config_lines(AgentMode::Local, None)
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(local_text.contains("\"command\": \"fresh\""));
    assert!(local_text.contains("\"args\": [\"mcp\"]"));

    let remote_text = config_lines(AgentMode::Remote, Some("https://example.test/mcp"))
        .into_iter()
        .map(|(_, s)| s)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(remote_text.contains("\"url\": \"https://example.test/mcp\""));
}

#[test]
fn connected_summary_pluralises_tool_count() {
    assert_eq!(
        connected_summary("Claude Code", 1),
        "Claude Code connected · 1 tool called"
    );
    assert_eq!(
        connected_summary("Claude Code", 3),
        "Claude Code connected · 3 tools called"
    );
}

#[test]
fn all_four_screens_build_in_both_themes() {
    let calls = [
        ToolCallEntry {
            tool: "list_frames",
            arg: "file: Checkout flow",
            elapsed_ms: 4,
        },
        ToolCallEntry {
            tool: "get_node",
            arg: "frame: Checkout",
            elapsed_ms: 2,
        },
        ToolCallEntry {
            tool: "set_styles",
            arg: "node: Pay button · 2 props",
            elapsed_ms: 6,
        },
    ];
    for dark in [true, false] {
        let p = Palette::new(dark);
        let _d02 = create_account(
            CreateAccountProps {
                email: "ada@example.test",
                email_focused: true,
                busy: false,
                error: Some("Enter a valid email address."),
            },
            p,
        );
        for step in WelcomeStep::ALL {
            let _d03 = welcome(WelcomeProps { step }, p);
        }
        for mode in [AgentMode::Local, AgentMode::Remote] {
            for harness in AgentHarness::ALL {
                let _d04 = connect_agent(
                    ConnectAgentProps {
                        mode,
                        harness,
                        copied: harness == AgentHarness::Cursor,
                        status_text: "Waiting for your agent to connect...",
                        remote_url: None,
                    },
                    p,
                );
            }
        }
        let _d04b = agent_connected(
            AgentConnectedProps {
                mode: AgentMode::Local,
                harness_name: "Claude Code",
                endpoint: "local · 127.0.0.1:7421",
                calls: &calls,
            },
            p,
        );
    }
}
