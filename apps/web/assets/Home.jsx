export default function Home() {
  return (
    <div className="flex flex-col gap-6 p-8 bg-bg">
      <h1 className="text-title font-semibold text-text">Projects</h1>
      <p className="text-ui text-text-dim">Everything your team is working on.</p>
      <div className="flex flex-col gap-4">
        <div className="flex gap-4 p-6 bg-panel rounded-card">
          <span className="text-ui text-text">Storefront</span>
        </div>
        <div className="flex gap-4 p-6 bg-panel rounded-card">
          <span className="text-ui text-text">Checkout</span>
        </div>
      </div>
    </div>
  );
}
