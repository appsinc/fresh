//! Live onboarding screens matching Paper's `D-02`, `D-03`, `D-04`, and `D-04b`.
//!
//! Pure view builders plus live `State`-wired overlays for `D-02` Create
//! account, `D-03` First-run welcome, `D-04` Connect your agent, and `D-04b`
//! Agent connected. Uses neutral chrome from `ui::control` and `ui::tokens`
//! plus unmodified owner marks from `ui::brand_marks` and `crate::brand`
//! (D-090, D-095).

use rune::{El, col, el, row, text};
use ui::c;
use ui::control::{
    Emphasis, body_style, button, chip, copy_button, heading_style, label_style, mono_label_style,
    ui_style,
};
use ui::tokens::{Palette, radius, space};

/// Active step in the live onboarding flow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum OnboardingStep {
    #[default]
    None,
    CreateAccount,
    Welcome(WelcomeStep),
    ConnectAgent,
    AgentConnected,
}

/// Owned tool-call record captured from the live MCP transport for `D-04b`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordedCall {
    pub tool: String,
    pub arg: String,
    pub elapsed_ms: u32,
}

/// Props for `D-02` Create account (pure test builder).
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct CreateAccountProps<'a> {
    pub email: &'a str,
    pub email_focused: bool,
    pub busy: bool,
    pub error: Option<&'a str>,
}

/// The three steps of `D-03` First-run welcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WelcomeStep {
    DesignIsCode = 0,
    AgentIsTeammate = 1,
    EverythingIsVersioned = 2,
}

impl WelcomeStep {
    pub(crate) const ALL: [Self; 3] = [
        Self::DesignIsCode,
        Self::AgentIsTeammate,
        Self::EverythingIsVersioned,
    ];

    #[must_use]
    pub(crate) const fn segment_label(self) -> &'static str {
        match self {
            Self::DesignIsCode => "Design is code",
            Self::AgentIsTeammate => "Your agent is a teammate",
            Self::EverythingIsVersioned => "Everything is versioned",
        }
    }

    #[must_use]
    pub(crate) const fn heading(self) -> &'static str {
        match self {
            Self::DesignIsCode => "Your design file is JSX",
            Self::AgentIsTeammate => "Work beside your coding agent",
            Self::EverythingIsVersioned => "Every change is saved safely",
        }
    }

    #[must_use]
    pub(crate) const fn body(self) -> &'static str {
        match self {
            Self::DesignIsCode => {
                "What you draw is real components and real Tailwind classes. There is nothing to hand off: engineers open the same file you do."
            }
            Self::AgentIsTeammate => {
                "Point Claude Code, Cursor, or Codex at Fresh over MCP. Agents use the same document tools you do, free and unlimited locally."
            }
            Self::EverythingIsVersioned => {
                "Every edit lands on your local document first and syncs cleanly when connected, so nothing is ever lost."
            }
        }
    }

    #[must_use]
    pub(crate) const fn next_label(self) -> &'static str {
        match self {
            Self::EverythingIsVersioned => "Get started",
            Self::DesignIsCode | Self::AgentIsTeammate => "Continue",
        }
    }
}

/// Props for `D-03` First-run welcome.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WelcomeProps {
    pub step: WelcomeStep,
}

/// Connection mode in `D-04` and `D-04b`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentMode {
    Local,
    Remote,
}

/// Harness tabs shown in `D-04` Connect your agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgentHarness {
    ClaudeCode,
    Cursor,
    Codex,
    Other,
}

impl AgentHarness {
    pub(crate) const ALL: [Self; 4] = [Self::ClaudeCode, Self::Cursor, Self::Codex, Self::Other];

    #[must_use]
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Cursor => "Cursor",
            Self::Codex => "Codex",
            Self::Other => "Other",
        }
    }

    #[must_use]
    pub(crate) const fn key_suffix(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Cursor => "cursor",
            Self::Codex => "codex",
            Self::Other => "other",
        }
    }

    fn mark(self) -> Option<&'static ui::brand_marks::Mark> {
        match self {
            Self::ClaudeCode => Some(&ui::brand_marks::CLAUDE),
            Self::Cursor => Some(&ui::brand_marks::CURSOR),
            Self::Codex => Some(&ui::brand_marks::CODEX),
            Self::Other => None,
        }
    }
}

/// Props for `D-04` Connect your agent.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ConnectAgentProps<'a> {
    pub mode: AgentMode,
    pub harness: AgentHarness,
    pub copied: bool,
    pub status_text: &'a str,
    pub remote_url: Option<&'a str>,
}

/// One live tool call row in `D-04b` Agent connected.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolCallEntry<'a> {
    pub tool: &'a str,
    pub arg: &'a str,
    pub elapsed_ms: u32,
}

/// Props for `D-04b` Agent connected.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AgentConnectedProps<'a> {
    pub mode: AgentMode,
    pub harness_name: &'a str,
    pub endpoint: &'a str,
    pub calls: &'a [ToolCallEntry<'a>],
}

/// Build the JSON configuration snippet shown in `D-04`.
#[must_use]
pub(crate) fn config_lines(mode: AgentMode, remote_url: Option<&str>) -> Vec<(usize, String)> {
    match mode {
        AgentMode::Local => vec![
            (0, "{".to_owned()),
            (14, "\"mcpServers\": {".to_owned()),
            (28, "\"fresh\": {".to_owned()),
            (42, "\"command\": \"fresh\",".to_owned()),
            (42, "\"args\": [\"mcp\"]".to_owned()),
            (28, "}".to_owned()),
            (14, "}".to_owned()),
            (0, "}".to_owned()),
        ],
        AgentMode::Remote => {
            let url = remote_url.unwrap_or("https://api.freshdesign.ai/mcp");
            vec![
                (0, "{".to_owned()),
                (14, "\"mcpServers\": {".to_owned()),
                (28, "\"fresh\": {".to_owned()),
                (42, format!("\"url\": \"{url}\"")),
                (28, "}".to_owned()),
                (14, "}".to_owned()),
                (0, "}".to_owned()),
            ]
        }
    }
}

/// Format the JSON configuration snippet as a copyable string for `Tx::copy`.
#[must_use]
pub(crate) fn config_snippet(mode: AgentMode, remote_url: Option<&str>) -> String {
    config_lines(mode, remote_url)
        .into_iter()
        .map(|(indent, line)| {
            let spaces = " ".repeat((indent / 7).min(8));
            format!("{spaces}{line}")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Format the connected footer count cleanly (`1 tool called` vs `3 tools called`).
#[must_use]
pub(crate) fn connected_summary(harness_name: &str, call_count: usize) -> String {
    let noun = if call_count == 1 { "tool" } else { "tools" };
    format!("{harness_name} connected · {call_count} {noun} called")
}

#[path = "onboarding_intro.rs"]
mod onboarding_intro;
#[cfg(test)]
pub(crate) use onboarding_intro::{create_account, welcome};
pub(crate) use onboarding_intro::{create_account_live, welcome_live};

impl crate::State {
    /// Open `D-02` Create account from the sign-in screen.
    pub(crate) fn open_create_account(&mut self) {
        self.onboarding = OnboardingStep::CreateAccount;
        self.onboarding_email_error = None;
        self.focus_field = Some("input");
        self.edits += 1;
    }

    /// Validate email on `D-02` Create account and start the real OAuth flow.
    pub(crate) fn submit_create_account(&mut self) {
        let email = self.onboarding_email.text.trim();
        let valid = email.len() >= 5
            && email.contains('@')
            && email
                .split_once('@')
                .is_some_and(|(local, domain)| !local.is_empty() && domain.contains('.'));
        if !valid {
            self.onboarding_email_error = Some("Enter a valid email address.".to_owned());
            self.edits += 1;
            return;
        }
        self.onboarding_email_error = None;
        self.start_sign_in(crate::signin::Provider::Any);
        self.edits += 1;
    }

    /// Open `D-03` First-run welcome at step 0.
    #[cfg(test)]
    pub(crate) fn start_welcome(&mut self) {
        self.onboarding = OnboardingStep::Welcome(WelcomeStep::DesignIsCode);
        self.edits += 1;
    }

    /// Advance through the three `D-03` steps, then land on `D-04` Connect your agent.
    pub(crate) fn advance_welcome(&mut self) {
        self.onboarding = match self.onboarding {
            OnboardingStep::Welcome(WelcomeStep::DesignIsCode) => {
                OnboardingStep::Welcome(WelcomeStep::AgentIsTeammate)
            }
            OnboardingStep::Welcome(WelcomeStep::AgentIsTeammate) => {
                OnboardingStep::Welcome(WelcomeStep::EverythingIsVersioned)
            }
            OnboardingStep::Welcome(WelcomeStep::EverythingIsVersioned) => {
                OnboardingStep::ConnectAgent
            }
            other => other,
        };
        self.edits += 1;
    }

    /// Dismiss onboarding (`Skip` / `Skip for now` / `Back to sign in` / `Escape`).
    pub(crate) fn skip_onboarding(&mut self) {
        self.onboarding = OnboardingStep::None;
        self.onboarding_email_error = None;
        self.edits += 1;
    }

    /// Complete onboarding from `D-04b` (`Done`).
    pub(crate) fn finish_onboarding(&mut self) {
        self.onboarding = OnboardingStep::None;
        self.edits += 1;
    }

    /// Record an incoming MCP tool call and auto-flip `D-04` to `D-04b`.
    pub(crate) fn record_agent_handshake(&mut self, tool: &str, arg: &str, elapsed_ms: u32) {
        self.agent_calls.push(RecordedCall {
            tool: tool.to_owned(),
            arg: arg.to_owned(),
            elapsed_ms,
        });
        if self.agent_calls.len() > 8 {
            self.agent_calls.remove(0);
        }
        if self.onboarding == OnboardingStep::ConnectAgent {
            self.onboarding = OnboardingStep::AgentConnected;
        }
        self.edits += 1;
    }
}

/// Active onboarding overlay for `live_view` and `home::view`, if any.
#[must_use]
pub(crate) fn overlay_live(s: &crate::State, p: Palette) -> Option<El> {
    match s.onboarding {
        OnboardingStep::None => None,
        OnboardingStep::CreateAccount => Some(create_account_live(s, p)),
        OnboardingStep::Welcome(step) => Some(welcome_live(step, p)),
        OnboardingStep::ConnectAgent => Some(connect_agent_live(s, p)),
        OnboardingStep::AgentConnected => Some(agent_connected_live(s, p)),
    }
}

/// **D-04** Connect your coding agent, wired to live `State`.
#[must_use]
pub(crate) fn connect_agent_live(s: &crate::State, p: Palette) -> El {
    let remote_url = format!("{}/mcp", crate::api::base_url().trim_end_matches('/'));
    let copied = s.copied.as_ref().is_some_and(|(key, _)| key == "d04-copy");
    let status_text = match s.onboarding_mode {
        AgentMode::Local => {
            if s.mcp_http {
                "Listening on 127.0.0.1:7341. Waiting for your agent to connect..."
            } else {
                "Waiting for your agent to connect..."
            }
        }
        AgentMode::Remote => "Waiting for your remote agent to sign in and connect...",
    };
    build_connect_agent(
        true,
        ConnectAgentProps {
            mode: s.onboarding_mode,
            harness: s.onboarding_harness,
            copied,
            status_text,
            remote_url: Some(&remote_url),
        },
        p,
    )
}

/// **D-04b** Agent connected, wired to live `State`.
#[must_use]
pub(crate) fn agent_connected_live(s: &crate::State, p: Palette) -> El {
    let endpoint = match s.onboarding_mode {
        AgentMode::Local => format!("local · 127.0.0.1:{}", crate::mcp::PORT),
        AgentMode::Remote => format!("{}/mcp", crate::api::base_url().trim_end_matches('/')),
    };
    let fallback = [ToolCallEntry {
        tool: "initialize",
        arg: "mcp handshake",
        elapsed_ms: 2,
    }];
    let recorded: Vec<ToolCallEntry<'_>> = s
        .agent_calls
        .iter()
        .map(|call| ToolCallEntry {
            tool: &call.tool,
            arg: &call.arg,
            elapsed_ms: call.elapsed_ms,
        })
        .collect();
    let calls = if recorded.is_empty() {
        &fallback[..]
    } else {
        &recorded[..]
    };
    build_agent_connected(
        true,
        AgentConnectedProps {
            mode: s.onboarding_mode,
            harness_name: s.onboarding_harness.label(),
            endpoint: &endpoint,
            calls,
        },
        p,
    )
}

/// **D-04** Connect your coding agent (pure builder for unit tests).
#[cfg(test)]
#[must_use]
pub(crate) fn connect_agent(props: ConnectAgentProps<'_>, p: Palette) -> El {
    build_connect_agent(false, props, p)
}

fn build_connect_agent(interactive: bool, props: ConnectAgentProps<'_>, p: Palette) -> El {
    let mut tabs = row().key("d04-tabs").gap(3.0);
    for harness in AgentHarness::ALL {
        let active = harness == props.harness;
        let mut tab = row()
            .key(format!("d04-tab-{}", harness.key_suffix()))
            .role("button")
            .label(harness.label())
            .focusable(true)
            .h(28.0)
            .center_y()
            .gap(space::S2)
            .px(11.0)
            .radius(radius::CONTROL)
            .fill(if active { c(p.raised) } else { ui::clear() });
        if let Some(mark) = harness.mark() {
            let glyph = rune::icon(mark.icon, 12.0);
            tab = tab.child(if mark.mono {
                glyph.color(c(if active { p.text } else { p.text_faint }))
            } else {
                glyph
            });
        }
        tab = tab.child(text(harness.label()).font(body_style()).color(c(if active {
            p.text
        } else {
            p.text_faint
        })));
        if interactive {
            tab = tab.on_press(move |st: &mut crate::State| {
                st.onboarding_harness = harness;
                st.edits += 1;
            });
        }
        tabs = tabs.child(tab);
    }

    let mut code = col()
        .key("d04-code-body")
        .w_full()
        .gap(2.0)
        .px(18.0)
        .pt(15.0)
        .pb(17.0);
    for (idx, (indent, line)) in config_lines(props.mode, props.remote_url)
        .into_iter()
        .enumerate()
    {
        let tone = match indent {
            28 => ui::tokens::fixed::SELECT,
            0 => p.text_faint,
            _ => p.text_dim,
        };
        code = code.child(
            row()
                .key(format!("d04-ln-{idx}"))
                .pl(indent as f32)
                .child(text(line).font(mono_label_style()).color(c(tone))),
        );
    }

    let mut copy_btn = copy_button("d04-copy", props.copied, p);
    if interactive {
        let snippet = config_snippet(props.mode, props.remote_url);
        copy_btn = copy_btn.on_press(move |st: &mut crate::State, tx: &mut rune::Tx| {
            tx.copy(snippet.clone());
            tx.motion(rune::Spring::new(0.22, 0.0));
            st.copied = Some(("d04-copy".to_owned(), st.clock));
        });
    }

    let code_box = col()
        .key("d04-code-box")
        .w_full()
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .clip_rounded(radius::CARD)
        .child(
            row()
                .key("d04-code-head")
                .w_full()
                .center_y()
                .px(9.0)
                .py(space::S4)
                .border(1.0, c(p.line))
                .child(tabs)
                .child(row().key("d04-tab-sp").grow(1.0))
                .child(copy_btn),
        )
        .child(code);

    let mut skip = button("d04-skip", "Skip for now", Emphasis::Ghost, p);
    if interactive {
        skip = skip.on_press(|st: &mut crate::State| st.skip_onboarding());
    }

    agent_modal(
        interactive,
        "d04",
        props.mode,
        code_box,
        p.text_faint,
        props.status_text.to_owned(),
        p.text,
        skip,
        p,
    )
}

/// **D-04b** Agent connected (pure builder for unit tests).
#[cfg(test)]
#[must_use]
pub(crate) fn agent_connected(props: AgentConnectedProps<'_>, p: Palette) -> El {
    build_agent_connected(false, props, p)
}

fn build_agent_connected(interactive: bool, props: AgentConnectedProps<'_>, p: Palette) -> El {
    let mut rows = col()
        .key("d04b-rows")
        .w_full()
        .px(18.0)
        .pt(space::S4)
        .pb(space::S5);
    for (idx, call) in props.calls.iter().enumerate() {
        rows = rows.child(
            row()
                .key(format!("d04b-call-{idx}"))
                .w_full()
                .h(34.0)
                .center_y()
                .gap(10.0)
                .child(rune::icon(&ui::icon::CONFIRM, 13.0).color(c(p.accept)))
                .child(
                    text(call.tool.to_owned())
                        .font(mono_label_style())
                        .color(c(p.text)),
                )
                .child(
                    text(call.arg.to_owned())
                        .font(mono_label_style())
                        .color(c(p.text_faint))
                        .grow(1.0),
                )
                .child(
                    text(format!("{}ms", call.elapsed_ms))
                        .font(mono_label_style())
                        .color(c(p.text_faint)),
                ),
        );
    }
    rows = rows.child(
        row().key("d04b-note").w_full().h(30.0).center_y().child(
            text("Unlimited on local. No quota, no account needed.")
                .font(label_style())
                .color(c(p.text_faint)),
        ),
    );

    let log_box = col()
        .key("d04b-log")
        .w_full()
        .radius(radius::CARD)
        .fill(c(p.well))
        .border(1.0, c(p.line))
        .clip_rounded(radius::CARD)
        .child(
            row()
                .key("d04b-log-head")
                .w_full()
                .center_y()
                .pl(18.0)
                .pr(space::S5)
                .py(13.0)
                .border(1.0, c(p.line))
                .child(
                    row()
                        .key("d04b-id")
                        .center_y()
                        .gap(9.0)
                        .child(
                            text(props.harness_name.to_owned())
                                .font(ui_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text(props.endpoint.to_owned())
                                .font(label_style())
                                .color(c(p.text_faint)),
                        ),
                )
                .child(row().key("d04b-id-sp").grow(1.0))
                .child(chip("d04b-chip", "Connected", p.accept, p)),
        )
        .child(rows);

    let mut done = button("d04b-done", "Done", Emphasis::Ghost, p);
    if interactive {
        done = done.on_press(|st: &mut crate::State| st.finish_onboarding());
    }

    agent_modal(
        interactive,
        "d04b",
        props.mode,
        log_box,
        p.accept,
        connected_summary(props.harness_name, props.calls.len()),
        p.text,
        done,
        p,
    )
}

#[allow(clippy::too_many_arguments)]
fn agent_modal(
    interactive: bool,
    prefix: &str,
    mode: AgentMode,
    body: El,
    dot_color: ui::Color,
    status: String,
    status_color: ui::Color,
    action: El,
    p: Palette,
) -> El {
    let text_tone = if prefix == "d04" {
        p.text_faint
    } else {
        status_color
    };
    let modal = col()
        .key(format!("{prefix}-modal"))
        .w(760.0)
        .h(556.0)
        .radius(radius::MODAL)
        .fill(c(p.raised))
        .border(1.0, c(p.line_strong))
        .shadow(28.0, 70.0, c(p.shadow))
        .clip_rounded(radius::MODAL)
        .child(
            col()
                .key(format!("{prefix}-content"))
                .w_full()
                .gap(26.0)
                .px(38.0)
                .pt(34.0)
                .child(
                    col()
                        .key(format!("{prefix}-head"))
                        .w_full()
                        .gap(9.0)
                        .child(
                            text("Connect your coding agent")
                                .font(heading_style())
                                .color(c(p.text)),
                        )
                        .child(
                            text("Unlimited, free, and it works offline.")
                                .font(ui_style())
                                .color(c(p.text_faint)),
                        ),
                )
                .child(mode_cards(interactive, mode, p))
                .child(body),
        )
        .child(el().key(format!("{prefix}-flex-sp")).grow(1.0))
        .child(
            row()
                .key(format!("{prefix}-foot"))
                .w_full()
                .center_y()
                .px(38.0)
                .pt(18.0)
                .pb(24.0)
                .border(1.0, c(p.line))
                .child(
                    row()
                        .key(format!("{prefix}-status"))
                        .center_y()
                        .gap(9.0)
                        .child(
                            el().key(format!("{prefix}-dot"))
                                .size(7.0, 7.0)
                                .radius(radius::PILL)
                                .fill(c(dot_color)),
                        )
                        .child(text(status).font(ui_style()).color(c(text_tone))),
                )
                .child(row().key(format!("{prefix}-foot-sp")).grow(1.0))
                .child(action),
        );

    col()
        .key(format!("{prefix}-live"))
        .w_full()
        .h_full()
        .center()
        .fill(c(p.bg))
        .child(modal)
}

fn mode_cards(interactive: bool, mode: AgentMode, p: Palette) -> El {
    let card =
        |key: &str, title: &str, desc: &str, badge: Option<(&str, bool)>, target: AgentMode| {
            let on = mode == target;
            let mut head = row()
                .key(format!("{key}-head"))
                .center_y()
                .gap(space::S4)
                .child(text(title.to_owned()).font(ui_style()).color(c(p.text)));
            if let Some((label, solid)) = badge {
                head = head.child(if solid {
                    row()
                        .key(format!("{key}-badge"))
                        .center()
                        .h(18.0)
                        .px(7.0)
                        .radius(radius::PILL)
                        .fill(c(p.accent))
                        .child(
                            text(label.to_owned())
                                .font(label_style())
                                .color(c(p.on_accent)),
                        )
                } else {
                    chip(&format!("{key}-badge"), label, p.text_faint, p)
                });
            }
            let mut card = col()
                .key(key)
                .role("button")
                .label(title)
                .focusable(true)
                .grow(1.0)
                .gap(7.0)
                .padding(18.0)
                .radius(radius::CARD)
                .fill(c(if on { p.well } else { p.panel }))
                .border(
                    if on { 1.5 } else { 1.0 },
                    c(if on { p.accent } else { p.line_strong }),
                )
                .child(head)
                .child(
                    text(desc.to_owned())
                        .font(body_style())
                        .color(c(p.text_dim)),
                );
            if interactive {
                card = card.on_press(move |st: &mut crate::State| {
                    st.onboarding_mode = target;
                    st.edits += 1;
                });
            }
            card
        };

    row()
        .key("d04-modes")
        .w_full()
        .gap(14.0)
        .child(card(
            "d04-mode-local",
            "Local",
            "Runs on this Mac. No network, no limits.",
            Some(("Recommended", true)),
            AgentMode::Local,
        ))
        .child(card(
            "d04-mode-remote",
            "Remote",
            "For CI and cloud agents.",
            Some(("Requires sign-in", false)),
            AgentMode::Remote,
        ))
}

#[cfg(test)]
#[path = "onboarding_tests.rs"]
mod tests;
