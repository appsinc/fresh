/* Paper export · Orders · Tailwind mode
   Shaped like export_jsx emits a page: the components it uses as plain
   functions with cva tables, the page as the default export, and the file's
   tokens as a theme block. */

@theme {
  --color-accent: #006FEE;
  --color-surface: #FFFFFF;
  --color-edge: #E4E4E7;
  --color-mist: #F4F4F5;
  --color-ink-strong: #111113;
  --font-weight-medium: 500;
  --font-weight-semibold: 600;
  --radius-card: 12px;
  --radius-xs: 4px;
  --shadow-xs: 0 1px 2px rgb(0 0 0 / 0.06);
  --banana-peel: #FFE135;
}

import { cva } from "class-variance-authority";
import { motion } from "framer-motion";

const button = cva("inline-flex items-center justify-center gap-[6px] rounded-[8px] font-semibold", {
  variants: {
    variant: {
      primary: "bg-accent text-surface",
      ghost: "bg-surface text-ink-strong border border-edge",
    },
    size: { sm: "h-[28px] px-[10px] text-[12px]", md: "h-[36px] px-[14px] text-[13px]" },
  },
  defaultVariants: { variant: "primary", size: "md" },
});

const badge = cva("inline-flex items-center rounded-[999px] px-[8px] h-[20px] text-[11px] font-medium", {
  variants: {
    tone: {
      paid: "bg-accent text-surface",
      due: "bg-mist text-ink-strong",
      late: "bg-ink-strong text-surface animate-pulse",
    },
  },
  defaultVariants: { tone: "due" },
});

const SHIPPING = ["standard", "express"];

function Button({ variant = "primary", size = "md", label = "Button" }) {
  return (
    <button className={button({ variant, size })}>
      {label}
    </button>
  );
}

function Badge({ tone = "due", label = "Due" }) {
  return (
    <span className={badge({ tone })}>
      {label}
    </span>
  );
}

function Avatar({ initials = "AB" }) {
  return (
    <div className="flex items-center justify-center w-[24px] h-[24px] rounded-[999px] bg-mist text-[10px] font-semibold text-ink-strong flex-shrink-0">
      {initials}
    </div>
  );
}

export default function Orders() {
  return (
    <div className="flex w-[1100px] h-[760px] bg-surface text-ink-strong overflow-ellipsis">
      <aside className="flex flex-col w-[220px] border-r-1 border-edge p-[16px] gap-[4px] space-y-2">
        <div className="flex items-center gap-[8px] h-[36px] px-[8px]">
          <div className="w-[20px] h-[20px] rounded-sm bg-gradient-to-r from-accent to-ink-strong" />
          <span className="text-[13px] font-semibold">Acme</span>
        </div>
        <a className="flex items-center h-[32px] px-[8px] rounded-[6px] text-[13px] bg-mist cursor-pointer">Orders</a>
        <a className="flex items-center h-[32px] px-[8px] rounded-[6px] text-[13px] cursor-pointer">Customers</a>
        <a className="flex items-center h-[32px] px-[8px] rounded-[6px] text-[13px] cursor-pointer">Products</a>
        <a className="flex items-center h-[32px] px-[8px] rounded-[6px] text-[13px] cursor-pointer">Settings</a>
      </aside>
      <main className="flex flex-col flex-1 min-w-[0px]">
        <header className="flex items-center justify-between h-[56px] px-[20px] border-b-1 border-edge">
          <h1 className="text-[16px] font-semibold">Orders</h1>
          <div className="flex items-center gap-[8px]">
            <Button variant="ghost" size="sm" label="Export" />
            <Button variant="primary" size="sm" label="New order" />
          </div>
        </header>
        <section className="flex gap-[12px] p-[20px]">
          <div className="flex flex-col flex-1 gap-[4px] p-[14px] rounded-card border border-edge shadow-sm">
            <span className="text-[12px]">Open</span>
            <span className="text-[20px] font-semibold">128</span>
          </div>
          <div className="flex flex-col flex-1 gap-[4px] p-[14px] rounded-card border border-edge shadow-sm">
            <span className="text-[12px]">Shipped</span>
            <span className="text-[20px] font-semibold">1,204</span>
          </div>
          <div className="flex flex-col flex-1 gap-[4px] p-[14px] rounded-card border border-edge shadow-sm">
            <span className="text-[12px]">Late</span>
            <span className="text-[20px] font-semibold">7</span>
          </div>
        </section>
        <section className="flex flex-col mx-[20px] rounded-card border border-edge divide-y">
          <div className="flex items-center h-[36px] px-[12px] text-[11px] font-medium bg-mist">
            <span className="w-[80px]">Order</span>
            <span className="flex-1">Customer</span>
            <span className="w-[90px]">Status</span>
            <span className="w-[70px] text-right">Total</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3201</span>
            <Avatar initials="LK" />
            <span className="flex-1 text-[13px]">Lena Kowalski</span>
            <Badge tone="paid" label="Paid" />
            <span className="w-[70px] text-right text-[13px]">$312</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3200</span>
            <Avatar initials="MO" />
            <span className="flex-1 text-[13px]">Marta Okafor</span>
            <Badge tone="due" label="Due" />
            <span className="w-[70px] text-right text-[13px]">$84</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3199</span>
            <Avatar initials="JT" />
            <span className="flex-1 text-[13px]">Jonah Tran</span>
            <Badge tone="late" label="Late" />
            <span className="w-[70px] text-right text-[13px]">$1,090</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3198</span>
            <Avatar initials="SR" />
            <span className="flex-1 text-[13px]">Sofia Reyes</span>
            <Badge tone="paid" label="Paid" />
            <span className="w-[70px] text-right text-[13px]">$46</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3197</span>
            <Avatar initials="DB" />
            <span className="flex-1 text-[13px]">Dev Batra</span>
            <Badge tone="due" label="Due" />
            <span className="w-[70px] text-right text-[13px]">$207</span>
          </div>
          <div className="flex items-center h-[44px] px-[12px] gap-[8px]">
            <span className="w-[80px] text-[12px]">#3196</span>
            <Avatar initials="HN" />
            <span className="flex-1 text-[13px]">Hana Novak</span>
            <Badge tone="paid" label="Paid" />
            <span className="w-[70px] text-right text-[13px]">$540</span>
          </div>
        </section>
        <footer className="flex items-center justify-between h-[48px] px-[20px] mt-auto border-t-1 border-edge">
          <span className="text-[12px] [font-variant-numeric:tabular-nums]">Showing 6 of 1,339</span>
          <div className="flex gap-[8px]">
            <Button variant="ghost" size="sm" label="Previous" />
            <Button variant="ghost" size="sm" label="Next" />
          </div>
        </footer>
      </main>
    </div>
  );
}
