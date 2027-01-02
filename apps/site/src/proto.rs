//! Share-link Play mode for interactive prototypes (Phase G, 0048).
//!
//! When a document has zero valid interactions, `apps/site` emits zero Play
//! chrome, zero extra CSS, and zero script so ordinary share pages remain
//! byte-compatible with the strict static baseline.
//!
//! When a document carries valid `data-interactions`, this module ships a
//! fixed, declarative runtime authored by `apps/site` itself. It reads only
//! validated `data-interactions` and `data-fixed` attributes, never calls
//! `eval` or `innerHTML`, re-checks URL schemes before calling `window.open`
//! with `noopener,noreferrer`, and is gated by a strict SHA-256 CSP hash.

use doc::jsx::{Node, Tree, node::key};

use crate::render;

/// Base Content-Security-Policy for non-prototype share pages and gates.
pub const CSP_BASE: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src https: data:; \
     form-action 'self'; frame-ancestors 'none'; base-uri 'none'";

/// Base64 SHA-256 digest of [`PLAYER_JS`], verified by unit tests.
pub const PLAYER_JS_SHA256: &str = "oq88uzxZ2EUDlX//HuOxk02qaOWL7kWYPzd0VjvIF7E=";

/// Static CSS added only when a share page carries valid prototype flows.
const PLAYER_CSS: &str = "\
#proto-bar{margin-left:auto;display:flex;align-items:center;gap:8px}\
#proto-bar button{padding:3px 10px;border:1px solid #3A3A40;border-radius:4px;\
background:#18181B;color:#ECEDEE;font-size:11px;font-weight:500;cursor:pointer}\
#proto-bar button[aria-pressed=\"true\"]{background:#34D399;border-color:#34D399;color:#022C22}\
#proto-bar button[hidden],#proto-hint[hidden]{display:none}\
#proto-hint{color:#A1A1AA;font-size:11px}\
#page [data-proto-frame][hidden]{display:none}\
body[data-proto=\"play\"] #page [data-interactions]{cursor:pointer}\
body[data-proto=\"play\"] #page [data-fixed=\"true\"]{position:fixed;z-index:20}\
.proto-layer{box-sizing:border-box;position:fixed;inset:0;z-index:40;display:flex;padding:16px;\
align-items:center;justify-content:center}\
.proto-layer[data-pos=\"top\"]{align-items:flex-start}\
.proto-layer[data-pos=\"bottom\"]{align-items:flex-end}\
.proto-layer[data-pos=\"left\"]{justify-content:flex-start}\
.proto-layer[data-pos=\"right\"]{justify-content:flex-end}\
.proto-scrim{background:rgba(0,0,0,0.6)}\
@keyframes proto-fade{from{opacity:0}to{opacity:1}}\
@keyframes proto-slide-in{from{opacity:0;transform:translateX(24px)}to{opacity:1;transform:translateX(0)}}\
.proto-dissolve{animation:proto-fade 200ms ease both}\
.proto-slide{animation:proto-slide-in 200ms ease both}\
@media (prefers-reduced-motion:reduce){.proto-dissolve,.proto-slide{animation:none}}";

/// Fixed declarative prototype player script. Zero `eval`, zero user code.
const PLAYER_JS: &str = concat!(
    "(function(){",
    "\"use strict\";",
    "var body=document.body;",
    "var page=document.getElementById(\"page\");",
    "var toggle=document.getElementById(\"proto-toggle\");",
    "var backBtn=document.getElementById(\"proto-back\");",
    "var hint=document.getElementById(\"proto-hint\");",
    "if(!body||!page||!toggle)return;",
    "var playing=false,history=[],overlays=[],activeFrame=null,origHidden=new Map();",
    "function safeUrl(u){",
    "if(!u||/[\\s;]/.test(u))return false;",
    "var l=u.toLowerCase();",
    "return u[0]===\"/\"||u[0]===\"#\"||u[0]===\".\"||l.indexOf(\"https://\")===0||l.indexOf(\"mailto:\")===0;",
    "}",
    "function isId(s){return /^[1-9][0-9]*$/.test(s);}",
    "function parseInteractions(raw){",
    "var out=[];if(!raw)return out;",
    "var entries=raw.split(\";\");",
    "for(var i=0;i<entries.length;i++){",
    "var tokens=entries[i].trim().split(/\\s+/);",
    "var tr=null,key=null,act=null,target=null,url=null;",
    "var trans=\"none\",dur=null,pos=\"center\",scrim=true,outside=true;",
    "for(var j=0;j<tokens.length;j++){",
    "var tok=tokens[j],idx=tok.indexOf(\":\");if(idx<1)continue;",
    "var k=tok.slice(0,idx),v=tok.slice(idx+1);",
    "if(k===\"trigger\"){",
    "if(v===\"click\"||v===\"hover\"||v===\"press\")tr=v;",
    "else if(v.indexOf(\"key:\")===0&&v.length>4){tr=\"key\";key=v.slice(4);}",
    "}else if(k===\"action\"){",
    "if(v===\"close\"||v===\"back\")act=v;",
    "else if(v.indexOf(\"navigate:\")===0&&isId(v.slice(9))){act=\"navigate\";target=v.slice(9);}",
    "else if(v.indexOf(\"overlay:\")===0&&isId(v.slice(8))){act=\"overlay\";target=v.slice(8);}",
    "else if(v.indexOf(\"url:\")===0&&safeUrl(v.slice(4))){act=\"url\";url=v.slice(4);}",
    "}else if(k===\"transition\"){",
    "if(v===\"dissolve\"||v===\"slide\")trans=v;else trans=\"none\";",
    "}else if(k===\"duration\"){",
    "if(/^[0-9]+$/.test(v))dur=Math.min(2000,parseInt(v,10));",
    "}else if(k===\"pos\"){",
    "if(v===\"top\"||v===\"bottom\"||v===\"left\"||v===\"right\")pos=v;else pos=\"center\";",
    "}else if(k===\"scrim\"){",
    "if(v===\"false\")scrim=false;else if(v===\"true\")scrim=true;",
    "}else if(k===\"outside\"){",
    "if(v===\"false\")outside=false;else if(v===\"true\")outside=true;",
    "}}",
    "if(tr&&act){",
    "if(trans===\"none\")dur=0;else if(dur===null)dur=200;",
    "out.push({tr:tr,key:key,act:act,target:target,url:url,trans:trans,dur:dur,pos:pos,scrim:scrim,outside:outside});",
    "}}return out;}",
    "function findTarget(id){return isId(id)?page.querySelector('[data-node-id=\"'+id+'\"]'):null;}",
    "function isVisible(el){return !!(el&&!el.closest(\"[hidden]\"));}",
    "function rememberHidden(el){if(!origHidden.has(el))origHidden.set(el,el.hidden);}",
    "function applyTransition(el,trans,dur){",
    "el.classList.remove(\"proto-dissolve\",\"proto-slide\");",
    "if(trans===\"dissolve\"||trans===\"slide\"){",
    "el.style.animationDuration=dur+\"ms\";void el.offsetWidth;",
    "el.classList.add(trans===\"dissolve\"?\"proto-dissolve\":\"proto-slide\");",
    "}else{el.style.animationDuration=\"\";}}",
    "function updateBack(){if(backBtn)backBtn.hidden=!playing||history.length===0;}",
    "function closeTopOverlay(){",
    "var top=overlays.pop();if(!top)return;",
    "top.el.classList.remove(\"proto-dissolve\",\"proto-slide\");",
    "top.el.style.animationDuration=\"\";",
    "top.el.hidden=top.wasHidden;",
    "if(top.placeholder.parentNode){",
    "top.placeholder.parentNode.insertBefore(top.el,top.placeholder);",
    "top.placeholder.parentNode.removeChild(top.placeholder);}",
    "if(top.layer.parentNode)top.layer.parentNode.removeChild(top.layer);}",
    "function navigate(id,push,trans,dur){",
    "var next=findTarget(id);if(!next)return;",
    "while(overlays.length>0)closeTopOverlay();",
    "if(push&&activeFrame&&activeFrame!==next){",
    "var prevId=activeFrame.getAttribute(\"data-node-id\");",
    "if(prevId&&isId(prevId))history.push(prevId);}",
    "if(activeFrame&&activeFrame!==next){rememberHidden(activeFrame);activeFrame.hidden=true;}",
    "rememberHidden(next);next.hidden=false;activeFrame=next;",
    "applyTransition(next,trans,dur);updateBack();}",
    "function openOverlay(item){",
    "var el=findTarget(item.target);if(!el)return;",
    "for(var q=0;q<overlays.length;q++){if(overlays[q].el===el)return;}",
    "var layer=document.createElement(\"div\");",
    "layer.className=\"proto-layer\"+(item.scrim?\" proto-scrim\":\"\");",
    "layer.setAttribute(\"data-pos\",item.pos);",
    "if(item.outside)layer.addEventListener(\"click\",function(e){if(e.target===layer)closeTopOverlay();});",
    "var ph=document.createComment(\"proto-ph\"),wasHidden=el.hidden;",
    "if(el.parentNode)el.parentNode.insertBefore(ph,el);",
    "el.hidden=false;layer.appendChild(el);page.appendChild(layer);",
    "applyTransition(el,item.trans,item.dur);",
    "overlays.push({el:el,placeholder:ph,layer:layer,wasHidden:wasHidden});}",
    "function run(item){",
    "if(!playing)return;",
    "if(item.act===\"navigate\")navigate(item.target,true,item.trans,item.dur);",
    "else if(item.act===\"overlay\")openOverlay(item);",
    "else if(item.act===\"close\")closeTopOverlay();",
    "else if(item.act===\"back\"){if(history.length>0)navigate(history.pop(),false,\"none\",0);}",
    "else if(item.act===\"url\"&&safeUrl(item.url))window.open(item.url,\"_blank\",\"noopener,noreferrer\");}",
    "function setPlaying(on){",
    "playing=on;",
    "if(on){",
    "body.setAttribute(\"data-proto\",\"play\");",
    "toggle.setAttribute(\"aria-pressed\",\"true\");",
    "toggle.textContent=\"Stop\";",
    "if(hint)hint.hidden=false;",
    "activeFrame=page.querySelector(\"[data-proto-frame]:not([hidden])\")||page.querySelector(\"[data-proto-frame]\")||page.querySelector(\"[data-node-id]\")||null;",
    "}else{",
    "while(overlays.length>0)closeTopOverlay();",
    "origHidden.forEach(function(was,el){",
    "el.hidden=was;el.classList.remove(\"proto-dissolve\",\"proto-slide\");el.style.animationDuration=\"\";});",
    "origHidden.clear();history=[];activeFrame=null;",
    "body.removeAttribute(\"data-proto\");",
    "toggle.setAttribute(\"aria-pressed\",\"false\");",
    "toggle.textContent=\"Play\";",
    "if(hint)hint.hidden=true;}",
    "updateBack();}",
    "var keyBindings=[];",
    "var nodes=page.querySelectorAll(\"[data-interactions]\");",
    "for(var n=0;n<nodes.length;n++){(function(el){",
    "var items=parseInteractions(el.getAttribute(\"data-interactions\"));",
    "for(var i=0;i<items.length;i++){(function(item){",
    "if(item.tr===\"click\")el.addEventListener(\"click\",function(e){if(playing){e.stopPropagation();run(item);}});",
    "else if(item.tr===\"hover\")el.addEventListener(\"mouseenter\",function(){run(item);});",
    "else if(item.tr===\"press\")el.addEventListener(\"pointerdown\",function(){run(item);});",
    "else if(item.tr===\"key\")keyBindings.push({el:el,item:item});",
    "})(items[i]);}})(nodes[n]);}",
    "toggle.addEventListener(\"click\",function(){setPlaying(!playing);});",
    "if(backBtn)backBtn.addEventListener(\"click\",function(){if(playing&&history.length>0)navigate(history.pop(),false,\"none\",0);});",
    "document.addEventListener(\"keydown\",function(e){",
    "if(!playing)return;",
    "var tag=e.target&&e.target.tagName;",
    "var editing=tag===\"INPUT\"||tag===\"TEXTAREA\"||tag===\"SELECT\"||(e.target&&e.target.isContentEditable);",
    "if(e.key===\"Escape\"){",
    "if(overlays.length>0){for(var j=0;j<keyBindings.length;j++){if(keyBindings[j].item.key===\"Escape\"&&isVisible(keyBindings[j].el)){run(keyBindings[j].item);return;}}}",
    "setPlaying(false);return;}",
    "if(editing)return;",
    "var due=[];for(var i=0;i<keyBindings.length;i++){if(keyBindings[i].item.key===e.key&&isVisible(keyBindings[i].el))due.push(keyBindings[i].item);}",
    "for(var k=0;k<due.length;k++)run(due[k]);});",
    "})();"
);

/// Play mode toggle bar rendered inside `#chrome` for prototype shares.
const CHROME_BAR: &str = "\
<div id=\"proto-bar\">\
<button type=\"button\" id=\"proto-toggle\" aria-pressed=\"false\">Play</button>\
<button type=\"button\" id=\"proto-back\" hidden>Back</button>\
<span id=\"proto-hint\" hidden>Esc to exit</span>\
</div>";

/// Return true if `tree` contains at least one valid, safe interaction that
/// will reach the rendered HTML.
#[must_use]
pub fn has_interactions(tree: &Tree) -> bool {
    node_has_interactions(&tree.root)
}

/// Return true if any frame tree in `trees` carries at least one valid, safe
/// interaction.
#[must_use]
pub fn has_any_interactions(trees: &[&Tree]) -> bool {
    trees.iter().any(|tree| has_interactions(tree))
}

fn node_has_interactions(n: &Node) -> bool {
    if n.is_text() {
        return false;
    }
    if n.is_fragment() || n.is_component() {
        return n.children().iter().any(node_has_interactions);
    }
    let tag = n.tag();
    if !render::is_allowed_tag(tag) {
        if render::is_opaque_tag(tag) {
            return false;
        }
        return n.children().iter().any(node_has_interactions);
    }
    if let Some(raw) = n.get(&format!("{}{}", key::PROP, doc::proto::INTERACTIONS_PROP)) {
        let unquoted = render::unquote(raw);
        if render::validate_interactions(&unquoted).is_some() {
            return true;
        }
    }
    n.children().iter().any(node_has_interactions)
}

/// Play mode chrome markup injected into `#chrome` when flows exist.
#[must_use]
pub const fn chrome_bar() -> &'static str {
    CHROME_BAR
}

/// Play mode stylesheet injected into `<head>` when flows exist.
#[must_use]
pub const fn styles() -> &'static str {
    PLAYER_CSS
}

/// Inline player script body.
#[must_use]
pub const fn script() -> &'static str {
    PLAYER_JS
}

/// Complete `<script>...</script>` tag for prototype share pages.
#[must_use]
pub fn script_tag() -> String {
    format!("<script>{PLAYER_JS}</script>")
}

/// Content-Security-Policy header for a reply.
///
/// Non-prototype pages keep `default-src 'none'`. Prototype pages admit only
/// the exact SHA-256 hash of [`PLAYER_JS`].
#[must_use]
pub fn csp(has_proto: bool) -> String {
    if !has_proto {
        return CSP_BASE.to_string();
    }
    format!(
        "default-src 'none'; script-src 'sha256-{PLAYER_JS_SHA256}'; \
         style-src 'unsafe-inline'; img-src https: data:; \
         form-action 'self'; frame-ancestors 'none'; base-uri 'none'"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: [u32; 64] = [
        0x428a_2f98,
        0x7137_4491,
        0xb5c0_fbcf,
        0xe9b5_dba5,
        0x3956_c25b,
        0x59f1_11f1,
        0x923f_82a4,
        0xab1c_5ed5,
        0xd807_aa98,
        0x1283_5b01,
        0x2431_85be,
        0x550c_7dc3,
        0x72be_5d74,
        0x80de_b1fe,
        0x9bdc_06a7,
        0xc19b_f174,
        0xe49b_69c1,
        0xefbe_4786,
        0x0fc1_9dc6,
        0x240c_a1cc,
        0x2de9_2c6f,
        0x4a74_84aa,
        0x5cb0_a9dc,
        0x76f9_88da,
        0x983e_5152,
        0xa831_c66d,
        0xb003_27c8,
        0xbf59_7fc7,
        0xc6e0_0bf3,
        0xd5a7_9147,
        0x06ca_6351,
        0x1429_2967,
        0x27b7_0a85,
        0x2e1b_2138,
        0x4d2c_6dfc,
        0x5338_0d13,
        0x650a_7354,
        0x766a_0abb,
        0x81c2_c92e,
        0x9272_2c85,
        0xa2bf_e8a1,
        0xa81a_664b,
        0xc24b_8b70,
        0xc76c_51a3,
        0xd192_e819,
        0xd699_0624,
        0xf40e_3585,
        0x106a_a070,
        0x19a4_c116,
        0x1e37_6c08,
        0x2748_774c,
        0x34b0_bcb5,
        0x391c_0cb3,
        0x4ed8_aa4a,
        0x5b9c_ca4f,
        0x682e_6ff3,
        0x748f_82ee,
        0x78a5_636f,
        0x84c8_7814,
        0x8cc7_0208,
        0x90be_fffa,
        0xa450_6ceb,
        0xbef9_a3f7,
        0xc671_78f2,
    ];

    fn sha256(data: &[u8]) -> [u8; 32] {
        let mut h: [u32; 8] = [
            0x6a09_e667,
            0xbb67_ae85,
            0x3c6e_f372,
            0xa54f_f53a,
            0x510e_527f,
            0x9b05_688c,
            0x1f83_d9ab,
            0x5be0_cd19,
        ];
        let mut msg = data.to_vec();
        let bit_len = (data.len() as u64) * 8;
        msg.push(0x80);
        while (msg.len() % 64) != 56 {
            msg.push(0);
        }
        msg.extend_from_slice(&bit_len.to_be_bytes());
        for chunk in msg.as_chunks::<64>().0 {
            let mut w = [0u32; 64];
            for i in 0..16 {
                w[i] = u32::from_be_bytes([
                    chunk[i * 4],
                    chunk[i * 4 + 1],
                    chunk[i * 4 + 2],
                    chunk[i * 4 + 3],
                ]);
            }
            for i in 16..64 {
                let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
                let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
                w[i] = w[i - 16]
                    .wrapping_add(s0)
                    .wrapping_add(w[i - 7])
                    .wrapping_add(s1);
            }
            let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
            for i in 0..64 {
                let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
                let ch = (e & f) ^ ((!e) & g);
                let t1 = hh
                    .wrapping_add(s1)
                    .wrapping_add(ch)
                    .wrapping_add(K[i])
                    .wrapping_add(w[i]);
                let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
                let maj = (a & b) ^ (a & c) ^ (b & c);
                let t2 = s0.wrapping_add(maj);
                hh = g;
                g = f;
                f = e;
                e = d.wrapping_add(t1);
                d = c;
                c = b;
                b = a;
                a = t1.wrapping_add(t2);
            }
            h[0] = h[0].wrapping_add(a);
            h[1] = h[1].wrapping_add(b);
            h[2] = h[2].wrapping_add(c);
            h[3] = h[3].wrapping_add(d);
            h[4] = h[4].wrapping_add(e);
            h[5] = h[5].wrapping_add(f);
            h[6] = h[6].wrapping_add(g);
            h[7] = h[7].wrapping_add(hh);
        }
        let mut out = [0u8; 32];
        for (i, word) in h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn base64_encode(bytes: &[u8]) -> String {
        const TABLE: &[u8; 64] =
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b0 = u32::from(chunk[0]);
            let b1 = if chunk.len() > 1 {
                u32::from(chunk[1])
            } else {
                0
            };
            let b2 = if chunk.len() > 2 {
                u32::from(chunk[2])
            } else {
                0
            };
            let n = (b0 << 16) | (b1 << 8) | b2;
            out.push(TABLE[((n >> 18) & 63) as usize] as char);
            out.push(TABLE[((n >> 12) & 63) as usize] as char);
            out.push(if chunk.len() > 1 {
                TABLE[((n >> 6) & 63) as usize] as char
            } else {
                '='
            });
            out.push(if chunk.len() > 2 {
                TABLE[(n & 63) as usize] as char
            } else {
                '='
            });
        }
        out
    }

    #[test]
    fn sha256_matches_known_nist_vector() {
        assert_eq!(
            base64_encode(&sha256(b"abc")),
            "ungWv48Bz+pBQUDeXa4iI7ADYaOWF3qctBD/YfIAFa0="
        );
    }

    #[test]
    fn player_js_sha256_matches_constant() {
        let actual = base64_encode(&sha256(PLAYER_JS.as_bytes()));
        assert_eq!(
            PLAYER_JS_SHA256, actual,
            "update PLAYER_JS_SHA256 to match PLAYER_JS: {actual}"
        );
    }

    #[test]
    fn player_js_has_no_unsafe_sinks() {
        for forbidden in [
            "eval(",
            "new Function",
            "innerHTML",
            "outerHTML",
            "document.write",
        ] {
            assert!(
                !PLAYER_JS.contains(forbidden),
                "player script must not contain {forbidden}"
            );
        }
        for required in [
            "noopener,noreferrer",
            "Escape",
            "click",
            "hover",
            "press",
            "navigate",
            "overlay",
            "close",
            "back",
            "dissolve",
            "slide",
            "scrim",
            "outside",
        ] {
            assert!(
                PLAYER_JS.contains(required),
                "player script missing {required}"
            );
        }
    }

    #[test]
    fn csp_stays_strict_without_proto_and_hashes_with_proto() {
        assert!(!csp(false).contains("script-src"));
        assert_eq!(csp(false), CSP_BASE);
        let with_proto = csp(true);
        assert!(with_proto.contains(&format!("script-src 'sha256-{PLAYER_JS_SHA256}'")));
        assert!(!with_proto.contains("unsafe-eval"));
    }

    #[test]
    fn has_any_interactions_handles_multi_frame_documents() {
        let plain = doc::jsx::parse_frame(
            "export default function A() { return (<div>plain</div>); }",
            "A",
        )
        .expect("parse plain");
        let flow = doc::jsx::parse_frame(
            r#"export default function B() { return (<button data-interactions="trigger:click action:navigate:2">Go</button>); }"#,
            "B",
        )
        .expect("parse flow");
        assert!(!has_any_interactions(&[&plain]));
        assert!(has_any_interactions(&[&plain, &flow]));
    }

    fn render_share(source: &str) -> crate::serve::Reply {
        let docs = crate::documents::Fixture::new().open("t", "Proto", source);
        crate::serve::view(&docs, &crate::theme(), "t")
    }

    #[test]
    fn non_prototype_share_emits_no_play_chrome_or_script() {
        let reply = render_share(
            r#"export default function Home() { return (<div className="p-4">Static</div>); }"#,
        );
        assert_eq!(reply.status, 200);
        assert!(!reply.has_proto);
        assert!(!reply.html.contains("id=\"proto-bar\""));
        assert!(!reply.html.contains("id=\"proto-toggle\""));
        assert!(!reply.html.to_lowercase().contains("<script"));
        assert!(!reply.html.contains("data-interactions"));
        assert!(!reply.html.contains("data-fixed"));
    }

    #[test]
    fn prototype_share_emits_play_toggle_canonical_interactions_and_fixed() {
        let reply = render_share(
            r#"export default function Home() {
  return (
    <div className="p-4">
      <header data-fixed="true">Top</header>
      <button data-interactions="action:overlay:42 trigger:click scrim:true pos:top duration:250 transition:slide">
        Open
      </button>
    </div>
  );
}"#,
        );
        assert_eq!(reply.status, 200);
        assert!(reply.has_proto);
        assert!(reply.html.contains("id=\"proto-bar\""));
        assert!(reply.html.contains("id=\"proto-toggle\""));
        assert!(reply.html.contains("<script>"));
        assert!(reply.html.contains("data-fixed=\"true\""));
        assert!(reply.html.contains(
            "data-interactions=\"trigger:click action:overlay:42 transition:slide duration:250 pos:top\""
        ));
    }

    #[test]
    fn only_exact_true_emits_data_fixed() {
        for bad in ["false", "yes", "1", "true; onclick=alert(1)"] {
            let reply = render_share(&format!(
                r#"export default function Home() {{ return (<div data-fixed="{bad}">x</div>); }}"#
            ));
            assert!(
                !reply.html.contains("data-fixed="),
                "{bad} must be dropped: {}",
                reply.html
            );
        }
        let bare =
            render_share(r#"export default function Home() { return (<div data-fixed>x</div>); }"#);
        assert!(bare.html.contains("data-fixed=\"true\""));
    }

    #[test]
    fn unsafe_urls_and_malformed_entries_are_stripped() {
        let only_bad = render_share(
            r#"export default function Home() {
  return (
    <button data-interactions="bogus; trigger:click action:navigate:0; trigger:click action:url:javascript:alert(1); trigger:click action:url:data:text/html,boom; trigger:click action:url:vbscript:msgbox(1)">
      Bad
    </button>
  );
}"#,
        );
        assert_eq!(only_bad.status, 200);
        assert!(!only_bad.has_proto, "no valid flows remain");
        assert!(!only_bad.html.contains("data-interactions"));
        assert!(!only_bad.html.contains("id=\"proto-toggle\""));
        assert!(!only_bad.html.to_lowercase().contains("<script"));

        let mixed = render_share(
            r#"export default function Home() {
  return (
    <button data-interactions="junk; trigger:click action:url:javascript:alert(1); trigger:click action:url:data:text/html,x; trigger:click action:navigate:7">
      Mixed
    </button>
  );
}"#,
        );
        assert!(mixed.has_proto);
        assert!(
            mixed
                .html
                .contains("data-interactions=\"trigger:click action:navigate:7\"")
        );
        assert!(!mixed.html.contains("javascript:"));
        assert!(!mixed.html.contains("data:text/html"));
    }

    #[test]
    fn xss_characters_in_keys_and_urls_are_escaped() {
        let reply = render_share(
            r#"export default function Home() {
  return (
    <button data-interactions="trigger:key:<script> action:close; trigger:click action:url:https://example.com/?a=1&b='x'<y>">
      Key
    </button>
  );
}"#,
        );
        let page_start = reply.html.find("<div id=\"page\">").expect("page region");
        let page_end = reply.html.find("<div id=\"footer\">").expect("footer");
        let page = &reply.html[page_start..page_end];
        assert!(reply.has_proto);
        assert!(!page.contains("<script>"), "raw script tag leaked: {page}");
        assert!(page.contains("&lt;script&gt;"), "escaped key: {page}");
        assert!(page.contains("&#39;x&#39;"), "escaped single quote: {page}");
        assert!(page.contains("&amp;b="), "escaped ampersand: {page}");
        assert!(page.contains("&lt;y&gt;"), "escaped url angle: {page}");
    }

    #[test]
    fn interactions_with_raw_quote_chars_cannot_break_out_of_attribute() {
        let mut root = Node::element("button");
        root.set(
            &format!("{}{}", key::PROP, doc::proto::INTERACTIONS_PROP),
            "\"trigger:key:\\\"onclick=alert(1) action:close; trigger:click action:url:https://example.com/a'b<c>d&e\"",
        );
        let tree = Tree::new("Test", root);
        let rendered = render::render(&tree);
        assert!(rendered.has_interactions);
        assert!(
            !rendered.html.contains(" onclick="),
            "quote breakout in key: {}",
            rendered.html
        );
        assert!(rendered.html.contains("&quot;onclick=alert(1)"));
        assert!(rendered.html.contains("&#39;b&lt;c&gt;d&amp;e"));
    }

    #[test]
    fn on_prefixed_and_style_props_stay_blocked_with_interactions() {
        let reply = render_share(
            r#"export default function Home() {
  return (<button onClick={save} data-interactions="trigger:click action:navigate:3">Go</button>);
}"#,
        );
        let page_start = reply.html.find("<div id=\"page\">").expect("page region");
        let page_end = reply.html.find("<div id=\"footer\">").expect("footer");
        let page = &reply.html[page_start..page_end];
        assert!(reply.has_proto);
        assert!(!page.to_lowercase().contains("onclick"));
        assert!(!page.contains(" style="));
        assert!(page.contains("data-interactions=\"trigger:click action:navigate:3\""));
    }

    #[test]
    fn interactions_inside_opaque_tags_do_not_enable_play_mode() {
        let reply = render_share(
            r#"export default function Home() {
  return (<div><script data-interactions="trigger:click action:navigate:1">ignored</script></div>);
}"#,
        );
        assert!(!reply.has_proto);
        assert!(!reply.html.contains("id=\"proto-toggle\""));
        let tree = doc::jsx::parse_frame(
            r#"export default function Home() { return (<div><script data-interactions="trigger:click action:navigate:1">ignored</script></div>); }"#,
            "Home",
        )
        .expect("parse");
        assert!(!has_interactions(&tree));
    }

    #[test]
    fn gated_prototype_hides_play_mode_until_unlocked() {
        let source = r#"export default function Home() {
  return (<button data-interactions="trigger:click action:navigate:5">Next</button>);
}"#;
        let docs = crate::documents::Fixture::new().gated("secret", "Flow", source, "pw123");
        let locked = crate::serve::view(&docs, &crate::theme(), "secret");
        assert_eq!(locked.status, 401);
        assert!(!locked.has_proto);
        assert!(!locked.html.contains("id=\"proto-toggle\""));
        assert!(!locked.html.to_lowercase().contains("<script"));

        let wrong = crate::serve::unlock(&docs, &crate::theme(), "secret", "nope");
        assert_eq!(wrong.status, 401);
        assert!(!wrong.has_proto);
        assert!(!wrong.html.to_lowercase().contains("<script"));

        let opened = crate::serve::unlock(&docs, &crate::theme(), "secret", "pw123");
        assert_eq!(opened.status, 200);
        assert!(opened.has_proto);
        assert!(opened.html.contains("id=\"proto-toggle\""));
        assert!(opened.html.contains("<script>"));
    }
}
