/* Paper export · Invite card · inline-style mode
   The other export mode: no classes, every style inline. Object form is what
   export_jsx emits; one string-form attribute rides along because pasted
   HTML-ish snippets carry it. */

export default function InviteCard() {
  return (
    <div style={{ display: "flex", flexDirection: "column", width: 360, padding: 20, gap: 12, background: "#FFFFFF", borderRadius: 12, boxShadow: "0 4px 12px rgba(0,0,0,0.08)" }}>
      <div style={{ display: "flex", alignItems: "center", gap: 10 }}>
        <div style={{ width: 32, height: 32, borderRadius: 999, background: "#006FEE" }} />
        <div style={{ display: "flex", flexDirection: "column" }}>
          <span style={{ fontSize: 14, fontWeight: 600, color: "#111113" }}>Invite your team</span>
          <span style={{ fontSize: 12, color: "#71717A" }}>3 seats left on this plan</span>
        </div>
      </div>
      <input style="width: 100%; height: 36px; padding: 0px 12px; border-radius: 8px; letter-spacing: 0.01em" />
      <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
        <span style={{ fontSize: 12, color: "#71717A", cursor: "pointer" }}>Copy link</span>
        <button style={{ display: "inline-flex", alignItems: "center", height: 32, padding: "0px 12px", background: "#006FEE", color: "#FFFFFF", borderRadius: 8, fontSize: 13, fontWeight: 600 }}>
          Send invites
        </button>
      </div>
    </div>
  );
}
